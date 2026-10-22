//! Skill metadata and package reads must not block the live provider's event and acknowledgement loop.
use super::prompt_protocol;
use super::provider_cache::ProtocolContract;
use crate::agent::{capture::Capture, skills, steering};
use crate::{Cancellation, WorkbenchError};
use std::path::Path;
use std::thread::JoinHandle;

/// At most one owned preparation runs per active turn. Dropping it cancels and joins its child work.
pub(in crate::agent) struct Preparation {
    pub request_id: String,
    pub turn_id: String,
    cancellation: Cancellation,
    worker: Option<JoinHandle<Result<skills::PreparedSkills, WorkbenchError>>>,
}

impl Preparation {
    pub fn start(delivery: steering::Delivery, capture: &Capture) -> Result<Self, WorkbenchError> {
        let request_id = delivery.receipt.request_id.clone();
        let turn_id = delivery.turn_id.clone();
        let configuration = capture.configuration.clone();
        let repository = capture.repository.clone();
        let destination = capture.directory.join("steering").join(&request_id);
        let scratch = capture.scratch.clone();
        let protocol_verified = !capture.skill_inputs.is_empty();
        let cancellation = Cancellation::new();
        let signal = cancellation.clone();
        let worker = std::thread::Builder::new()
            .name("peer-skill-steering".into())
            .spawn(move || {
                let mut prepared = skills::capture_mentions(
                    &delivery.source_body,
                    &configuration,
                    &repository,
                    &destination,
                    &signal,
                )?;
                prepared.text = skills::rewrite_mentions(&delivery.source_body, &delivery.body)?;
                if !prepared.inputs.is_empty() && !protocol_verified {
                    prompt_protocol::verify(
                        Path::new(&configuration.executable_path),
                        &scratch,
                        &super::policy::spawn_overrides(&configuration.switches()),
                        &(&signal).into(),
                        ProtocolContract {
                            skills: true,
                            ..ProtocolContract::default()
                        },
                    )?;
                }
                signal.check()?;
                Ok(prepared)
            })?;
        Ok(Self {
            request_id,
            turn_id,
            cancellation,
            worker: Some(worker),
        })
    }

    pub fn is_finished(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// Called only after is_finished, so joining never delays event consumption.
    pub fn finish(mut self) -> Result<skills::PreparedSkills, WorkbenchError> {
        self.worker
            .take()
            .ok_or_else(|| {
                WorkbenchError::Unavailable("Skill preparation was already consumed.".into())
            })?
            .join()
            .map_err(|_| {
                WorkbenchError::Unavailable("Skill preparation stopped unexpectedly.".into())
            })?
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        self.cancellation.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentConfiguration, AgentSteering, AgentSteeringStatus, capture};
    use crate::review::test_support::ProposalFixture;
    use std::time::{Duration, Instant};

    #[test]
    fn stalled_skill_discovery_runs_off_loop_and_cancels_on_drop() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let started = fixture.root.join("started");
        // Never reads stdin: it records its start and stalls.
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "stalled-provider",
            &serde_json::json!({"start": [{"touch": started}, {"stall": true}]}),
        );
        let configuration = AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let run = app.agent_run(&fixture.run_id).unwrap();
        let capture = capture::prepare(
            &app.writer().unwrap(),
            &run.conversation_id,
            run.captured_message_version,
            &run.run_id,
            &configuration,
        )
        .unwrap();
        let body = crate::skill_mentions::encode(
            "review",
            &crate::test_support::absolute("/fixture/SKILL.md"),
            &"a".repeat(64),
        )
        .unwrap();
        let delivery = steering::Delivery {
            receipt: AgentSteering {
                request_id: uuid::Uuid::new_v4().to_string(),
                run_id: run.run_id,
                message_id: uuid::Uuid::new_v4().to_string(),
                message_version: 1,
                status: AgentSteeringStatus::Sending,
                detail: None,
            },
            source_body: body.clone(),
            body,
            thread_id: "thread".into(),
            turn_id: "turn".into(),
        };
        let beginning = Instant::now();
        let preparation = Preparation::start(delivery, &capture).unwrap();
        assert!(beginning.elapsed() < Duration::from_secs(1));
        while !started.exists() && beginning.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            started.exists(),
            "the owned metadata child must actually be running"
        );
        assert!(!preparation.is_finished());
        let stopping = Instant::now();
        drop(preparation);
        assert!(
            stopping.elapsed() < Duration::from_secs(3),
            "cancellation must reap the metadata child without waiting for its 30s stall"
        );
    }
}

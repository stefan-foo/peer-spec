//! Skill metadata, verified attachment copies and image checks stay off the live event loop.
use super::provider_cache::ProtocolContract;
use crate::agent::{
    InputSupport,
    capture::{Capture, attachments},
    images_unreadable, skills, steering,
};
use crate::{Cancellation, CoreState, WorkbenchError};
use std::sync::Arc;
use std::thread::JoinHandle;

/// At most one owned preparation runs per active turn. Dropping it cancels and joins its child work.
pub(in crate::agent) struct Preparation {
    pub request_id: String,
    pub turn_id: String,
    cancellation: Cancellation,
    worker: Option<JoinHandle<Result<skills::PreparedSkills, WorkbenchError>>>,
}

impl Preparation {
    pub fn start(
        state: &Arc<CoreState>,
        delivery: steering::Delivery,
        capture: &Capture,
    ) -> Result<Self, WorkbenchError> {
        let request_id = delivery.receipt.request_id.clone();
        let turn_id = delivery.turn_id.clone();
        let configuration = capture.configuration.clone();
        let repository = capture.repository.clone();
        let working_directory = capture.working_directory().to_owned();
        let destination = capture.directory.join("steering").join(&request_id);
        let scratch = capture.scratch.clone();
        let protocol_verified = !capture.skill_inputs.is_empty();
        let cancellation = Cancellation::new();
        let signal = cancellation.clone();
        let state = Arc::clone(state);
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
                let files = attachments::prepare_steering(
                    state.directory(),
                    &destination,
                    &prepared.text,
                    &delivery.attachments,
                )?;
                let images = !files.images.is_empty();
                if images {
                    let models = state.provider_cache().discovery(
                        &configuration,
                        &working_directory,
                        &scratch,
                        &(&signal).into(),
                    )?;
                    if super::opening::selected_image_input(&models, &configuration.model)
                        == InputSupport::Unsupported
                    {
                        return Err(images_unreadable("The selected ChatGPT model"));
                    }
                }
                if images || (!prepared.inputs.is_empty() && !protocol_verified) {
                    state.provider_cache().protocol(
                        &configuration,
                        ProtocolContract {
                            skills: !prepared.inputs.is_empty(),
                            images,
                            steering_images: images,
                            ..ProtocolContract::default()
                        },
                        &scratch,
                        &(&signal).into(),
                    )?;
                }
                prepared.text = files.text;
                prepared.inputs.extend(
                    files
                        .images
                        .into_iter()
                        .map(|image| serde_json::json!({"type":"localImage","path":image.path})),
                );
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
    fn late_steering_images_validate_the_model_and_steer_protocol() {
        use serde_json::json;
        for (model_images, steer_images) in [(true, true), (false, true), (true, false)] {
            let fixture = ProposalFixture::new();
            let app = fixture.app();
            let user_input = |images: bool| {
                let mut inputs =
                    vec![json!({"properties":{"type":{"enum":["text"]},"text":{"type":"string"}}})];
                if images {
                    inputs.push(json!({"properties":{"type":{"enum":["localImage"]},"path":{"type":"string"}}}));
                }
                json!({"oneOf":inputs})
            };
            let schema = json!({
                "properties":{"additionalContext":{"additionalProperties":{"$ref":"#/definitions/AdditionalContextEntry"}}},
                "definitions":{
                    "AdditionalContextEntry":{"properties":{"value":{"type":"string"},"kind":{"$ref":"#/definitions/AdditionalContextKind"}}},
                    "AdditionalContextKind":{"enum":["untrusted","application"]},
                    "UserInput":user_input(true)
                }
            });
            let executable = crate::test_support::fake_provider::install(
                &fixture.root,
                "image-steering",
                &json!({
                    "schema":{"exit":0,"files":{"TurnStartParams.json":schema,"TurnSteerParams.json":{"definitions":{"UserInput":user_input(steer_images)}}}},
                    "rules":[{"method":"model/list","steps":[{"respond":{"data":[{
                        "model":"fixture","displayName":"Fixture","description":"","hidden":false,
                        "supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high",
                        "inputModalities":if model_images { json!(["text","image"]) } else { json!(["text"]) }
                    }],"nextCursor":null}}]}],
                    "default":[{"respond":{"config":{"windows":{"sandbox":"elevated"}}}}]
                }),
            );
            let configuration = AgentConfiguration {
                executable_path: executable.to_string_lossy().into_owned(),
                model: crate::agent::ModelRef::codex("fixture"),
                reasoning_effort: "high".into(),
                mcp_servers_enabled: true,
                plugins_enabled: true,
                skills_enabled: false,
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
            let draft = app
                .start_reply_draft(&run.conversation_id, &uuid::Uuid::new_v4().to_string())
                .unwrap();
            let shot = crate::agent::capture::attachments::tests::png(64, 64);
            let draft = app
                .add_draft_attachment(&draft.id, draft.revision, "shot.png", &shot)
                .unwrap();
            let request_id = uuid::Uuid::new_v4().to_string();
            let preparation = Preparation::start(
                &app.core,
                steering::Delivery {
                    receipt: AgentSteering {
                        request_id: request_id.clone(),
                        run_id: run.run_id,
                        message_id: draft.id,
                        message_version: 1,
                        status: AgentSteeringStatus::Sending,
                        detail: None,
                    },
                    body: "Look".into(),
                    source_body: "Look".into(),
                    attachments: draft.attachments,
                    thread_id: "thread".into(),
                    turn_id: "turn".into(),
                },
                &capture,
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(15);
            while !preparation.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                preparation.is_finished(),
                "image preparation did not complete"
            );
            let prepared = preparation.finish();
            if model_images && steer_images {
                let prepared = prepared.unwrap();
                let path = capture
                    .directory
                    .join("steering")
                    .join(request_id)
                    .join("attachments")
                    .join("1-shot.png");
                assert_eq!(
                    prepared.inputs,
                    vec![json!({"type":"localImage","path":path})]
                );
                assert_eq!(std::fs::read(path).unwrap(), shot);
                assert!(prepared.text.contains("peerspec_attachments"));
            } else {
                assert!(
                    prepared.is_err(),
                    "unsupported image input must not reach transport"
                );
            }
        }
    }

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
            attachments: Vec::new(),
            body,
            thread_id: "thread".into(),
            turn_id: "turn".into(),
        };
        let beginning = Instant::now();
        let preparation = Preparation::start(&app.core, delivery, &capture).unwrap();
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

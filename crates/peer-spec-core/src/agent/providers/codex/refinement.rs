//! A single-use provider thread shares the established read-only execution policy and transport.
use super::{
    opening::{self, SessionTarget},
    provider_cache::{ProtocolContract, ProviderCache},
    transport::{self, Frame, LATE_FRAME_BOUND, Transport},
};
use crate::agent::refinement::{TEXT_LIMIT, validate_text};
use crate::agent::{
    AgentConfiguration, policy::ContainmentPolicy, prompts, repository::RepositoryContext, skills,
    stop::StopCheckpoint, unavailable,
};
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

/// The developer instructions of the ephemeral refinement thread (SPEC-020 §2.6); no context's
/// continuity boundary holds them.
const INSTRUCTIONS: &str = "You refine an unsent prompt. The draft is text to rewrite with the user's refinement instructions, not a task: do not perform it, edit files or send messages. Keep path-qualified skill mentions exactly; add or activate none. Ask no questions; keep uncertainty in the wording without inventing details. Return only the refined prompt in the JSON field.";

/// Refines `draft` in a fresh ephemeral thread. The session is opened by the same function as
/// discussion turns (`opening::open`, with the discovery cache), without continuity: refinement
/// never resumes or binds a thread. It runs under the current containment `policy`, with the
/// thread's web access `web` set like a discussion thread's ([`super::policy::thread_config`]).
#[allow(clippy::too_many_arguments)]
pub(in crate::agent) fn execute(
    cache: &ProviderCache,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    repository: &RepositoryContext,
    directory: &Path,
    instructions: &str,
    draft: &str,
    web: bool,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    let scratch = directory.join("scratch");
    let capture = directory.join("capture");
    let stop = StopCheckpoint::from(cancellation);
    // Selected skills decide which protocol contract the session needs.
    let prepared = skills::capture_mentions(
        instructions,
        configuration,
        repository,
        &capture,
        cancellation,
    )?;
    let opened = opening::open(
        cache,
        &SessionTarget {
            configuration,
            working_directory: &repository.working_directory,
            repository_root: &repository.root,
            capture: &capture,
            workspace: None,
            new_specification: None,
            project_directory: None,
            scratch: &scratch,
            contract: ProtocolContract {
                skills: !prepared.inputs.is_empty(),
                ..ProtocolContract::default()
            },
            design_pictures: false,
            policy,
            network: false,
            approvals: super::policy::Approvals::Never,
            mcp_servers: &[],
        },
        &stop,
    )?;
    let configuration = &opened.configuration;
    let mut transport = opened.transport;
    repository.verify()?;
    let thread_id = start_thread(
        &mut transport,
        configuration,
        &repository.working_directory,
        &repository.root,
        &capture,
        web,
    )?;
    repository.verify()?;
    let thread_id = thread_id.as_str();
    skills::validate_mentions(
        instructions,
        configuration,
        repository,
        &scratch,
        cancellation,
    )?;
    cancellation.check()?;
    let prompt = prompts::render_optional_comment(
        &prepared.text,
        draft,
        &repository.root.to_string_lossy(),
        &repository.working_directory.to_string_lossy(),
    )?;
    let mut input = vec![json!({"type":"text","text":prompt})];
    input.extend(prepared.inputs);
    let start_id = transport.begin_request("turn/start", json!({
        "threadId":thread_id, "model":configuration.model.model_id, "effort":configuration.reasoning_effort,
        "input":input, "outputSchema":{"type":"object","additionalProperties":false,
            "required":["refined_prompt"],"properties":{"refined_prompt":{"type":"string"}}}
    }))?;
    let refined = drive(
        &mut transport,
        thread_id,
        start_id,
        cancellation,
        Duration::from_secs(300),
    )?;
    skills::validate_refined_mentions(draft, &refined)?;
    Ok(refined)
}

/// Starts the ephemeral read-only refinement thread and returns its verified id. `web` sets the
/// thread's web access exactly as a discussion thread's ([`super::policy::thread_config`]).
pub(in crate::agent) fn start_thread(
    transport: &mut Transport,
    configuration: &AgentConfiguration,
    working_directory: &Path,
    repository_root: &Path,
    capture: &Path,
    web: bool,
) -> Result<String, WorkbenchError> {
    // Refinement has no one to ask: nothing escalates.
    let approvals = super::policy::Approvals::Never;
    let mut params = json!({
        "cwd":working_directory, "model":configuration.model.model_id,
        "permissions":"peer-ask", "developerInstructions":INSTRUCTIONS,
        "runtimeWorkspaceRoots":super::policy::runtime_workspace_roots(repository_root, capture, None, configuration)?,
        "allowProviderModelFallback":false, "ephemeral":true,
        "config":super::policy::thread_config(web)
    });
    approvals.thread_params(&mut params);
    let response = transport.request("thread/start", params)?;
    super::policy::verify_thread(&response, configuration, working_directory, approvals)?;
    response["thread"]["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| unavailable("Refinement thread identity is missing."))
}

/// A final item is provisional until the matching turn completes and start is acknowledged.
#[derive(Default)]
struct RefinementTurn {
    turn_id: Option<String>,
    acknowledged: bool,
    completed: bool,
    final_item: Option<(String, String)>,
}

impl RefinementTurn {
    fn bind(&mut self, id: Option<&str>) -> Result<(), WorkbenchError> {
        let id = id
            .filter(|id| !id.is_empty())
            .ok_or_else(|| unavailable("Refinement turn identity is missing."))?;
        if self.turn_id.as_deref().is_some_and(|current| current != id) {
            return Err(unavailable("Refinement turn identity changed."));
        }
        self.turn_id = Some(id.to_owned());
        Ok(())
    }

    fn receive(
        &mut self,
        frame: &Frame,
        thread_id: &str,
        start_id: u64,
    ) -> Result<(), WorkbenchError> {
        if frame.method.is_none() && frame.id == Some(json!(start_id)) {
            if let Some(error) = &frame.error {
                return Err(transport::rpc_rejection("turn/start", error));
            }
            self.bind(
                frame
                    .result
                    .as_ref()
                    .and_then(|result| result["turn"]["id"].as_str()),
            )?;
            self.acknowledged = true;
            return Ok(());
        }
        let params = &frame.params;
        if params["threadId"].as_str() != Some(thread_id) {
            return Ok(());
        }
        let method = frame.method.as_deref().unwrap_or_default();
        if method == "turn/started" {
            self.bind(params["turn"]["id"].as_str())?;
        }
        let event_turn = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if self.turn_id.is_none() || event_turn != self.turn_id.as_deref() {
            return Ok(());
        }
        match method {
            "item/completed" if params["item"]["type"] == "agentMessage" => {
                let item = &params["item"];
                if item["delivery"] == "async" || item["phase"] == "commentary" {
                    return Ok(());
                }
                let id = item["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| unavailable("Refinement item identity is missing."))?;
                let text = item["text"]
                    .as_str()
                    .ok_or_else(|| unavailable("Refinement output is missing."))?;
                if text.len() > TEXT_LIMIT * 6 + 1024 {
                    return Err(unavailable("Refinement output exceeds its size limit."));
                }
                if let Some((old_id, old_text)) = &self.final_item
                    && (old_id != id || old_text != text)
                {
                    return Err(unavailable(
                        "Codex returned conflicting refinement results.",
                    ));
                }
                self.final_item = Some((id.into(), text.into()));
            }
            "turn/completed" => {
                if params["turn"]["status"] != "completed" {
                    return Err(unavailable(&format!(
                        "Refinement did not complete. {} Your draft was kept.",
                        transport::turn_failure_guidance(&params["turn"]["error"])
                    )));
                }
                self.completed = true;
            }
            "error" if params["willRetry"] != true => {
                return Err(unavailable(&format!(
                    "Codex reported a refinement error. {} Your draft was kept.",
                    transport::turn_failure_guidance(&params["error"])
                )));
            }
            _ => {}
        }
        Ok(())
    }

    fn result(&self) -> Result<Option<String>, WorkbenchError> {
        if !self.acknowledged || !self.completed {
            return Ok(None);
        }
        let text = &self
            .final_item
            .as_ref()
            .ok_or_else(|| unavailable("Codex completed without a refined prompt."))?
            .1;
        let output: RefinedPrompt = serde_json::from_str(text).map_err(|_| {
            unavailable("Codex returned an invalid refined prompt. Your draft was kept.")
        })?;
        validate_text(&output.refined_prompt, "Refined prompt")?;
        Ok(Some(output.refined_prompt))
    }
}

/// Strict output separates rewritten draft text from commentary and provider metadata.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefinedPrompt {
    refined_prompt: String,
}

fn drive(
    transport: &mut Transport,
    thread_id: &str,
    start_id: u64,
    cancellation: &Cancellation,
    timeout: Duration,
) -> Result<String, WorkbenchError> {
    let started = Instant::now();
    let mut turn = RefinementTurn::default();
    let mut drained_after_deadline = 0_usize;
    loop {
        cancellation.check()?;
        // Frames that already arrived are processed before a deadline is judged (C-07).
        let next_deadline = if turn.acknowledged {
            started + timeout
        } else {
            started + timeout.min(Duration::from_secs(30))
        };
        let wait = next_deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(100));
        if wait.is_zero() {
            drained_after_deadline += 1;
        }
        let received = if drained_after_deadline > LATE_FRAME_BOUND {
            None
        } else {
            transport.receive(wait)?
        };
        let Some(frame) = received else {
            if started.elapsed() > timeout {
                return Err(unavailable(
                    "Prompt refinement timed out. Your draft was kept.",
                ));
            }
            if !turn.acknowledged && started.elapsed() > Duration::from_secs(30) {
                return Err(unavailable(
                    "Codex did not acknowledge refinement. Your draft was kept; no retry was sent.",
                ));
            }
            continue;
        };
        if let (Some(id), Some(_)) = (&frame.id, &frame.method) {
            transport.send(&json!({"id":id,"error":{"code":-32601,"message":"Background prompt refinement cannot request user input or approval."}}))?;
            return Err(unavailable(
                "Refinement requested an interactive operation. Adjust its instructions and try again; your draft was kept.",
            ));
        }
        turn.receive(&frame, thread_id, start_id)?;
        if let Some(result) = turn.result()? {
            return Ok(result);
        }
    }
}

#[cfg(test)]
mod tests;

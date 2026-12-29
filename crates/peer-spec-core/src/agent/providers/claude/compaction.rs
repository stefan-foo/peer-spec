//! Compact now for a Claude Code context: its `/compact` command, sent as the user message of the
//! context's resumed session, as the Agent SDK documents for slash commands in headless mode.
//!
//! A scoped context reuses its long-lived process (`live`) with the same launch identity as a
//! turn. A Full access context resumes with a read-only invocation, retired after compaction.
//! A `compact_boundary` before a
//! successful `result` is the compaction; a successful `result` without one is Claude Code finding
//! nothing to compact ("Not enough messages to compact."). Requests Claude Code makes meanwhile
//! are denied: the command authorizes no tool. A stop or a result not reported within
//! [`COMPACTION_LIMIT`] ends the process.
use super::executable;
use super::invocation::{Session, turn_tools};
use super::live::{LiveProcess, SessionLaunch, SessionPurpose};
use super::stream::{Expected, Line, Stream};
use super::turn::{self, HOOK_REQUEST_ID};
use super::turn_folder;
use crate::agent::{
    ProviderKind,
    capture::SessionPlace,
    choice,
    compaction::{
        COMPACTION_LIMIT, CompactionOutcome, CompactionTarget, mark_compacted, timed_out,
    },
    companion, continuity, persistence,
    policy::ContainmentPolicy,
    stop::StopCheckpoint,
    unavailable,
};
use crate::preferences::InlineChatDefaults;
use crate::{CoreState, WorkbenchError};
use serde_json::json;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The command Claude Code compacts its session with.
const COMMAND: &str = "/compact";
/// The reason Claude Code gets for any request during the command.
const NO_REQUESTS: &str = "Compacting the context authorizes no tool.";

/// Compacts the Claude Code context `target` at `place` now (see the module documentation). What
/// the context received is recorded as unknown before the command is sent, so even an uncertain
/// outcome makes the next turn state everything again.
///
/// Errors: Claude Code off or not ready, a model it no longer offers, a context it cannot resume
/// (`ContextRefused`), an error `result` or an ended process, an outcome not known within
/// [`COMPACTION_LIMIT`] (`Unavailable`) and a stop (`Cancelled`).
pub(in crate::agent) fn compact_context(
    state: &Arc<CoreState>,
    target: &CompactionTarget,
    place: &SessionPlace<'_>,
    stop: &StopCheckpoint,
) -> Result<CompactionOutcome, WorkbenchError> {
    let settings = persistence::settings_at(state.directory())?;
    let folder = turn_folder::folder(
        turn_folder::Provider::Claude,
        state.directory(),
        &target.context_id,
    )?;
    let executable = state.claude_models().require_ready(
        &settings.claude,
        &folder.scratch,
        stop.cancellation(),
    )?;
    let models = state.claude_models().models_offering(
        &executable,
        place.working_directory(),
        &folder.scratch,
        &target.model,
        stop.cancellation(),
    )?;
    stop.check()?;
    let configuration = choice::with_offered_effort(
        settings.configuration_with(
            &InlineChatDefaults {
                model: target.model.clone(),
                reasoning_effort: target.reasoning_effort.clone(),
            },
            executable.to_string_lossy().into_owned(),
        ),
        &models.models(),
    )?;
    let reported_models = models.reported_ids(&configuration.model.model_id);
    let policy = ContainmentPolicy::for_version(target.policy_version, state.directory())?;
    let mcp_servers = place.mcp_servers()?;
    if target.boundary
        != turn::boundary(
            place.working_directory(),
            &place.repository.root,
            place.project_directory,
            &policy,
            &mcp_servers,
            place.access,
        )
    {
        return Err(continuity::refused());
    }
    let session = Session::Resume(target.thread_id.clone());
    let mut launch = SessionLaunch::new(
        state.claude_models(),
        &executable,
        &configuration,
        &session,
        place,
        &folder,
        &policy,
        &settings,
        &mcp_servers,
        SessionPurpose::Compact,
    )?;
    launch.identity.keeps_automatic_turns_reading =
        companion::is_with_main_agent(&*state.reads()?, &target.context_id)?;
    let (grant, web, permission_mode, mcp_servers) = (
        launch.invocation.grant,
        launch.invocation.web,
        launch.invocation.permission_mode,
        launch.invocation.mcp_servers,
    );
    let mut lease = state.claude_processes().checkout(&target.context_id)?;
    lease.reuse(&launch.identity, &session);
    if let Err(stopped) = stop.check() {
        // Nothing was sent: an idle process stays for the next turn.
        lease.keep();
        return Err(stopped);
    }
    mark_compacted(state, target)?;
    let model_request = lease.start(launch, stop)?;
    let live = lease.live.as_mut().expect("the process was started");
    live.process.send(
        &json!({
            "type": "user",
            "uuid": uuid::Uuid::new_v4().to_string(),
            "message": {"role": "user", "content": [{"type": "text", "text": COMMAND}]},
            "parent_tool_use_id": null,
            "session_id": "",
        }),
        stop.cancellation(),
    )?;
    let tools = turn_tools(grant, web);
    let expected = Expected {
        session_id: session.id(),
        models: &reported_models,
        minimum_version: executable::MINIMUM_VERSION,
        tools: &tools,
        mcp_servers,
        permission_mode,
    };
    let outcome = wait(live, &expected, model_request.as_deref(), stop)?;
    // A Full access context needs its discussion launch again after the helper exits.
    if !place.access.is_full() {
        lease.keep();
    }
    Ok(outcome)
}

/// Reads the command's output until its `result` (see the module documentation).
fn wait(
    live: &mut LiveProcess,
    expected: &Expected<'_>,
    model_request: Option<&str>,
    stop: &StopCheckpoint,
) -> Result<CompactionOutcome, WorkbenchError> {
    let deadline = Instant::now() + COMPACTION_LIMIT;
    let mut stream = Stream::default();
    let mut boundary = false;
    loop {
        stop.check()?;
        if Instant::now() >= deadline {
            return Err(timed_out(ProviderKind::ClaudeCode));
        }
        let line = match live
            .process
            .receiver
            .recv_timeout(Duration::from_millis(100))
        {
            Ok(Ok(line)) => line,
            Ok(Err(_)) => {
                return Err(unavailable(
                    "Claude Code sent output PeerSpec could not read.",
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(unavailable(
                    "Claude Code ended before it finished compacting.",
                ));
            }
        };
        live.note_hooks(&line);
        // A compaction records no work steps.
        match stream.line(&line, expected, 0)? {
            Line::Compacted => boundary = true,
            Line::Finished(finished) => {
                if finished.session_id != expected.session_id {
                    return Err(unavailable(
                        "Claude Code's result does not belong to this context's session.",
                    ));
                }
                if finished.is_error {
                    return Err(unavailable(&match finished.error_text {
                        Some(text) => format!("Claude Code could not compact the context: {text}"),
                        None => format!(
                            "Claude Code could not compact the context ({}).",
                            finished.subtype
                        ),
                    }));
                }
                return Ok(if boundary {
                    CompactionOutcome::Compacted
                } else {
                    CompactionOutcome::NothingToCompact
                });
            }
            Line::ControlResponse {
                request_id,
                error: Some(reason),
                ..
            } if Some(request_id.as_str()) == model_request => {
                return Err(unavailable(&format!(
                    "Claude Code did not switch to the context's model: {reason}"
                )));
            }
            Line::ControlResponse {
                request_id,
                error: Some(_),
                ..
            } if request_id == HOOK_REQUEST_ID => live.hook_registered = false,
            Line::ControlRequest {
                request_id,
                request,
            } => {
                live.process.send(
                    &turn::denial(&request_id, request["subtype"].as_str(), NO_REQUESTS),
                    stop.cancellation(),
                )?;
            }
            _ => {}
        }
    }
}

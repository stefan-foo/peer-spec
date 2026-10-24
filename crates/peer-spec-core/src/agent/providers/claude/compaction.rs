//! Compact now for a Claude Code context: its `/compact` command, sent as the user message of the
//! context's resumed session, as the Agent SDK documents for slash commands in headless mode.
//!
//! The session runs on the context's long-lived process (`live`) exactly as its next turn would:
//! the same invocation, so an idle process with the same launch identity is reused and the process
//! stays for the next turn when the command ends on its `result`. A `compact_boundary` before a
//! successful `result` is the compaction; a successful `result` without one is Claude Code finding
//! nothing to compact ("Not enough messages to compact."). Requests Claude Code makes meanwhile
//! are denied: the command authorizes no tool. A stop or a result not reported within
//! [`COMPACTION_LIMIT`] ends the process.
use super::executable;
use super::invocation::{Grant, Invocation, PermissionMode, Session, turn_tools};
use super::live::{LaunchIdentity, LiveProcess};
use super::model_cache::Freshness;
use super::stream::{Expected, Line, Stream};
use super::turn::{self, HOOK_REQUEST_ID};
use super::turn_folder;
use crate::agent::providers::process::ProviderProcess;
use crate::agent::{
    capture::SessionPlace,
    choice,
    compaction::{CompactionOutcome, CompactionTarget},
    continuity, persistence,
    policy::ContainmentPolicy,
    stop::StopCheckpoint,
    unavailable,
};
use crate::preferences::InlineChatDefaults;
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The command Claude Code compacts its session with.
const COMMAND: &str = "/compact";
/// How long the command may take before its outcome counts as uncertain.
const COMPACTION_LIMIT: Duration = Duration::from_secs(120);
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
    let folder = turn_folder::folder(state.directory(), &target.context_id)?;
    let executable =
        executable::require_ready(&settings.claude, &folder.scratch, stop.cancellation())?;
    let models = state.claude_models().models(
        &executable,
        place.working_directory(),
        &folder.scratch,
        Freshness::Cached,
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
    let web = settings.claude_web;
    let permission_mode = PermissionMode::for_turn(settings.claude_approvals);
    let policy = ContainmentPolicy::for_version(target.policy_version, state.directory())?;
    if target.boundary != turn::boundary(place.working_directory(), &place.repository.root, &policy)
    {
        return Err(continuity::refused());
    }
    let grant = Grant::for_turn(
        place.workspace.or(place.new_specification),
        &folder.scratch,
        settings.claude_commands,
        [&place.repository.root, &folder.context],
    );
    let session = Session::Resume(target.thread_id.clone());
    let model = &configuration.model.model_id;
    let invocation = Invocation {
        executable: &executable,
        model,
        effort: &configuration.reasoning_effort,
        session: &session,
        repository: &place.repository.root,
        context: &folder.context,
        scratch: &folder.scratch,
        new_specification: place.new_specification,
        instructions: continuity::DEVELOPER_INSTRUCTIONS,
        policy: &policy,
        grant,
        web,
        permission_mode,
    };
    invocation.verify_protected()?;
    let launch = LaunchIdentity {
        program: state.claude_processes().program(&executable)?,
        working_directory: place.working_directory().to_owned(),
        arguments: invocation.launch_arguments(),
    };
    let mut lease = state.claude_processes().checkout(&target.context_id)?;
    if let Some(mut live) = lease.live.take() {
        if live.launch == launch && session == Session::Resume(live.session_id.clone()) {
            lease.live = Some(live);
        } else {
            live.process.terminate();
        }
    }
    if let Err(stopped) = stop.check() {
        // Nothing was sent: an idle process stays for the next turn.
        lease.keep();
        return Err(stopped);
    }
    {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::compacted(&guard.store.connection, &target.context_id)?;
    }
    if lease.live.is_none() {
        let mut process = ProviderProcess::<Value>::spawn(
            invocation.command(),
            place.working_directory(),
            &folder.scratch,
            "Claude Code",
        )?;
        process.send(&turn::hook_registration(), stop.cancellation())?;
        lease.live = Some(LiveProcess {
            process,
            launch,
            session_id: target.thread_id.clone(),
            model: model.clone(),
            hook_registered: true,
        });
    }
    let live = lease.live.as_mut().expect("the process was started");
    let mut model_request = None;
    if &live.model != model {
        let request_id = format!("peer-spec-model-{}", uuid::Uuid::new_v4());
        live.process.send(
            &json!({"type": "control_request", "request_id": request_id,
                "request": {"subtype": "set_model", "model": model}}),
            stop.cancellation(),
        )?;
        live.model = model.clone();
        model_request = Some(request_id);
    }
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
        permission_mode,
    };
    let outcome = wait(live, &expected, model_request.as_deref(), stop)?;
    // The command ended on its `result`: the process serves the context's next turn.
    lease.keep();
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
            return Err(unavailable(
                "Claude Code did not finish compacting within 120 seconds. The next turn states everything again.",
            ));
        }
        let line = match live
            .process
            .receiver
            .recv_timeout(Duration::from_millis(100))
        {
            Ok(Ok(line)) => line,
            Ok(Err(_)) => {
                return Err(unavailable(
                    "Claude Code sent output Peer Spec could not read.",
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(unavailable(
                    "Claude Code ended before it finished compacting.",
                ));
            }
        };
        match stream.line(&line, expected)? {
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
            Line::Init(_)
            | Line::Preview
            | Line::WorkSteps(_)
            | Line::RateLimit(_)
            | Line::Answering
            | Line::Message { .. }
            | Line::ControlResponse { .. }
            | Line::Other => {}
        }
    }
}

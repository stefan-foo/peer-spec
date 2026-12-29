//! A test-only second provider (SCN-235, SCN-252). It runs in-process, starts no executable and
//! shares nothing with Codex: it reaches the run only through the neutral `agent` modules, which
//! is what proves them provider-neutral.
//!
//! Every turn follows one script: it streams its answer as provisional text in two snapshots,
//! asks one blocking clarification question and waits for the admitted answer on the run's
//! command channel, then completes with a Markdown answer that quotes the reply and, for Request
//! edit, edits its workspace or, in a project discussion, its `new-specification` folder
//! ([`edit_folder`]); the core derives the proposal or the creation. It cannot compact context
//! ([`ProviderKind::compact_context`](super::ProviderKind::compact_context)).
//!
//! A turn that starts a side chat's context (SPEC-033 REQ-255) opens it after the question, so
//! a test can run a parent turn between the side chat's admission and its fork request: a planned
//! fork follows the parent thread's [`ForkMode`], then the turn context and the effective input
//! are written as a real provider writes them. Other turns bind no context.
use crate::agent::{
    AgentAnswerDelivery, AgentModel, AgentQuestion, AgentQuestionOption, AgentQuestionRequest,
    AgentRun, AgentRunStatus, InputSupport, ProviderKind,
    capture::Capture,
    continuity, fork_start, instructions,
    output::FinalOutput,
    persistence,
    providers::EditingMeans,
    questions,
    runner::Command,
    runner::persist,
    side_chat_start::{SideChatStart, TranscriptReason},
    stop::StopCheckpoint,
    unavailable,
    work_steps::FileEdits,
    workspace,
};
use crate::spec_path::SpecPath;
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// How the fake answers a side chat's fork of one parent thread (SPEC-033 REQ-255.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ForkMode {
    /// A new thread holding the parent's history, bound to the side chat's context.
    Succeed,
    /// An explicit rejection before any response: the turn starts from the transcript.
    RejectBeforeResponse,
    /// A response that fails verification: the context is refused.
    BadResponse,
}

/// The fork mode of each parent thread a test named ([`set_fork_mode`]); others succeed. Keyed by
/// thread, so tests running at once never share a mode.
static FORK_MODES: Mutex<Option<HashMap<String, ForkMode>>> = Mutex::new(None);

/// Makes the fake answer forks of `parent_thread_id` as `mode`.
pub(in crate::agent) fn set_fork_mode(parent_thread_id: &str, mode: ForkMode) {
    crate::execution::recover_lock(&FORK_MODES)
        .get_or_insert_with(HashMap::new)
        .insert(parent_thread_id.to_owned(), mode);
}

/// The mode a test set for forks of `parent_thread_id`, else [`ForkMode::Succeed`].
fn fork_mode(parent_thread_id: &str) -> ForkMode {
    crate::execution::recover_lock(&FORK_MODES)
        .as_ref()
        .and_then(|modes| modes.get(parent_thread_id).copied())
        .unwrap_or(ForkMode::Succeed)
}

/// Opens a side chat's context as its capture planned (see the module documentation), writes the
/// turn context and records the effective input. Errors: a bad fork response refuses the context
/// and keeps its fence, as Codex does.
fn start_side_chat_context(
    state: &Arc<CoreState>,
    run: &AgentRun,
    capture: &Capture,
) -> Result<(), WorkbenchError> {
    if let Some(fork) = capture.planned_fork() {
        match fork_mode(&fork.parent_thread_id) {
            ForkMode::Succeed => {
                let guard = state.writer()?;
                continuity::pending(&guard.store.connection, run)?;
                continuity::bind(
                    &guard.store.connection,
                    run,
                    &format!("fake-fork-{}", uuid::Uuid::new_v4()),
                    &json!({"provider":"fake","forked_from":fork.parent_thread_id,"after_run":fork.after_run}),
                )?;
                fork_start::bound(&guard.store.connection, run, capture)?;
                capture.settle_side_chat_start(SideChatStart::Fork(fork.clone()))?;
            }
            ForkMode::RejectBeforeResponse => {
                capture.settle_side_chat_start(SideChatStart::Transcript {
                    reason: TranscriptReason::Rejected,
                })?;
            }
            ForkMode::BadResponse => {
                let guard = state.writer()?;
                continuity::pending(&guard.store.connection, run)?;
                return Err(continuity::refused());
            }
        }
    }
    capture.write_turn_context(&continuity::Continuation::new_context(), false, false, &[])?;
    let context = capture.additional_context(EditingMeans::EditTools, None)?;
    instructions::record_effective_input(capture, &capture.turn_prompt()?, &context)
}

/// The fake's only model.
pub(in crate::agent) const MODEL: &str = "fake-model";
/// The fake question's identity; the request identity is per run.
pub(in crate::agent) const QUESTION: &str = "scope";
/// The first streamed snapshot of every answer.
pub(in crate::agent) const STREAMED: &str = "Reading the captured specification";

/// The models the fake lists in the shared selector.
pub(in crate::agent) fn models() -> Vec<AgentModel> {
    vec![AgentModel {
        provider: ProviderKind::Fake,
        id: MODEL.into(),
        display_name: "Fake model".into(),
        description: "Scripted test provider".into(),
        reasoning_efforts: vec!["standard".into()],
        default_reasoning_effort: "standard".into(),
        image_input: InputSupport::Supported,
        resolved_id: None,
    }]
}

/// The request identity of the question the fake asks in `run`.
pub(in crate::agent) fn request_id(run_id: &str) -> String {
    format!("fake:{run_id}")
}

/// Runs the script of the module documentation to the completed output.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    run.status = AgentRunStatus::Running;
    run.effective_model = Some(run.requested_model.clone());
    run.effective_reasoning_effort = Some(run.requested_reasoning_effort.clone());
    for text in [STREAMED.to_owned(), format!("{STREAMED}…")] {
        run.provisional_text = text;
        persist(state, run)?;
    }
    let reply = ask(state, run, stop, commands)?;
    let manifest: Value = serde_json::from_str(&capture.manifest)?;
    if manifest["side_chat"]["start"].is_object() || manifest["fork"].is_object() {
        start_side_chat_context(state, run, capture)?;
    }
    let request_edit = manifest["action"]["intent"] == "RequestEdit";
    // An in-place specification turn (SPEC-035) edits the specification folder itself.
    if let Some(folder) = capture.project_directory.as_deref()
        && manifest["in_place"].is_object()
    {
        if request_edit {
            let default = json!({"write": [{"path": manifest["sources"][0]["relative_path"], "text": "Fake revision\n"}]});
            edit_folder(state, run, folder, &reply, default)?;
        }
        return match answer(&reply) {
            Some(text) => FinalOutput::parse(&text),
            None => FinalOutput::parse(&format!("Fake answer for {reply}")),
        };
    }
    if let Some(folder) = capture
        .project_directory
        .as_deref()
        .or(capture.new_specification.as_deref())
        && request_edit
    {
        {
            let base = format!(
                "{}/Exports",
                manifest["project"]["roots"][0].as_str().unwrap_or_default()
            );
            // The ordinary script writes three files, including a subfolder.
            let default = json!({"write": [
                {"path": format!("{base}/requirements.md"), "text": "# Requirements\nExact staged bytes\r\n"},
                {"path": format!("{base}/design.md"), "text": "# Design\n"},
                {"path": format!("{base}/adrs/ADR-001.md"), "text": "# Decision\n"}]});
            edit_folder(state, run, folder, &reply, default)?;
        }
        return FinalOutput::parse(
            answer(&reply)
                .as_deref()
                .unwrap_or("Creation ready for review."),
        );
    }
    if request_edit {
        let root = workspace::working_directory(state.directory(), &run.context_id)?;
        let default = json!({"write": [{"path": manifest["sources"][0]["relative_path"], "text": "Fake revision\n"}]});
        edit_folder(state, run, &root, &reply, default)?;
    }
    match answer(&reply) {
        Some(text) => FinalOutput::parse(&text),
        None => FinalOutput::parse(&format!("Fake answer for {reply}")),
    }
}

/// The final text a JSON script reply names in `answer`, which replaces the scripted answer
/// (an empty one tests a reply with no text).
fn answer(reply: &str) -> Option<String> {
    let script: Value = serde_json::from_str(reply).ok()?;
    script["answer"].as_str().map(str::to_owned)
}

/// Edits `root` (the turn's workspace or `new-specification` folder) as an agent's own tools
/// would (SPEC-016 A11). A reply that is a JSON script `{"write": [{"path", "text"}], "delete":
/// [path], "rename": [[from, to]]}` says what, applied in that order (its `answer` replaces the
/// final text, [`answer`]); any other reply runs
/// `default`. Paths are relative to `root`, which the turn's preparation synchronized. Each edit is
/// reported first, as an edit tool's call is; a script's `unreported` writes are not, like a shell
/// command's.
fn edit_folder(
    state: &CoreState,
    run: &AgentRun,
    root: &std::path::Path,
    reply: &str,
    default: Value,
) -> Result<(), WorkbenchError> {
    let script = serde_json::from_str::<Value>(reply)
        .ok()
        .filter(Value::is_object)
        .unwrap_or(default);
    let path = |value: &Value| -> Result<std::path::PathBuf, WorkbenchError> {
        let relative = SpecPath::parse(value.as_str().unwrap_or_default())?;
        Ok(root.join(relative.as_str()))
    };
    let parent = |path: &std::path::Path| match path.parent() {
        Some(parent) => std::fs::create_dir_all(parent),
        None => Ok(()),
    };
    let listed = |key: &str| script[key].as_array().into_iter().flatten();
    let reported = listed("write")
        .map(|write| &write["path"])
        .chain(listed("delete"))
        .chain(listed("rename").flat_map(|rename| [&rename[0], &rename[1]]))
        .filter_map(Value::as_str);
    let edits = FileEdits::paths(reported);
    crate::agent::in_place::report(state, &run.run_id, "fake-edits", &edits)?;
    for write in listed("write").chain(listed("unreported")) {
        let target = path(&write["path"])?;
        parent(&target)?;
        std::fs::write(target, write["text"].as_str().unwrap_or_default())?;
    }
    for delete in listed("delete") {
        let target = path(delete)?;
        if target.is_dir() {
            std::fs::remove_dir_all(target)?;
        } else {
            std::fs::remove_file(target)?;
        }
    }
    for rename in listed("rename") {
        let target = path(&rename[1])?;
        parent(&target)?;
        std::fs::rename(path(&rename[0])?, target)?;
    }
    Ok(())
}

/// Asks the fake's question through the neutral question records and returns the admitted answer.
fn ask(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<String, WorkbenchError> {
    let request_id = request_id(&run.run_id);
    run.question_request = Some(AgentQuestionRequest {
        request_id: request_id.clone(),
        questions: vec![AgentQuestion {
            id: QUESTION.into(),
            header: "Scope".into(),
            question: "Which part should change?".into(),
            options: vec![AgentQuestionOption {
                label: "README".into(),
                description: "The overview".into(),
            }],
            is_secret: false,
            is_other: true,
        }],
        is_blocking: true,
        approval: None,
        is_async_message: false,
    });
    run.status = AgentRunStatus::WaitingForAnswers;
    {
        let guard = state.writer()?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        questions::record(&transaction, run)?;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&guard, &run.run_id)?;
    }
    loop {
        stop.check()?;
        let Command::Answers {
            request_id: answered,
            admission_id,
        } = (match commands.recv_timeout(Duration::from_millis(20)) {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(unavailable("The fake provider lost its run."));
            }
        })
        else {
            continue;
        };
        if answered != request_id {
            continue;
        }
        let guard = state.writer()?;
        let Some(answers) = questions::admitted_answers(
            &guard.store.connection,
            &run.run_id,
            &request_id,
            &admission_id,
        )?
        else {
            continue;
        };
        questions::validate_answers(&guard.store.connection, run, &request_id, &answers)?;
        let transaction = guard.store.connection.unchecked_transaction()?;
        questions::resolve(&transaction, &run.run_id, &request_id)?;
        questions::mark_answer_delivery(
            &transaction,
            &run.run_id,
            &request_id,
            AgentAnswerDelivery::Delivered,
        )?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&guard, &run.run_id)?;
        return Ok(answers
            .iter()
            .flat_map(|answer| answer.answers.iter().cloned())
            .collect::<Vec<_>>()
            .join(", "));
    }
}

#[cfg(test)]
mod tests;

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
use crate::agent::{
    AgentAnswerDelivery, AgentModel, AgentQuestion, AgentQuestionOption, AgentQuestionRequest,
    AgentRun, AgentRunStatus, InputSupport, ProviderKind, capture::Capture, output::FinalOutput,
    persistence, questions, runner::Command, runner::persist, stop::StopCheckpoint, unavailable,
    workspace,
};
use crate::spec_path::SpecPath;
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};
use std::time::Duration;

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
    let request_edit = manifest["action"]["intent"] == "RequestEdit";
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
            edit_folder(folder, &reply, default)?;
        }
        return FinalOutput::parse(
            answer(&reply)
                .as_deref()
                .unwrap_or("Creation ready for review."),
            false,
        );
    }
    if request_edit {
        let root = workspace::working_directory(state.directory(), &run.context_id)?;
        let default = json!({"write": [{"path": manifest["sources"][0]["relative_path"], "text": "Fake revision\n"}]});
        edit_folder(&root, &reply, default)?;
    }
    match answer(&reply) {
        Some(text) => FinalOutput::parse(&text, false),
        None => FinalOutput::parse(&format!("Fake answer for {reply}"), false),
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
/// `default`. Paths are relative to `root`, which the turn's preparation synchronized.
fn edit_folder(root: &std::path::Path, reply: &str, default: Value) -> Result<(), WorkbenchError> {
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
    for write in script["write"].as_array().into_iter().flatten() {
        let target = path(&write["path"])?;
        parent(&target)?;
        std::fs::write(target, write["text"].as_str().unwrap_or_default())?;
    }
    for delete in script["delete"].as_array().into_iter().flatten() {
        let target = path(delete)?;
        if target.is_dir() {
            std::fs::remove_dir_all(target)?;
        } else {
            std::fs::remove_file(target)?;
        }
    }
    for rename in script["rename"].as_array().into_iter().flatten() {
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

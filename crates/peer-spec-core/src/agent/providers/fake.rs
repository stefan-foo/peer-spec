//! A test-only second provider (SCN-235, SCN-252). It runs in-process, starts no executable and
//! shares nothing with Codex: it reaches the run only through the neutral `agent` modules, which
//! is what proves them provider-neutral.
//!
//! Every turn follows one script: it streams its answer as provisional text in two snapshots,
//! asks one blocking clarification question and waits for the admitted answer on the run's
//! command channel, then completes with an answer that quotes the reply and, for Request edit, a
//! proposal that replaces the first captured file. It cannot compact context
//! ([`ProviderKind::compact_context`](super::ProviderKind::compact_context)).
use crate::agent::{
    AgentAnswerDelivery, AgentModel, AgentQuestion, AgentQuestionOption, AgentQuestionRequest,
    AgentRun, AgentRunStatus, ProviderKind, capture::Capture, output::FinalOutput, persistence,
    questions, runner::Command, runner::persist, stop::StopCheckpoint, unavailable,
};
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
    if capture.uses_creation()? {
        std::fs::create_dir_all(capture.scratch.join("proposals"))?;
        let source = "# Requirements\nExact staged bytes\r\n";
        std::fs::write(capture.scratch.join("proposals/requirements.md"), source)?;
        // JSON answers supply bounded failure cases in creation tests. The ordinary script
        // returns one staged and two inline files, including a subfolder.
        let creation = serde_json::from_str::<Value>(&reply).unwrap_or_else(|_| json!({
            "rationale":"Create the reviewed specification", "predecessor_id":manifest["project"]["pending_creation"]["summary"]["proposal_id"],
            "title":"Export specification", "root":manifest["project"]["roots"][0], "folder":"Exports",
            "files":[{"relative_path":"requirements.md","staged_file":{"relative_path":"proposals/requirements.md","digest":crate::files::digest(source.as_bytes())}},
                     {"relative_path":"design.md","source":"# Design\n"}, {"relative_path":"adrs/ADR-001.md","source":"# Decision\n"}]
        }));
        return FinalOutput::parse(
            &json!({"answer": "Creation ready for review", "creation": creation}).to_string(),
            true,
        );
    }
    let proposal = (manifest["action"]["intent"] == "RequestEdit").then(|| {
        let source = &manifest["sources"][0];
        json!({"rationale": "Proposed by the fake provider", "predecessor_id": null,
            "edits": [{"relative_path": source["relative_path"],
                "expected_revision": source["digest"], "after_source": "Fake revision\n"}]})
    });
    FinalOutput::parse(
        &json!({"answer": format!("Fake answer for {reply}"), "proposal": proposal}).to_string(),
        false,
    )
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
        is_async_message: false,
    });
    run.status = AgentRunStatus::WaitingForAnswers;
    {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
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
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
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

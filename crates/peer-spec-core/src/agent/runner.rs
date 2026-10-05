//! One worker owns one provider turn, matches every event to it and commits attributed terminal output.
use super::{
    capture::Capture,
    transport::{Transport, unavailable},
    *,
};
use crate::{CoreState, WorkbenchError};
#[cfg(test)]
use rusqlite::params;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, mpsc};
#[cfg(test)]
use std::time::{Duration, Instant};

mod context;
mod session;
use session::drive_turn;

/// Control commands are delivered only to their owning worker; cancellation has a separate signal.
pub(super) enum Command {
    Answers {
        request_id: String,
        admission_id: String,
    },
}
pub(super) fn execute(
    state: Arc<CoreState>,
    mut run: AgentRun,
    configuration: AgentConfiguration,
    capture: Capture,
    cancellation: Cancellation,
    commands: mpsc::Receiver<Command>,
) -> Result<(), WorkbenchError> {
    let outcome = turn(
        &state,
        &mut run,
        &configuration,
        &capture,
        &cancellation,
        &commands,
    );
    run.question_request = None;
    let outcome = outcome
        .and_then(|output| finish(&state, &run, &output))
        .and_then(|_| super::reconciliation::execute(&state, &run, &cancellation));
    if let Err(error) = outcome {
        let cancellation_error = check_cancelled(&state, &run, &cancellation).err();
        run.status = if cancellation.check().is_err() {
            AgentRunStatus::Stopped
        } else {
            AgentRunStatus::Failed
        };
        run.error = Some(match cancellation_error {
            Some(checkpoint) => format!("{error}. Cancellation checkpoint: {checkpoint}"),
            None => error.to_string(),
        });
        // A failed terminal write leaves its reservation for lease-based recovery and is returned
        // through the owned worker's join result; it must not become a false Stop acknowledgement.
        persist(&state, &run)?;
    }
    let state = state
        .writer()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    scheduling::settle_mode_transition(&state.store, &run.specification_id)?;
    persistence::publish_run(&state, &run.run_id)
}

/// One short writer section per persisted run snapshot, published after its commit.
fn persist(state: &Arc<CoreState>, run: &AgentRun) -> Result<(), WorkbenchError> {
    let state = state
        .writer()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    persistence::save_published(&state, run)
}
fn finish(
    state: &Arc<CoreState>,
    run: &AgentRun,
    output: &output::CompletedOutput,
) -> Result<(), WorkbenchError> {
    output::commit(state, run, output)
}
fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    cancellation: &Cancellation,
    commands: &mpsc::Receiver<Command>,
) -> Result<output::CompletedOutput, WorkbenchError> {
    if configuration.debug_diagnostics {
        // Keep the exact app-supplied input separate from transport metadata. This contains
        // references to the retained capture, not credentials or provider-generated context.
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut context_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(
                capture
                    .directory
                    .parent()
                    .ok_or_else(|| unavailable("Capture parent unavailable."))?
                    .join("provider-context.json"),
            )?;
        serde_json::to_writer_pretty(
            &mut context_file,
            &json!({
                "version":1, "run_id":run.run_id, "conversation_id":run.conversation_id,
                "context_id":run.context_id, "configuration":configuration,
                "repository":capture.repository, "capture_directory":capture.directory,
                "capture_digest":capture.digest, "scratch":capture.scratch,
                "developer_instructions":continuity::INSTRUCTIONS, "prepared_prompt":capture.prompt,
                "submission_evidence":"The matching transport request_sent event for turn/start records submission."
            }),
        )?;
        context_file.flush()?;
    }
    check_cancelled(state, run, cancellation)?;
    let discovery = policy::discover(
        Path::new(&configuration.executable_path),
        &capture.repository.working_directory,
        &capture.scratch,
        cancellation,
        configuration.debug_diagnostics,
    )?;
    check_cancelled(state, run, cancellation)?;
    policy::validate_selection(configuration, &discovery.models)?;
    let verify_protocol = if capture.skill_inputs.is_empty() {
        super::prompt_protocol::verify
    } else {
        super::prompt_protocol::verify_skills
    };
    verify_protocol(
        Path::new(&configuration.executable_path),
        &capture.scratch,
        cancellation,
    )?;
    policy::verify_runtime(
        Path::new(&configuration.executable_path),
        &capture.scratch,
        configuration,
        cancellation,
    )?;
    let overrides = policy::run_overrides(
        discovery.overrides,
        &capture.directory,
        &capture.repository.root,
        &capture.scratch,
        configuration,
    )?;
    let mut transport = Transport::spawn(
        Path::new(&configuration.executable_path),
        &capture.repository.working_directory,
        &capture.scratch,
        &overrides,
        cancellation,
        configuration.debug_diagnostics,
    )?;

    capture.repository.verify()?;
    check_cancelled(state, run, cancellation)?;
    let response = open_thread(
        state,
        run,
        configuration,
        capture,
        &overrides,
        &mut transport,
        cancellation,
    )?;
    let thread_id = response["thread"]["id"]
        .as_str()
        .ok_or_else(continuity::refused)?
        .to_owned();
    context::maintain(
        state,
        run,
        capture,
        &thread_id,
        &mut transport,
        cancellation,
    )?;
    run.effective_model = response["model"].as_str().map(str::to_owned);
    run.effective_reasoning_effort = response["reasoningEffort"].as_str().map(str::to_owned);
    check_cancelled(state, run, cancellation)?;
    if !capture.skill_inputs.is_empty() {
        skills::validate_mentions(
            &capture.skill_selection_source,
            configuration,
            &capture.repository,
            &capture.scratch,
            cancellation,
        )?;
    }
    let prompt = capture.turn_prompt()?;
    let mut input = vec![json!({"type":"text","text":prompt})];
    input.extend(capture.skill_inputs.iter().cloned());
    let additional_context = capture.additional_context()?;
    {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::pending(&guard.store.connection, run)?;
    }
    let start_id = transport.begin_request(
        "turn/start",
        json!({"threadId":thread_id,"model":configuration.model,"effort":configuration.reasoning_effort,
            "input":input,"additionalContext":additional_context,
            "clientUserMessageId":run.run_id,"outputSchema":if capture.is_reconciliation()?{output::reconciliation_schema()}else{output::schema()}}),
    )?;
    drive_turn(
        state,
        run,
        capture,
        cancellation,
        commands,
        transport,
        thread_id,
        start_id,
    )
}

/// Establishes continuity before any user turn; never substitutes start for a rejected resume.
fn open_thread(
    state: &Arc<CoreState>,
    run: &AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    overrides: &[(String, String)],
    transport: &mut Transport,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let continuation = {
        let state = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::load(&state.store.connection, run)?
    };
    let mut requested = continuity::requested(configuration, capture, overrides)?;
    let settings = policy::verify_integrations(transport, &capture.repository.working_directory)?;
    requested["effectiveSettingsDigest"] =
        json!(crate::files::digest(&serde_json::to_vec(&settings)?));
    if let Some(boundary) = &continuation.boundary {
        boundary
            .verify_requested(&requested)
            .map_err(|_| continuity::refused())?;
    }
    capture.write_turn_context(
        &continuation.sent_messages,
        continuation.thread_id.is_some()
            && continuation
                .boundary
                .as_ref()
                .is_some_and(|b| b.input_version == 1),
    )?;
    let runtime_workspace_roots = policy::runtime_workspace_roots(
        &capture.repository.root,
        &capture.directory,
        configuration,
    )?;
    let mut params = json!({"cwd":capture.repository.working_directory,"model":configuration.model,
        "approvalPolicy":"never","permissions":"peer-ask","developerInstructions":continuity::INSTRUCTIONS,
        "runtimeWorkspaceRoots":runtime_workspace_roots});
    let method = if let Some(id) = &continuation.thread_id {
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    } else {
        params["allowProviderModelFallback"] = json!(false);
        params["ephemeral"] = json!(false);
        "thread/start"
    };
    {
        let state = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::pending(&state.store.connection, run)?;
    }
    let response = match transport.request_checked(method, params, &|| {
        check_cancelled(state, run, cancellation)
    }) {
        Ok(response) => response,
        Err(error) => {
            if transport.last_request_rejected() {
                let guard = state
                    .writer()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                continuity::clear_pending(&guard.store.connection, run)?;
            }
            return Err(error);
        }
    };
    let boundary =
        continuity::Boundary::from_response(requested, &response, configuration, capture)
            .map_err(|_| continuity::refused())?;
    capture
        .repository
        .verify()
        .map_err(|_| continuity::refused())?;
    let thread_id = response["thread"]["id"]
        .as_str()
        .ok_or_else(continuity::refused)?
        .to_owned();
    if continuation
        .thread_id
        .as_ref()
        .is_some_and(|id| id != &thread_id)
        || continuation
            .boundary
            .as_ref()
            .is_some_and(|previous| previous.effective_boundary() != boundary.effective_boundary())
    {
        return Err(continuity::refused());
    }
    {
        let state = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::bind(&state.store.connection, run, &thread_id, &boundary)?;
        if let Some(name) = response["thread"]["name"].as_str() {
            if continuity::owns_discussion(&state.store.connection, run)? {
                crate::conversations::adopt_provider_title(
                    &state.store.connection,
                    &run.conversation_id,
                    name,
                )?;
                crate::conversations::publish_changed(&state, &run.conversation_id)?;
            }
        }
    }
    Ok(response)
}

/// Durable remote cancellation is observed between bounded transport/preparation operations.
fn check_cancelled(
    state: &Arc<CoreState>,
    run: &AgentRun,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    // A committed stop request is visible through the read pool; polling never takes the writer.
    let reads = state
        .reads()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    if persistence::cancellation_requested(&reads, &run.run_id)? {
        cancellation.cancel();
    }
    cancellation.check()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

    /// Exercises durable cancellation and commit fencing with a synthetic retained run; no provider starts.
    #[test]
    fn remote_stop_reaches_worker_token_and_refuses_a_late_terminal_answer_atomically() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        let database = fixture.database();
        database.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)", params![run.run_id,run.conversation_id,run.specification_id,uuid::Uuid::new_v4().to_string()]).unwrap();
        let cancellation = Cancellation::new();
        check_cancelled(&app.core, &run, &cancellation).unwrap();
        database
            .execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&run.run_id],
            )
            .unwrap();
        assert!(check_cancelled(&app.core, &run, &cancellation).is_err());
        assert!(cancellation.check().is_err());
        let result = serde_json::from_value::<output::CompletedOutput>(
            json!({"answer":"Late synthetic answer", "proposal":null}),
        )
        .unwrap();
        assert!(finish(&app.core, &run, &result).is_err());
        assert_eq!(app.list_messages(&run.conversation_id, 0).unwrap().len(), 1);
        assert_eq!(
            database
                .query_row(
                    "SELECT COUNT(*) FROM agent_result_receipts WHERE run_id=?1",
                    [&run.run_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        assert_eq!(
            app.agent_run(&run.run_id).unwrap().status,
            AgentRunStatus::Running,
            "refused publication never invents a completed outcome"
        );
        run.status = AgentRunStatus::Stopped;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        assert_eq!(
            database
                .query_row(
                    "SELECT COUNT(*) FROM agent_reservations WHERE run_id=?1",
                    [&run.run_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
    }
}

#[cfg(test)]
#[path = "continuity_tests.rs"]
mod continuity_tests;

#[cfg(test)]
#[path = "session_protocol_tests.rs"]
mod session_protocol_tests;

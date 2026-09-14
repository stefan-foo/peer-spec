//! One worker owns one provider turn, matches every event to it and commits attributed terminal output.
use super::{
    capture::Capture,
    transport::{Transport, unavailable},
    *,
};
use crate::{State, WorkbenchError};
#[cfg(test)]
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// Control commands are delivered only to their owning worker; cancellation has a separate signal.
pub(super) enum Command {
    Answers {
        request_id: String,
        admission_id: String,
    },
}
/// The pinned provider's live user-input request. Required turn identities cannot be omitted.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuestionRequest {
    thread_id: String,
    turn_id: String,
    questions: Vec<Question>,
}
/// Untrusted provider question metadata is bounded before native presentation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    id: String,
    header: String,
    question: String,
    options: Option<Vec<AgentQuestionOption>>,
    #[serde(default)]
    is_secret: bool,
}

pub(super) fn execute(
    state: Arc<Mutex<State>>,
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
    let outcome = outcome.and_then(|output| finish(&state, &run, &output));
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
    Ok(())
}

fn persist(state: &Arc<Mutex<State>>, run: &AgentRun) -> Result<(), WorkbenchError> {
    let state = state
        .lock()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    persistence::save(&state.store.connection, run)
}
fn finish(
    state: &Arc<Mutex<State>>,
    run: &AgentRun,
    output: &output::CompletedOutput,
) -> Result<(), WorkbenchError> {
    let state = state
        .lock()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    output::commit(&state, run, output)
}
fn turn(
    state: &Arc<Mutex<State>>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    cancellation: &Cancellation,
    commands: &mpsc::Receiver<Command>,
) -> Result<output::CompletedOutput, WorkbenchError> {
    check_cancelled(state, run, cancellation)?;
    let discovery = policy::discover(
        Path::new(&configuration.executable_path),
        &capture.repository.working_directory,
        &capture.scratch,
        cancellation,
    )?;
    check_cancelled(state, run, cancellation)?;
    policy::validate_selection(configuration, &discovery.models)?;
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
    run.effective_model = response["model"].as_str().map(str::to_owned);
    run.effective_reasoning_effort = response["reasoningEffort"].as_str().map(str::to_owned);
    check_cancelled(state, run, cancellation)?;
    let start_id=transport.begin_request("turn/start",json!({"threadId":thread_id,"model":configuration.model,"effort":configuration.reasoning_effort,"input":[{"type":"text","text":capture.prompt}],"clientUserMessageId":run.run_id,"outputSchema":output::schema()}))?;
    run.status = AgentRunStatus::Running;
    persist(state, run)?;
    let mut turn_id = None::<String>;
    let mut pending_request = None::<Value>;
    let mut output = output::OutputStream::default();
    let mut last_save = Instant::now();
    loop {
        if let Err(error) = check_cancelled(state, run, cancellation) {
            if let Some(id) = &turn_id {
                let _ = transport
                    .begin_request("turn/interrupt", json!({"threadId":thread_id,"turnId":id}));
            }
            transport.terminate();
            return Err(error);
        }
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Answers {
                    request_id,
                    admission_id,
                } => {
                    let answers = {
                        let state = state
                            .lock()
                            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                        questions::admitted_answers(
                            &state.store.connection,
                            &run.run_id,
                            &request_id,
                            &admission_id,
                        )?
                    };
                    // A command can outlive a failed admission commit; only its durable receipt permits delivery.
                    let Some(answers) = answers else {
                        continue;
                    };
                    questions::validate_answers(run, &request_id, &answers)?;
                    let request = pending_request.take().ok_or_else(|| {
                        unavailable("This clarification request is no longer live.")
                    })?;
                    let mut values = serde_json::Map::new();
                    for answer in &answers {
                        values.insert(
                            answer.question_id.clone(),
                            json!({"answers":answer.answers}),
                        );
                    }
                    transport.send(&json!({"id":request,"result":{"answers":values}}))?;
                    run.question_request = None;
                    run.status = AgentRunStatus::Running;
                    persist(state, run)?;
                }
            }
        }
        let Some(frame) = transport.receive(Duration::from_millis(100))? else {
            continue;
        };
        if frame.id == Some(json!(start_id)) && frame.method.is_none() {
            if frame.error.is_some() {
                return Err(unavailable(
                    "Codex rejected the submitted turn. The saved message and capture remain available.",
                ));
            }
            let response = frame
                .result
                .ok_or_else(|| unavailable("Missing turn response."))?;
            turn_id = Some(
                response["turn"]["id"]
                    .as_str()
                    .ok_or_else(|| unavailable("Missing provider turn identity."))?
                    .into(),
            );
            {
                let state = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                continuity::acknowledged(&state.store.connection, run, capture)?;
            }
            continue;
        }
        let Some(method) = frame.method.as_deref() else {
            continue;
        };
        let params = &frame.params;
        if params["threadId"].as_str() != Some(&thread_id) {
            continue;
        }
        if method == "turn/started" && turn_id.is_none() {
            turn_id = params["turn"]["id"].as_str().map(str::to_owned);
        }
        let event_turn = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if event_turn != turn_id.as_deref() {
            continue;
        }
        if let Some(id) = frame.id {
            if method != "item/tool/requestUserInput" {
                return Err(unavailable(
                    "The provider requested a tool or approval outside this execution profile.",
                ));
            }
            if pending_request.is_some() {
                return Err(unavailable(
                    "The provider sent overlapping clarification requests.",
                ));
            }
            let request: QuestionRequest = serde_json::from_value(frame.params)?;
            if request.thread_id != thread_id || Some(&request.turn_id) != turn_id.as_ref() {
                continue;
            }
            if request.questions.is_empty() || request.questions.len() > 3 {
                return Err(unavailable(
                    "Provider clarification exceeds the supported 1–3 questions.",
                ));
            }
            let mut questions = Vec::new();
            let mut ids = HashSet::new();
            for question in request.questions {
                let options = question.options.unwrap_or_default();
                if !ids.insert(question.id.clone())
                    || question.id.is_empty()
                    || question.question.len() > 8192
                    || question.header.len() > 256
                    || options.len() > 8
                    || options
                        .iter()
                        .any(|o| o.label.len() > 1024 || o.description.len() > 8192)
                {
                    return Err(unavailable(
                        "Provider clarification metadata exceeds its bounds.",
                    ));
                }
                if question.is_secret {
                    return Err(unavailable(
                        "Secret credential questions are not supported in discussions. Complete authentication through Codex's account flow.",
                    ));
                }
                questions.push(AgentQuestion {
                    id: question.id,
                    header: question.header,
                    question: question.question,
                    options,
                    is_secret: false,
                });
            }
            let request_id = serde_json::to_string(&id)?;
            pending_request = Some(id);
            run.question_request = Some(AgentQuestionRequest {
                request_id,
                questions,
            });
            run.status = AgentRunStatus::WaitingForAnswers;
            {
                let state = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                let transaction = state.store.connection.unchecked_transaction()?;
                questions::record(&transaction, run)?;
                persistence::save(&transaction, run)?;
                transaction.commit()?;
            }
            continue;
        }
        match method {
            "item/started" => {
                if params["item"]["type"] == "agentMessage" {
                    output.started(&params["item"])?;
                }
            }
            "item/agentMessage/delta" => {
                let id = params["itemId"]
                    .as_str()
                    .ok_or_else(|| unavailable("Agent output item identity is unavailable."))?;
                let delta = params["delta"]
                    .as_str()
                    .ok_or_else(|| unavailable("Agent output delta is invalid."))?;
                output.delta(id, delta)?;
                run.provisional_text = output.provisional();
                if last_save.elapsed() > Duration::from_millis(200) {
                    persist(state, run)?;
                    last_save = Instant::now();
                }
            }
            "item/completed" => {
                let item = &params["item"];
                if item["type"] == "agentMessage" {
                    output.completed(item)?;
                    run.provisional_text = output.provisional();
                    persist(state, run)?;
                } else if matches!(
                    item["type"].as_str(),
                    Some(
                        "mcpToolCall"
                            | "webSearch"
                            | "imageGeneration"
                            | "collabAgentToolCall"
                            | "dynamicToolCall"
                    )
                ) {
                    return Err(unavailable(
                        "Provider used a tool outside the verified Ask profile.",
                    ));
                }
            }
            "turn/completed" => {
                let status = params["turn"]["status"]
                    .as_str()
                    .ok_or_else(|| unavailable("Provider terminal status is missing."))?;
                if status != "completed" {
                    return Err(unavailable(&format!(
                        "Codex turn ended with status {status}. Retained output is provisional."
                    )));
                }
                if pending_request.is_some() {
                    return Err(unavailable(
                        "Provider completed with an unanswered clarification.",
                    ));
                }
                let completed = output.finish()?;
                // Output is not durable completion until the owned process and host are stopped/reaped.
                transport.terminate();
                return Ok(completed);
            }
            "error" => {
                return Err(unavailable(
                    "Codex reported a turn error. Retained output is provisional.",
                ));
            }
            _ => {}
        }
    }
}

/// Establishes continuity before any user turn; never substitutes start for a rejected resume.
fn open_thread(
    state: &Arc<Mutex<State>>,
    run: &AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    overrides: &[(String, String)],
    transport: &mut Transport,
    cancellation: &Cancellation,
) -> Result<Value, WorkbenchError> {
    let continuation = {
        let state = state
            .lock()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::load(&state.store.connection, run)?
    };
    {
        let state = state
            .lock()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::pending(&state.store.connection, run)?;
    }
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
        continuation.thread_id.is_some(),
    )?;
    let mut params = json!({"cwd":capture.repository.working_directory,"model":configuration.model,
        "approvalPolicy":"never","permissions":"peer-ask","developerInstructions":continuity::INSTRUCTIONS,
        "runtimeWorkspaceRoots":[capture.repository.root,capture.directory]});
    let method = if let Some(id) = &continuation.thread_id {
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    } else {
        params["allowProviderModelFallback"] = json!(false);
        params["ephemeral"] = json!(false);
        "thread/start"
    };
    let response = transport
        .request_checked(method, params, &|| {
            check_cancelled(state, run, cancellation)
        })
        .map_err(|error| unavailable(&format!("{error} {}", continuity::refused())))?;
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
            .is_some_and(|previous| previous != &boundary)
    {
        return Err(continuity::refused());
    }
    {
        let state = state
            .lock()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::bind(&state.store.connection, run, &thread_id, &boundary)?;
    }
    Ok(response)
}

/// Durable remote cancellation is observed between bounded transport/preparation operations.
fn check_cancelled(
    state: &Arc<Mutex<State>>,
    run: &AgentRun,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    let state = state
        .lock()
        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
    if persistence::cancellation_requested(&state.store.connection, &run.run_id)? {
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
        persistence::save(&app.state().unwrap().store.connection, &run).unwrap();
        let database = fixture.database();
        database.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)", params![run.run_id,run.conversation_id,run.specification_id,uuid::Uuid::new_v4().to_string()]).unwrap();
        let cancellation = Cancellation::new();
        check_cancelled(&app.state, &run, &cancellation).unwrap();
        database
            .execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&run.run_id],
            )
            .unwrap();
        assert!(check_cancelled(&app.state, &run, &cancellation).is_err());
        assert!(cancellation.check().is_err());
        let result = serde_json::from_value::<output::CompletedOutput>(
            json!({"answer":"Late synthetic answer", "proposal":null}),
        )
        .unwrap();
        assert!(finish(&app.state, &run, &result).is_err());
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
        persistence::save(&app.state().unwrap().store.connection, &run).unwrap();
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

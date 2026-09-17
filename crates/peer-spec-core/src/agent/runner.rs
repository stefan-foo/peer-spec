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
use std::collections::{HashMap, HashSet};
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
    #[serde(default = "blocking_question")]
    is_blocking: bool,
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
    #[serde(default = "blocking_question")]
    is_other: bool,
}

fn blocking_question() -> bool {
    true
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
            .lock()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::pending(&guard.store.connection, run)?;
    }
    let start_id = transport.begin_request(
        "turn/start",
        json!({"threadId":thread_id,"model":configuration.model,"effort":configuration.reasoning_effort,
            "input":input,"additionalContext":additional_context,
            "clientUserMessageId":run.run_id,"outputSchema":output::schema()}),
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

/// Routes turn events and independent request acknowledgements on one owned transport.
fn drive_turn(
    state: &Arc<Mutex<State>>,
    run: &mut AgentRun,
    capture: &Capture,
    cancellation: &Cancellation,
    commands: &mpsc::Receiver<Command>,
    mut transport: Transport,
    thread_id: String,
    start_id: u64,
) -> Result<output::CompletedOutput, WorkbenchError> {
    run.status = AgentRunStatus::Running;
    persist(state, run)?;
    let mut turn_id = None::<String>;
    let mut pending_questions = HashMap::<String, (Value, bool)>::new();
    let mut answered_requests = HashSet::<String>::new();
    let mut pending_steering = None::<(u64, String, Instant)>;
    let mut skill_preparation = None::<skill_steering::Preparation>;
    let mut async_items = HashSet::<String>::new();
    let mut async_questions = HashSet::<String>::new();
    let mut completed_async_items = HashSet::<String>::new();
    let mut pending_async_answers = HashMap::<u64, (String, Instant)>::new();
    let mut terminal_received = false;
    let mut start_acknowledged = false;
    let start_deadline = Instant::now() + Duration::from_secs(30);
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
                    let state_guard = state
                        .lock()
                        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                    if async_questions.remove(&request_id) {
                        if terminal_received {
                            questions::mark_answer_delivery(
                                &state_guard.store.connection,
                                &run.run_id,
                                &request_id,
                                AgentAnswerDelivery::Posted,
                            )?;
                            continue;
                        }
                        let text = questions::formatted_answers(
                            &state_guard.store.connection,
                            &run.run_id,
                            &request_id,
                        )?;
                        let target = turn_id
                            .as_deref()
                            .ok_or_else(|| unavailable("Async answer has no active turn."))?;
                        drop(state_guard);
                        let rpc = transport.begin_request("turn/steer", json!({"threadId":thread_id,"expectedTurnId":target,"input":[{"type":"text","text":text}]}))?;
                        pending_async_answers
                            .insert(rpc, (request_id, Instant::now() + Duration::from_secs(30)));
                        continue;
                    }
                    // A provider resolution can race a queued answer. Keep its retained draft;
                    // do not fail the whole turn or answer a different live request.
                    let Some((request, _)) = pending_questions.remove(&request_id) else {
                        continue;
                    };
                    questions::validate_answers(
                        &state_guard.store.connection,
                        run,
                        &request_id,
                        &answers,
                    )?;
                    let mut values = serde_json::Map::new();
                    for answer in &answers {
                        values.insert(
                            answer.question_id.clone(),
                            json!({"answers":answer.answers}),
                        );
                    }
                    drop(state_guard);
                    transport.send(&json!({"id":request,"result":{"answers":values}}))?;
                    if answered_requests.len() >= 100 {
                        return Err(unavailable("Provider exceeded 100 unacknowledged answers."));
                    }
                    answered_requests.insert(request_id.clone());
                    {
                        let guard = state
                            .lock()
                            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                        questions::resolve(&guard.store.connection, &run.run_id, &request_id)?;
                    }
                    run.question_request = None;
                    run.status = if pending_questions.values().any(|(_, blocking)| *blocking) {
                        AgentRunStatus::WaitingForAnswers
                    } else {
                        AgentRunStatus::Running
                    };
                    persist(state, run)?;
                }
            }
        }
        if !start_acknowledged && Instant::now() >= start_deadline {
            return Err(unavailable(
                "Codex did not acknowledge turn/start within 30 seconds. Delivery remains uncertain; no retry was sent.",
            ));
        }
        if let Some((_, id, deadline)) = &pending_steering {
            if Instant::now() >= *deadline {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                steering::complete(
                    &guard.store.connection,
                    id,
                    AgentSteeringStatus::Uncertain,
                    Some(
                        "Codex did not acknowledge steering within 30 seconds. This request will not be resent.",
                    ),
                )?;
                pending_steering = None;
            }
        }
        let expired: Vec<u64> = pending_async_answers
            .iter()
            .filter(|(_, (_, deadline))| Instant::now() >= *deadline)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            if let Some((request, _)) = pending_async_answers.remove(&id) {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                questions::mark_answer_delivery(
                    &guard.store.connection,
                    &run.run_id,
                    &request,
                    AgentAnswerDelivery::Uncertain,
                )?;
            }
        }
        if terminal_received {
            if let Some(preparation) = skill_preparation.take() {
                let request_id = preparation.request_id.clone();
                drop(preparation);
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                steering::complete(
                    &guard.store.connection,
                    &request_id,
                    AgentSteeringStatus::Rejected,
                    Some(
                        "The turn ended before the selected skills were prepared. No steering was sent.",
                    ),
                )?;
            }
        }
        if terminal_received
            && start_acknowledged
            && pending_steering.is_none()
            && pending_async_answers.is_empty()
        {
            let guard = state
                .lock()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            questions::finish(&guard.store.connection, &run.run_id)?;
            run.question_request = None;
            run.status = AgentRunStatus::Running;
            persistence::save(&guard.store.connection, run)?;
            drop(guard);
            let completed = output.finish()?;
            transport.terminate();
            return Ok(completed);
        }
        if start_acknowledged
            && !terminal_received
            && run.status == AgentRunStatus::Running
            && pending_steering.is_none()
            && skill_preparation.is_none()
        {
            let delivery = {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                steering::claim(&guard.store.connection, &run.run_id)?
            };
            if let Some(delivery) = delivery {
                if delivery.thread_id != thread_id || Some(&delivery.turn_id) != turn_id.as_ref() {
                    return Err(unavailable(
                        "Steering belongs to a different provider turn.",
                    ));
                }
                skill_preparation = Some(skill_steering::Preparation::start(delivery, capture)?);
            }
        }
        if !terminal_received
            && run.status == AgentRunStatus::Running
            && skill_preparation
                .as_ref()
                .is_some_and(|preparation| preparation.is_finished())
        {
            let preparation = skill_preparation
                .take()
                .ok_or_else(|| unavailable("Skill preparation is unavailable."))?;
            let request_id = preparation.request_id.clone();
            let target = preparation.turn_id.clone();
            match preparation.finish() {
                Ok(prepared) => {
                    let mut input = vec![json!({"type":"text","text":prepared.text})];
                    input.extend(prepared.inputs);
                    let rpc = transport.begin_request(
                        "turn/steer",
                        json!({"threadId":thread_id,"expectedTurnId":target,"input":input}),
                    )?;
                    pending_steering =
                        Some((rpc, request_id, Instant::now() + Duration::from_secs(30)));
                }
                Err(error) => {
                    let guard = state
                        .lock()
                        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                    steering::complete(
                        &guard.store.connection,
                        &request_id,
                        AgentSteeringStatus::Rejected,
                        Some(&error.to_string()),
                    )?;
                }
            }
        }
        let frame = match transport.receive(Duration::from_millis(100)) {
            Ok(Some(frame)) => frame,
            Ok(None) => continue,
            Err(_) if terminal_received && start_acknowledged => {
                // A confirmed answer remains valid if only a later steering receipt was lost.
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                steering::finish(&guard.store.connection, &run.run_id)?;
                questions::finish(&guard.store.connection, &run.run_id)?;
                run.question_request = None;
                run.status = AgentRunStatus::Running;
                persistence::save(&guard.store.connection, run)?;
                drop(guard);
                let completed = output.finish()?;
                transport.terminate();
                return Ok(completed);
            }
            Err(error) => return Err(error),
        };
        if frame.method.is_none() {
            if let Some(rpc) = frame.id.as_ref().and_then(Value::as_u64) {
                if let Some((request, _)) = pending_async_answers.remove(&rpc) {
                    let delivery = if frame.error.is_some() {
                        AgentAnswerDelivery::Posted
                    } else if frame.result.as_ref().and_then(|v| v["turnId"].as_str())
                        == turn_id.as_deref()
                    {
                        AgentAnswerDelivery::Delivered
                    } else {
                        AgentAnswerDelivery::Uncertain
                    };
                    let guard = state
                        .lock()
                        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                    let transaction = guard.store.connection.unchecked_transaction()?;
                    if delivery == AgentAnswerDelivery::Delivered {
                        continuity::acknowledge_answer(&transaction, run, &request)?;
                    }
                    questions::mark_answer_delivery(&transaction, &run.run_id, &request, delivery)?;
                    transaction.commit()?;
                    continue;
                }
            }
        }
        if frame.method.is_none()
            && pending_steering
                .as_ref()
                .is_some_and(|(rpc, _, _)| frame.id == Some(json!(rpc)))
        {
            let (_, id, _) = pending_steering
                .take()
                .ok_or_else(|| unavailable("Missing steering correlation."))?;
            let guard = state
                .lock()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let (status, detail) = if frame.error.is_some() {
                (
                    AgentSteeringStatus::Rejected,
                    Some(
                        "Codex rejected steering; the turn may have completed. The comment remains posted.",
                    ),
                )
            } else if frame.result.as_ref().and_then(|v| v["turnId"].as_str()) == turn_id.as_deref()
            {
                (AgentSteeringStatus::Delivered, None)
            } else {
                (
                    AgentSteeringStatus::Uncertain,
                    Some(
                        "Codex returned an unexpected steering identity; this request will not be resent.",
                    ),
                )
            };
            steering::complete(&guard.store.connection, &id, status, detail)?;
            continue;
        }
        if frame.id == Some(json!(start_id)) && frame.method.is_none() {
            if let Some(error) = &frame.error {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                continuity::clear_pending(&guard.store.connection, run)?;
                return Err(transport::rpc_rejection("turn/start", error));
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
                let transaction = state.store.connection.unchecked_transaction()?;
                continuity::acknowledged(&transaction, run, capture)?;
                steering::register(
                    &transaction,
                    run,
                    &thread_id,
                    turn_id
                        .as_deref()
                        .ok_or_else(|| unavailable("Missing provider turn identity."))?,
                )?;
                transaction.commit()?;
                start_acknowledged = true;
            }
            continue;
        }
        let Some(method) = frame.method.as_deref() else {
            continue;
        };
        let params = &frame.params;
        if let Some(id) = &frame.id {
            if method != "item/tool/requestUserInput" {
                transport.send(&json!({"id":id,"error":{"code":-32601,"message":"Peer Spec does not implement this provider callback."}}))?;
                continue;
            }
        }
        if params["threadId"].as_str() != Some(&thread_id) {
            if let Some(id) = &frame.id {
                transport.send(&json!({"id":id,"error":{"code":-32602,"message":"This request does not belong to the active discussion."}}))?;
            }
            continue;
        }
        if method == "thread/name/updated" {
            if let Some(name) = params["thread"]["name"]
                .as_str()
                .or_else(|| params["name"].as_str())
            {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                crate::conversations::adopt_provider_title(
                    &guard.store.connection,
                    &run.conversation_id,
                    name,
                )?;
            }
            continue;
        }
        if method == "serverRequest/resolved" {
            let request_id = serde_json::to_string(&params["requestId"])?;
            let awaiting_answer = pending_questions.remove(&request_id).is_some();
            let answered = answered_requests.remove(&request_id);
            if awaiting_answer || answered {
                let guard = state
                    .lock()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                questions::resolve(&guard.store.connection, &run.run_id, &request_id)?;
                if answered {
                    questions::mark_answer_delivery(
                        &guard.store.connection,
                        &run.run_id,
                        &request_id,
                        AgentAnswerDelivery::Delivered,
                    )?;
                }
                run.status = if pending_questions.values().any(|(_, blocking)| *blocking) {
                    AgentRunStatus::WaitingForAnswers
                } else {
                    AgentRunStatus::Running
                };
                persistence::save(&guard.store.connection, run)?;
            }
            continue;
        }
        if method == "turn/started" && turn_id.is_none() {
            turn_id = params["turn"]["id"].as_str().map(str::to_owned);
        }
        let event_turn = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if event_turn != turn_id.as_deref() {
            if let Some(id) = &frame.id {
                transport.send(&json!({"id":id,"error":{"code":-32602,"message":"This request does not belong to the active turn."}}))?;
            }
            continue;
        }
        if let Some(id) = frame.id {
            if method != "item/tool/requestUserInput" {
                transport.send(&json!({"id":id,"error":{"code":-32601,
                    "message":"Peer Spec does not implement this provider callback."}}))?;
                continue;
            }
            if pending_questions.len() >= 100 {
                return Err(unavailable(
                    "The provider exceeded 100 pending clarification requests.",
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
                    is_other: question.is_other,
                });
            }
            let request_id = serde_json::to_string(&id)?;
            if pending_questions
                .insert(request_id.clone(), (id, request.is_blocking))
                .is_some()
            {
                return Err(unavailable(
                    "Provider reused a live question request identity.",
                ));
            }
            run.question_request = Some(AgentQuestionRequest {
                request_id,
                questions,
                is_blocking: request.is_blocking,
                is_async_message: false,
            });
            run.status = if pending_questions.values().any(|(_, blocking)| *blocking) {
                AgentRunStatus::WaitingForAnswers
            } else {
                AgentRunStatus::Running
            };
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
                    if params["item"]["delivery"] == "async" {
                        let id = params["item"]["id"]
                            .as_str()
                            .filter(|id| !id.is_empty() && id.len() <= 1024)
                            .ok_or_else(|| unavailable("Async item identity is invalid."))?;
                        if async_items.len() >= 100 {
                            return Err(unavailable("Provider exceeded 100 async messages."));
                        }
                        async_items.insert(id.to_owned());
                        continue;
                    }
                    output.started(&params["item"])?;
                }
            }
            "item/agentMessage/delta" => {
                let id = params["itemId"]
                    .as_str()
                    .ok_or_else(|| unavailable("Agent output item identity is unavailable."))?;
                if async_items.contains(id) {
                    continue;
                }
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
                    if item["delivery"] == "async"
                        || item["id"]
                            .as_str()
                            .is_some_and(|id| async_items.contains(id))
                    {
                        if item["questions"].is_null()
                            || item["questions"].as_array().is_some_and(Vec::is_empty)
                        {
                            if run.provisional_text.is_empty() {
                                if let Some(text) = item["text"]
                                    .as_str()
                                    .filter(|text| text.len() <= 256 * 1024)
                                {
                                    run.provisional_text = text.to_owned();
                                    persist(state, run)?;
                                }
                            }
                            continue;
                        }
                        let request = async_question_request(item)?;
                        if completed_async_items.contains(&request.request_id) {
                            continue;
                        }
                        if completed_async_items.len() >= 100 {
                            return Err(unavailable("Provider exceeded 100 async messages."));
                        }
                        completed_async_items.insert(request.request_id.clone());

                        if async_questions.len() >= 100
                            || !async_questions.insert(request.request_id.clone())
                        {
                            return Err(unavailable(
                                "Async question identity was reused or exceeded its bound.",
                            ));
                        }
                        run.question_request = Some(request);
                        let guard = state
                            .lock()
                            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                        let transaction = guard.store.connection.unchecked_transaction()?;
                        questions::record(&transaction, run)?;
                        persistence::save(&transaction, run)?;
                        transaction.commit()?;
                        continue;
                    }
                    output.completed(item)?;
                    run.provisional_text = output.provisional();
                    persist(state, run)?;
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
                // Outstanding answer receipts can arrive after the terminal event.
                pending_questions.clear();
                terminal_received = true;
            }
            "error" => {
                if params["willRetry"] == true {
                    // Codex owns its retry/backoff. Do not resubmit input or fail the conversation.
                    continue;
                }
                return Err(unavailable(
                    "Codex reported a turn error. Retained output is provisional.",
                ));
            }
            _ => {}
        }
    }
}

/// Converts the provider's asynchronous message questions into durable native question metadata.
/// Its text is not the final output-schema answer and must never enter the output stream.
fn async_question_request(item: &Value) -> Result<AgentQuestionRequest, WorkbenchError> {
    let id = item["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 1024)
        .ok_or_else(|| unavailable("Async item identity is invalid."))?;
    let raw = item["questions"]
        .as_array()
        .filter(|questions| !questions.is_empty() && questions.len() <= 3)
        .ok_or_else(|| unavailable("Async messages require 1–3 questions."))?;
    let mut questions = Vec::new();
    for (index, question) in raw.iter().enumerate() {
        let title = question["title"]
            .as_str()
            .filter(|title| !title.is_empty() && title.len() <= 8192)
            .ok_or_else(|| unavailable("Async question title is invalid."))?;
        let labels: Vec<String> = if question["options"].is_null() {
            Vec::new()
        } else {
            serde_json::from_value(question["options"].clone())?
        };
        if labels.len() > 8
            || labels
                .iter()
                .any(|label| label.is_empty() || label.len() > 1024)
        {
            return Err(unavailable("Async question options exceed their bounds."));
        }
        questions.push(AgentQuestion {
            id: index.to_string(),
            header: String::new(),
            question: title.to_owned(),
            options: labels
                .into_iter()
                .map(|label| AgentQuestionOption {
                    label,
                    description: String::new(),
                })
                .collect(),
            is_other: true,
            is_secret: false,
        });
    }
    Ok(AgentQuestionRequest {
        request_id: format!("async:{id}"),
        questions,
        is_blocking: false,
        is_async_message: true,
    })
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
            .lock()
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
                    .lock()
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
            .lock()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::bind(&state.store.connection, run, &thread_id, &boundary)?;
        if let Some(name) = response["thread"]["name"].as_str() {
            crate::conversations::adopt_provider_title(
                &state.store.connection,
                &run.conversation_id,
                name,
            )?;
        }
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

#[cfg(test)]
#[path = "session_protocol_tests.rs"]
mod session_protocol_tests;

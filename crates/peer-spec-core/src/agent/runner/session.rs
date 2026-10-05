//! Live provider-turn protocol ownership and routing.
use super::{Command, check_cancelled, persist};
use crate::agent::{
    capture::Capture,
    transport::{Frame, Transport, unavailable},
    *,
};
use crate::{CoreState, WorkbenchError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Routes turn events and independent request acknowledgements on one owned transport.
pub(super) fn drive_turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    cancellation: &Cancellation,
    commands: &mpsc::Receiver<Command>,
    transport: Transport,
    thread_id: String,
    start_id: u64,
) -> Result<output::CompletedOutput, WorkbenchError> {
    run.status = AgentRunStatus::Running;
    persist(state, run)?;
    let mut session = TurnSession::new(transport, thread_id, start_id);
    loop {
        session.stop_if_cancelled(state, run, cancellation)?;
        session.flush_preview(state, run)?;
        session.deliver_queued_answers(state, run, commands)?;
        session.expire_pending_acknowledgements(state, run)?;
        session.reject_unsubmitted_steering_after_terminal(state, run)?;
        if let Some(completed) = session.finish_if_settled(state, run)? {
            return Ok(completed);
        }
        session.prepare_steering(state, run, capture)?;
        session.submit_prepared_steering(state, run)?;
        let frame = match session.receive() {
            Ok(Some(frame)) => frame,
            Ok(None) => continue,
            Err(_) if session.terminal_received && session.is_acknowledged() => {
                return session.finish_after_terminal_disconnect(state, run);
            }
            Err(error) => return Err(error),
        };
        if session.correlate_response(state, run, capture, &frame)? {
            continue;
        }
        session.handle_provider_frame(state, run, frame)?;
    }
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

/// Owns the live protocol state for one admitted provider turn.
///
/// The worker alone mutates this state. Durable questions, steering receipts and continuity
/// records remain in their owning modules; this type only retains correlations needed while the
/// transport is alive. An observed `turn/started` event may precede the `turn/start` response.
struct TurnSession {
    transport: Transport,
    thread_id: String,
    start_id: u64,
    start: StartState,
    pending_questions: HashMap<String, (Value, bool)>,
    answered_requests: HashSet<String>,
    steering: SteeringState,
    async_items: HashSet<String>,
    async_questions: HashSet<String>,
    completed_async_items: HashSet<String>,
    pending_async_answers: HashMap<u64, (String, Instant)>,
    terminal_received: bool,
    output: output::OutputStream,
    last_save: Instant,
    preview_dirty: bool,
}

/// Distinguishes a request awaiting its durable acknowledgement from an active provider turn.
enum StartState {
    Awaiting {
        deadline: Instant,
        observed_turn_id: Option<String>,
    },
    Acknowledged {
        turn_id: String,
    },
}

/// A steering request has one mutually exclusive live phase.
enum SteeringState {
    Idle,
    Preparing(skill_steering::Preparation),
    AwaitingReceipt {
        rpc: u64,
        request_id: String,
        deadline: Instant,
    },
}

impl TurnSession {
    fn new(transport: Transport, thread_id: String, start_id: u64) -> Self {
        Self {
            transport,
            thread_id,
            start_id,
            start: StartState::Awaiting {
                deadline: Instant::now() + Duration::from_secs(30),
                observed_turn_id: None,
            },
            pending_questions: HashMap::new(),
            answered_requests: HashSet::new(),
            steering: SteeringState::Idle,
            async_items: HashSet::new(),
            async_questions: HashSet::new(),
            completed_async_items: HashSet::new(),
            pending_async_answers: HashMap::new(),
            terminal_received: false,
            output: output::OutputStream::default(),
            last_save: Instant::now(),
            preview_dirty: false,
        }
    }

    /// Flushes throttled previews even when the provider pauses after its latest chunk.
    fn flush_preview(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        if self.preview_dirty && self.last_save.elapsed() >= Duration::from_millis(200) {
            persist(state, run)?;
            self.last_save = Instant::now();
            self.preview_dirty = false;
        }
        Ok(())
    }

    fn refresh_preview(&mut self, run: &mut AgentRun) {
        let preview = self.output.provisional();
        if run.provisional_text != preview {
            run.provisional_text = preview;
            self.preview_dirty = true;
        }
    }

    fn turn_id(&self) -> Option<&str> {
        match &self.start {
            StartState::Awaiting {
                observed_turn_id, ..
            } => observed_turn_id.as_deref(),
            StartState::Acknowledged { turn_id } => Some(turn_id),
        }
    }

    fn observe_started(&mut self, turn_id: Option<String>) {
        if let StartState::Awaiting {
            observed_turn_id, ..
        } = &mut self.start
            && observed_turn_id.is_none()
        {
            *observed_turn_id = turn_id;
        }
    }

    fn acknowledge(&mut self, turn_id: String) {
        self.start = StartState::Acknowledged { turn_id };
    }

    fn is_acknowledged(&self) -> bool {
        matches!(self.start, StartState::Acknowledged { .. })
    }

    fn start_timed_out(&self) -> bool {
        matches!(self.start, StartState::Awaiting { deadline, .. } if Instant::now() >= deadline)
    }

    fn steering_is_idle(&self) -> bool {
        matches!(self.steering, SteeringState::Idle)
    }

    fn steering_receipt_is_pending(&self) -> bool {
        matches!(self.steering, SteeringState::AwaitingReceipt { .. })
    }

    fn stop_if_cancelled(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let Err(error) = check_cancelled(state, run, cancellation) else {
            return Ok(());
        };
        if let Some(turn_id) = self.turn_id().map(str::to_owned) {
            let _ = self.transport.begin_request(
                "turn/interrupt",
                json!({"threadId":self.thread_id,"turnId":turn_id}),
            );
        }
        self.transport.terminate();
        Err(error)
    }

    fn deliver_queued_answers(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<(), WorkbenchError> {
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Answers {
                    request_id,
                    admission_id,
                } => {
                    let answers = {
                        let state = state
                            .writer()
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
                        .writer()
                        .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                    if self.async_questions.remove(&request_id) {
                        if self.terminal_received {
                            questions::mark_answer_delivery(
                                &state_guard.store.connection,
                                &run.run_id,
                                &request_id,
                                AgentAnswerDelivery::Posted,
                            )?;
                            persistence::publish_run(&state_guard, &run.run_id)?;
                            continue;
                        }
                        let text = questions::formatted_answers(
                            &state_guard.store.connection,
                            &run.run_id,
                            &request_id,
                        )?;
                        let target = self
                            .turn_id()
                            .ok_or_else(|| unavailable("Async answer has no active turn."))?
                            .to_owned();
                        drop(state_guard);
                        let rpc = self.transport.begin_request(
                            "turn/steer",
                            json!({"threadId":self.thread_id,"expectedTurnId":target,"input":[{"type":"text","text":text}]}),
                        )?;
                        self.pending_async_answers
                            .insert(rpc, (request_id, Instant::now() + Duration::from_secs(30)));
                        continue;
                    }
                    // A provider resolution can race a queued answer. Keep its retained draft;
                    // do not fail the whole turn or answer a different live request.
                    let Some((request, _)) = self.pending_questions.remove(&request_id) else {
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
                    self.transport
                        .send(&json!({"id":request,"result":{"answers":values}}))?;
                    if self.answered_requests.len() >= 100 {
                        return Err(unavailable("Provider exceeded 100 unacknowledged answers."));
                    }
                    self.answered_requests.insert(request_id.clone());
                    {
                        let guard = state
                            .writer()
                            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                        questions::resolve(&guard.store.connection, &run.run_id, &request_id)?;
                    }
                    run.question_request = None;
                    self.refresh_question_status(run);
                    persist(state, run)?;
                }
            }
        }
        Ok(())
    }

    fn refresh_question_status(&self, run: &mut AgentRun) {
        run.status = if self
            .pending_questions
            .values()
            .any(|(_, blocking)| *blocking)
        {
            AgentRunStatus::WaitingForAnswers
        } else {
            AgentRunStatus::Running
        };
    }

    fn expire_pending_acknowledgements(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        if self.start_timed_out() {
            return Err(unavailable(
                "Codex did not acknowledge turn/start within 30 seconds. Delivery remains uncertain; no retry was sent.",
            ));
        }
        let expired_steering = match &self.steering {
            SteeringState::AwaitingReceipt {
                request_id,
                deadline,
                ..
            } if Instant::now() >= *deadline => Some(request_id.clone()),
            _ => None,
        };
        if let Some(request_id) = expired_steering {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            steering::complete(
                &guard.store.connection,
                &request_id,
                AgentSteeringStatus::Uncertain,
                Some(
                    "Codex did not acknowledge steering within 30 seconds. This request will not be resent.",
                ),
            )?;
            persistence::publish_run(&guard, &run.run_id)?;
            self.steering = SteeringState::Idle;
        }
        let expired: Vec<u64> = self
            .pending_async_answers
            .iter()
            .filter(|(_, (_, deadline))| Instant::now() >= *deadline)
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            if let Some((request, _)) = self.pending_async_answers.remove(&id) {
                let guard = state
                    .writer()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                questions::mark_answer_delivery(
                    &guard.store.connection,
                    &run.run_id,
                    &request,
                    AgentAnswerDelivery::Uncertain,
                )?;
                persistence::publish_run(&guard, &run.run_id)?;
            }
        }
        Ok(())
    }

    fn reject_unsubmitted_steering_after_terminal(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        if !self.terminal_received || !matches!(&self.steering, SteeringState::Preparing(_)) {
            return Ok(());
        }
        let SteeringState::Preparing(preparation) =
            std::mem::replace(&mut self.steering, SteeringState::Idle)
        else {
            unreachable!("preparation state was checked before extraction");
        };
        let request_id = preparation.request_id.clone();
        drop(preparation);
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        steering::complete(
            &guard.store.connection,
            &request_id,
            AgentSteeringStatus::Rejected,
            Some("The turn ended before the selected skills were prepared. No steering was sent."),
        )?;
        persistence::publish_run(&guard, &run.run_id)
    }

    fn finish_if_settled(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<Option<output::CompletedOutput>, WorkbenchError> {
        if !self.terminal_received
            || !self.is_acknowledged()
            || self.steering_receipt_is_pending()
            || !self.pending_async_answers.is_empty()
        {
            return Ok(None);
        }
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        questions::finish(&guard.store.connection, &run.run_id)?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save_published(&guard, run)?;
        drop(guard);
        let completed = self.output.finish()?;
        self.transport.terminate();
        Ok(Some(completed))
    }

    fn prepare_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
    ) -> Result<(), WorkbenchError> {
        if !self.is_acknowledged()
            || self.terminal_received
            || run.status != AgentRunStatus::Running
            || !self.steering_is_idle()
        {
            return Ok(());
        }
        let delivery = {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let delivery = steering::claim(&guard.store.connection, &run.run_id)?;
            if delivery.is_some() {
                persistence::publish_run(&guard, &run.run_id)?;
            }
            delivery
        };
        if let Some(delivery) = delivery {
            if delivery.thread_id != self.thread_id
                || Some(delivery.turn_id.as_str()) != self.turn_id()
            {
                return Err(unavailable(
                    "Steering belongs to a different provider turn.",
                ));
            }
            self.steering =
                SteeringState::Preparing(skill_steering::Preparation::start(delivery, capture)?);
        }
        Ok(())
    }

    fn submit_prepared_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        if self.terminal_received
            || run.status != AgentRunStatus::Running
            || !matches!(&self.steering, SteeringState::Preparing(preparation) if preparation.is_finished())
        {
            return Ok(());
        }
        let SteeringState::Preparing(preparation) =
            std::mem::replace(&mut self.steering, SteeringState::Idle)
        else {
            return Err(unavailable("Skill preparation is unavailable."));
        };
        let request_id = preparation.request_id.clone();
        let target = preparation.turn_id.clone();
        match preparation.finish() {
            Ok(prepared) => {
                let mut input = vec![json!({"type":"text","text":prepared.text})];
                input.extend(prepared.inputs);
                let rpc = self.transport.begin_request(
                    "turn/steer",
                    json!({"threadId":self.thread_id,"expectedTurnId":target,"input":input}),
                )?;
                self.steering = SteeringState::AwaitingReceipt {
                    rpc,
                    request_id,
                    deadline: Instant::now() + Duration::from_secs(30),
                };
            }
            Err(error) => {
                let guard = state
                    .writer()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                steering::complete(
                    &guard.store.connection,
                    &request_id,
                    AgentSteeringStatus::Rejected,
                    Some(&error.to_string()),
                )?;
                persistence::publish_run(&guard, &run.run_id)?;
            }
        }
        Ok(())
    }

    fn receive(&mut self) -> Result<Option<Frame>, WorkbenchError> {
        self.transport.receive(Duration::from_millis(100))
    }

    fn finish_after_terminal_disconnect(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<output::CompletedOutput, WorkbenchError> {
        // A confirmed answer remains valid if only a later steering receipt was lost.
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        steering::finish(&guard.store.connection, &run.run_id)?;
        questions::finish(&guard.store.connection, &run.run_id)?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save_published(&guard, run)?;
        drop(guard);
        let completed = self.output.finish()?;
        self.transport.terminate();
        Ok(completed)
    }

    fn correlate_response(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        frame: &Frame,
    ) -> Result<bool, WorkbenchError> {
        if frame.method.is_some() {
            return Ok(false);
        }
        if let Some(rpc) = frame.id.as_ref().and_then(Value::as_u64)
            && let Some((request, _)) = self.pending_async_answers.remove(&rpc)
        {
            let delivery = if frame.error.is_some() {
                AgentAnswerDelivery::Posted
            } else if frame.result.as_ref().and_then(|v| v["turnId"].as_str()) == self.turn_id() {
                AgentAnswerDelivery::Delivered
            } else {
                AgentAnswerDelivery::Uncertain
            };
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let transaction = guard.store.connection.unchecked_transaction()?;
            if delivery == AgentAnswerDelivery::Delivered {
                continuity::acknowledge_answer(&transaction, run, &request)?;
            }
            questions::mark_answer_delivery(&transaction, &run.run_id, &request, delivery)?;
            transaction.commit()?;
            persistence::publish_run(&guard, &run.run_id)?;
            return Ok(true);
        }
        if matches!(&self.steering, SteeringState::AwaitingReceipt { rpc, .. } if frame.id == Some(json!(rpc)))
        {
            let SteeringState::AwaitingReceipt { request_id, .. } =
                std::mem::replace(&mut self.steering, SteeringState::Idle)
            else {
                return Err(unavailable("Missing steering correlation."));
            };
            let (status, detail) = if frame.error.is_some() {
                (
                    AgentSteeringStatus::Rejected,
                    Some(
                        "Codex rejected steering; the turn may have completed. The comment remains posted.",
                    ),
                )
            } else if frame.result.as_ref().and_then(|v| v["turnId"].as_str()) == self.turn_id() {
                (AgentSteeringStatus::Delivered, None)
            } else {
                (
                    AgentSteeringStatus::Uncertain,
                    Some(
                        "Codex returned an unexpected steering identity; this request will not be resent.",
                    ),
                )
            };
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            steering::complete(&guard.store.connection, &request_id, status, detail)?;
            persistence::publish_run(&guard, &run.run_id)?;
            return Ok(true);
        }
        if frame.id != Some(json!(self.start_id)) {
            return Ok(false);
        }
        if let Some(error) = &frame.error {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
            return Err(transport::rpc_rejection("turn/start", error));
        }
        let response = frame
            .result
            .as_ref()
            .ok_or_else(|| unavailable("Missing turn response."))?;
        let acknowledged_turn_id = response["turn"]["id"]
            .as_str()
            .ok_or_else(|| unavailable("Missing provider turn identity."))?
            .to_owned();
        {
            let state = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let transaction = state.store.connection.unchecked_transaction()?;
            continuity::acknowledged(&transaction, run, capture)?;
            steering::register(&transaction, run, &self.thread_id, &acknowledged_turn_id)?;
            transaction.commit()?;
        }
        self.acknowledge(acknowledged_turn_id);
        Ok(true)
    }

    fn handle_provider_frame(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        frame: Frame,
    ) -> Result<(), WorkbenchError> {
        let Some(method) = frame.method.as_deref() else {
            return Ok(());
        };
        let params = &frame.params;
        if let Some(id) = &frame.id
            && method != "item/tool/requestUserInput"
        {
            self.transport.send(&json!({"id":id,"error":{"code":-32601,"message":"Peer Spec does not implement this provider callback."}}))?;
            return Ok(());
        }
        if params["threadId"].as_str() != Some(&self.thread_id) {
            if let Some(id) = &frame.id {
                self.transport.send(&json!({"id":id,"error":{"code":-32602,"message":"This request does not belong to the active discussion."}}))?;
            }
            return Ok(());
        }
        if method == "thread/name/updated" {
            if let Some(name) = params["threadName"].as_str() {
                let guard = state
                    .writer()
                    .map_err(|_| unavailable("Workbench storage is unavailable."))?;
                if continuity::owns_discussion(&guard.store.connection, run)? {
                    crate::conversations::adopt_provider_title(
                        &guard.store.connection,
                        &run.conversation_id,
                        name,
                    )?;
                    crate::conversations::publish_changed(&guard, &run.conversation_id)?;
                }
            }
            return Ok(());
        }
        if method == "serverRequest/resolved" {
            self.resolve_question(state, run, &params["requestId"])?;
            return Ok(());
        }
        if method == "turn/started" && self.turn_id().is_none() {
            self.observe_started(params["turn"]["id"].as_str().map(str::to_owned));
        }
        let event_turn = params["turnId"]
            .as_str()
            .or_else(|| params["turn"]["id"].as_str());
        if event_turn != self.turn_id() {
            if let Some(id) = &frame.id {
                self.transport.send(&json!({"id":id,"error":{"code":-32602,"message":"This request does not belong to the active turn."}}))?;
            }
            return Ok(());
        }
        if let Some(id) = frame.id {
            self.record_question_request(state, run, id, frame.params)?;
            return Ok(());
        }
        self.handle_notification(state, run, method, params)
    }

    fn resolve_question(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        provider_request_id: &Value,
    ) -> Result<(), WorkbenchError> {
        let request_id = serde_json::to_string(provider_request_id)?;
        let awaiting_answer = self.pending_questions.remove(&request_id).is_some();
        let answered = self.answered_requests.remove(&request_id);
        if awaiting_answer || answered {
            let guard = state
                .writer()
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
            self.refresh_question_status(run);
            persistence::save_published(&guard, run)?;
        }
        Ok(())
    }

    fn record_question_request(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        id: Value,
        params: Value,
    ) -> Result<(), WorkbenchError> {
        if self.pending_questions.len() >= 100 {
            return Err(unavailable(
                "The provider exceeded 100 pending clarification requests.",
            ));
        }
        let request: QuestionRequest = serde_json::from_value(params)?;
        if request.thread_id != self.thread_id || Some(request.turn_id.as_str()) != self.turn_id() {
            return Ok(());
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
        if self
            .pending_questions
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
        self.refresh_question_status(run);
        let state = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        let transaction = state.store.connection.unchecked_transaction()?;
        questions::record(&transaction, run)?;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&state, &run.run_id)
    }

    fn handle_notification(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        method: &str,
        params: &Value,
    ) -> Result<(), WorkbenchError> {
        match method {
            "item/started" => {
                if params["item"]["type"] == "agentMessage" {
                    if params["item"]["delivery"] == "async" {
                        let id = params["item"]["id"]
                            .as_str()
                            .filter(|id| !id.is_empty() && id.len() <= 1024)
                            .ok_or_else(|| unavailable("Async item identity is invalid."))?;
                        if self.async_items.len() >= 100 {
                            return Err(unavailable("Provider exceeded 100 async messages."));
                        }
                        self.async_items.insert(id.to_owned());
                    } else {
                        self.output.started(&params["item"])?;
                        self.refresh_preview(run);
                    }
                }
            }
            "item/agentMessage/delta" => {
                let id = params["itemId"]
                    .as_str()
                    .ok_or_else(|| unavailable("Agent output item identity is unavailable."))?;
                if self.async_items.contains(id) {
                    return Ok(());
                }
                let delta = params["delta"]
                    .as_str()
                    .ok_or_else(|| unavailable("Agent output delta is invalid."))?;
                self.output.delta(id, delta)?;
                self.refresh_preview(run);
            }
            "item/completed" => self.complete_item(state, run, &params["item"])?,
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
                self.pending_questions.clear();
                self.terminal_received = true;
            }
            "error" => {
                if params["willRetry"] != true {
                    return Err(unavailable(
                        "Codex reported a turn error. Retained output is provisional.",
                    ));
                }
                // Codex owns its retry/backoff. Do not resubmit input or fail the conversation.
            }
            _ => {}
        }
        Ok(())
    }

    fn complete_item(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        item: &Value,
    ) -> Result<(), WorkbenchError> {
        if item["type"] == "contextCompaction" {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage unavailable."))?;
            if !continuity::owns_discussion(&guard.store.connection, run)? {
                guard.store.connection.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Provider compacted context')",rusqlite::params![run.specification_id,run.run_id])?;
            }
        }
        if item["type"] != "agentMessage" {
            return Ok(());
        }
        if item["delivery"] == "async"
            || item["id"]
                .as_str()
                .is_some_and(|id| self.async_items.contains(id))
        {
            if item["questions"].is_null()
                || item["questions"].as_array().is_some_and(Vec::is_empty)
            {
                if run.provisional_text.is_empty()
                    && let Some(text) = item["text"]
                        .as_str()
                        .filter(|text| text.len() <= 256 * 1024)
                {
                    run.provisional_text = text.to_owned();
                    persist(state, run)?;
                }
                return Ok(());
            }
            let request = async_question_request(item)?;
            if self.completed_async_items.contains(&request.request_id) {
                return Ok(());
            }
            if self.completed_async_items.len() >= 100 {
                return Err(unavailable("Provider exceeded 100 async messages."));
            }
            self.completed_async_items
                .insert(request.request_id.clone());
            if self.async_questions.len() >= 100
                || !self.async_questions.insert(request.request_id.clone())
            {
                return Err(unavailable(
                    "Async question identity was reused or exceeded its bound.",
                ));
            }
            run.question_request = Some(request);
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            let transaction = guard.store.connection.unchecked_transaction()?;
            questions::record(&transaction, run)?;
            persistence::save(&transaction, run)?;
            transaction.commit()?;
            return persistence::publish_run(&guard, &run.run_id);
        }
        self.output.completed(item)?;
        run.provisional_text = self.output.provisional();
        persist(state, run)?;
        self.preview_dirty = false;
        self.last_save = Instant::now();
        Ok(())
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

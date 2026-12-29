//! Live provider-turn protocol ownership and routing.
//!
//! Each loop iteration (REQ-050.6, REQ-054.3, design §5.1):
//!
//! 1. observes a stop: the in-memory token every iteration, the durable flag at most once per
//!    `stop::DURABLE_INTERVAL` (through the read pool, never the writer);
//! 2. persists the live run snapshot if it changed and at least [`SNAPSHOT_INTERVAL`] passed;
//! 3. delivers the run's commands (answers, steering wake-ups);
//! 4. processes every provider frame that has already arrived (C-07), and only then
//! 5. judges acknowledgement deadlines, settles the turn and sends prepared steering;
//! 6. waits up to 100 ms for the next frame.
//!
//! Steering is claimed when a `Command::Steering` wake-up arrives, after `turn/start` is
//! acknowledged, and at the fallback re-check of [`steering::Pull`] (a read-pool query, for
//! wake-ups lost to a full command channel); there is no database poll per iteration.
use super::approvals::{self as codex_approvals, ApprovalMethod};
use super::output_items::OutputStream;
use super::skill_steering;
use super::transport::{self, Frame, LATE_FRAME_BOUND, Transport};
use crate::agent::companion::Purpose;
use crate::agent::runner::{Command, persist};
use crate::agent::work_steps::{PositionedStep, observed_at};
use crate::agent::{capture::Capture, stop::StopCheckpoint, unavailable, *};
use crate::{CoreState, WorkbenchError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

/// Live run snapshots are persisted at most this often while only the preview changes; status
/// and question transitions are persisted at once.
const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(1);

/// Routes turn events and independent request acknowledgements on one owned transport.
///
/// A turn that Codex confirmed as failed for a passing reason (the model at capacity, a lost
/// connection, an overloaded or rate-limited service) is sent again on the same thread after a
/// countdown, until one gets through, the failure changes or the person stops it. The thread
/// holds what the failed turn did, as for the person's own Retry. A failure without that
/// confirmation is never sent again here, because the first turn may still run.
///
/// On failure the run's preview is brought up to date (not persisted), so the caller's terminal
/// snapshot retains the latest provisional text.
pub(in crate::agent) fn drive_turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
    transport: Transport,
    thread_id: String,
    start_id: u64,
    mut start_params: Value,
) -> Result<(output::FinalOutput, Transport), WorkbenchError> {
    run.status = AgentRunStatus::Running;
    let work_steps = crate::agent::work_steps::begin(state, &run.run_id)?;
    persist(state, run)?;
    let mut session = TurnSession::new(transport, thread_id, start_id, work_steps);
    let mut result = session.drive(state, run, capture, stop, commands);
    while result.is_err()
        && capture.purpose.is_ordinary()
        && session.failure_confirmed
        && let Some(message) = session.passing_failure.clone()
    {
        session.decode_preview(run);
        session.work_steps.flush(state, &run.run_id)?;
        session.context_usage.flush(state, &run.run_id);
        crate::agent::runner::wait_for_retry(state, run, stop, message.clone())?;
        persist(state, run)?;
        if !session.transport.running() {
            // Nothing was sent again, so the discussion's next retry may start a new process.
            return Err(passing(&message));
        }
        // The previous provider turn is confirmed terminal. A new session owns the new
        // turn identity; old notifications cannot become output of this attempt.
        let work_steps = crate::agent::work_steps::begin(state, &run.run_id)?;
        {
            let guard = state.writer()?;
            continuity::pending(&guard.store.connection, run)?;
        }
        start_params["clientUserMessageId"] = json!(uuid::Uuid::new_v4().to_string());
        let start_id = session
            .transport
            .begin_request("turn/start", start_params.clone())?;
        session = TurnSession::new(session.transport, session.thread_id, start_id, work_steps);
        result = session.drive(state, run, capture, stop, commands);
    }
    if result.is_err() && capture.purpose != Purpose::Reading {
        // Completed commentary is in the work steps; the partial answer is the rest (SPEC-034 D5).
        run.provisional_text = session.output.partial();
        run.provisional_step = session.provisional_step();
    }
    session.work_steps.flush(state, &run.run_id)?;
    session.context_usage.flush(state, &run.run_id);
    result.map(|answer| (answer, session.transport))
}

/// The failure of a turn whose reason may pass, with the `message` its retry countdown shows.
fn passing(message: &str) -> WorkbenchError {
    turn_failure(crate::TurnFailureKind::Transient, message)
}

/// The outcome of taking one provider frame.
enum Received {
    Frame(Frame),
    Idle,
    /// The provider disconnected after a confirmed terminal event and acknowledgement.
    Finished(output::FinalOutput),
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

/// A provider request waiting for the person's answer: a clarification question, or an approval
/// request answered in its method's response shape.
struct PendingRequest {
    /// The provider's JSON-RPC request id.
    id: Value,
    blocking: bool,
    /// Set for an approval request (`agent::approvals`).
    approval: Option<ApprovalMethod>,
}

/// Owns the live protocol state for one admitted provider turn.
///
/// The worker alone mutates this state. Durable questions, steering receipts and continuity
/// records remain in their owning modules; this type only retains correlations needed while the
/// transport is alive. An observed `turn/started` event may precede the `turn/start` response.
struct TurnSession {
    purpose: Purpose,
    transport: Transport,
    thread_id: String,
    start_id: u64,
    start: StartState,
    pending_questions: HashMap<String, PendingRequest>,
    answered_requests: HashSet<String>,
    steering: SteeringState,
    async_items: HashSet<String>,
    async_questions: HashSet<String>,
    completed_async_items: HashSet<String>,
    pending_async_answers: HashMap<u64, (String, Instant)>,
    terminal_received: bool,
    /// Why the turn failed, when the reason may pass; it ends once Codex confirms the failure.
    passing_failure: Option<String>,
    /// Codex confirmed that the turn ended, or refused it, for `passing_failure`.
    failure_confirmed: bool,
    failure_terminal_deadline: Option<Instant>,
    /// Codex reported a lost connection it was restoring, and completed no item since.
    reconnecting: bool,
    output: OutputStream,
    /// Where each message began among the work steps, and when.
    message_starts: HashMap<String, (usize, SystemTime)>,
    work_steps: crate::agent::work_steps::TurnWorkSteps,
    /// The turn's latest context usage report (SPEC-012 D5), persisted like the work steps.
    context_usage: crate::agent::usage::TurnContextUsage,
    live: LiveRun,
    /// Queued steering may exist; the next idle iteration claims it.
    steering_pull: steering::Pull,
}

/// The run worker's live-state bookkeeping (design §3.1 `LiveRun`): the worker alone owns the
/// [`AgentRun`] it mutates, decodes the streaming preview lazily and persists snapshots at
/// transitions and at most once per [`SNAPSHOT_INTERVAL`]. Readers get versioned snapshots
/// through the persisted row and its `RunChanged` notices.
struct LiveRun {
    last_persisted: Instant,
    /// Output deltas arrived since the preview was last decoded. Decoding reparses the answer
    /// prefix, so it runs once per persisted snapshot instead of once per delta.
    preview_stale: bool,
    /// The run differs from its last persisted snapshot.
    dirty: bool,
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
    fn new(
        transport: Transport,
        thread_id: String,
        start_id: u64,
        work_steps: crate::agent::work_steps::TurnWorkSteps,
    ) -> Self {
        Self {
            purpose: Purpose::Ordinary,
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
            passing_failure: None,
            failure_confirmed: false,
            failure_terminal_deadline: None,
            reconnecting: false,
            output: OutputStream::default(),
            message_starts: HashMap::new(),
            work_steps,
            context_usage: crate::agent::usage::TurnContextUsage::new(),
            live: LiveRun {
                last_persisted: Instant::now(),
                preview_stale: false,
                dirty: false,
            },
            steering_pull: steering::Pull::checked_now(),
        }
    }

    /// The loop of the module documentation.
    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<output::FinalOutput, WorkbenchError> {
        self.purpose = capture.purpose;
        loop {
            self.stop_if_cancelled(stop)?;
            self.work_steps.flush_due(state, &run.run_id)?;
            self.context_usage.flush_due(state, &run.run_id);
            self.flush_preview(state, run)?;
            self.deliver_commands(state, run, commands)?;
            self.recheck_steering(state, run)?;
            // C-07: frames already received are processed before any deadline is judged. A drain
            // that reaches its bound skips the deadlines this iteration rather than judge them
            // with frames still waiting.
            let mut drained = true;
            for taken in 0.. {
                if taken == LATE_FRAME_BOUND {
                    drained = false;
                    break;
                }
                match self.take_frame(state, run, Duration::ZERO)? {
                    Received::Frame(frame) => self.route(state, run, capture, frame)?,
                    Received::Idle => break,
                    Received::Finished(completed) => return Ok(completed),
                }
            }
            if drained {
                self.expire_pending_acknowledgements(state, run)?;
            }
            self.reject_unsubmitted_steering_after_terminal(state, run)?;
            if let Some(completed) = self.finish_if_settled(state, run)? {
                return Ok(completed);
            }
            self.prepare_steering(state, run, capture)?;
            self.submit_prepared_steering(state, run)?;
            match self.take_frame(state, run, Duration::from_millis(100))? {
                Received::Frame(frame) => self.route(state, run, capture, frame)?,
                Received::Idle => {}
                Received::Finished(completed) => return Ok(completed),
            }
        }
    }

    fn take_frame(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        wait: Duration,
    ) -> Result<Received, WorkbenchError> {
        match self.transport.receive(wait) {
            Ok(Some(frame)) => Ok(Received::Frame(frame)),
            Ok(None) => Ok(Received::Idle),
            Err(_) if self.terminal_received && self.is_acknowledged() => self
                .finish_after_terminal_disconnect(state, run)
                .map(Received::Finished),
            Err(error) => Err(error),
        }
    }

    fn route(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        frame: Frame,
    ) -> Result<(), WorkbenchError> {
        if self.correlate_response(state, run, capture, &frame)? {
            return Ok(());
        }
        self.handle_provider_frame(state, run, frame)
    }

    /// Persists the live snapshot when it changed and the interval passed, also when the provider
    /// pauses after its latest chunk.
    fn flush_preview(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<(), WorkbenchError> {
        if !(self.live.dirty || self.live.preview_stale)
            || self.live.last_persisted.elapsed() < SNAPSHOT_INTERVAL
        {
            return Ok(());
        }
        self.decode_preview(run);
        if self.live.dirty {
            persist(state, run)?;
        }
        self.live.dirty = false;
        self.live.last_persisted = Instant::now();
        Ok(())
    }

    /// Marks the preview stale; it is decoded at the next snapshot.
    fn refresh_preview(&mut self, _run: &mut AgentRun) {
        self.live.preview_stale = true;
    }

    /// Decodes the preview now, marking the run dirty when the visible text changed.
    fn decode_preview(&mut self, run: &mut AgentRun) {
        if !self.live.preview_stale {
            return;
        }
        self.live.preview_stale = false;
        if self.purpose == Purpose::Reading {
            return;
        }
        let preview = self.output.provisional();
        let step = self.provisional_step();
        if run.provisional_text != preview || run.provisional_step != step {
            run.provisional_text = preview;
            run.provisional_step = step;
            self.live.dirty = true;
        }
    }

    fn provisional_step(&self) -> Option<ProvisionalStep> {
        let id = self.output.provisional_id()?;
        let (position, started_at) = self.message_starts.get(id)?;
        Some(ProvisionalStep {
            id: id.to_owned(),
            position: *position,
            started_at: observed_at(*started_at).ok(),
            html: None,
        })
    }

    /// Records that a transition persisted the current snapshot.
    fn persisted(&mut self) {
        self.live.dirty = false;
        self.live.last_persisted = Instant::now();
    }

    /// The fallback for lost steering wake-ups once the turn is acknowledged.
    fn recheck_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        if !self.is_acknowledged() {
            return Ok(());
        }
        self.steering_pull.recheck(state, &run.run_id)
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

    fn stop_if_cancelled(&mut self, stop: &StopCheckpoint) -> Result<(), WorkbenchError> {
        let Err(error) = stop.check() else {
            return Ok(());
        };
        // Open approvals are answered as denied before the interrupt; the process ends either way,
        // so a failed send changes nothing.
        for pending in self.pending_questions.values() {
            if let Some(method) = &pending.approval {
                let _ = self.transport.send(&json!({"id":pending.id,
                    "result":method.response(approvals::ApprovalDecision::Deny)}));
            }
        }
        if let Some(turn_id) = self.turn_id().map(str::to_owned) {
            let _ = self.transport.begin_request(
                "turn/interrupt",
                json!({"threadId":self.thread_id,"turnId":turn_id}),
            );
        }
        self.transport.terminate();
        Err(error)
    }

    fn deliver_commands(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<(), WorkbenchError> {
        while let Ok(command) = commands.try_recv() {
            match command {
                Command::Steering => self.steering_pull.wake(),
                Command::Answers {
                    request_id,
                    admission_id,
                } => {
                    let answers = {
                        let state = state.writer()?;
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
                    let state_guard = state.writer()?;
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
                    let Some(pending) = self.pending_questions.remove(&request_id) else {
                        // A capacity retry replaces this session's question identities. An
                        // async answer queued for the previous attempt was never sent here;
                        // retain it for continuation after the retried run settles.
                        questions::retain_unsent_answer(
                            &state_guard.store.connection,
                            &run.run_id,
                            &request_id,
                            &admission_id,
                        )?;
                        persistence::publish_run(&state_guard, &run.run_id)?;
                        continue;
                    };
                    questions::validate_answers(
                        &state_guard.store.connection,
                        run,
                        &request_id,
                        &answers,
                    )?;
                    let result = match &pending.approval {
                        Some(method) => method.response(approvals::decision(&answers)?),
                        None => {
                            let mut values = serde_json::Map::new();
                            for answer in &answers {
                                values.insert(
                                    answer.question_id.clone(),
                                    json!({"answers":answer.answers}),
                                );
                            }
                            json!({"answers":values})
                        }
                    };
                    drop(state_guard);
                    // Judged before sending, so an answer past the bound never reaches Codex.
                    if self.answered_requests.len() >= 100 {
                        return Err(unavailable("Provider exceeded 100 unacknowledged answers."));
                    }
                    self.transport
                        .send(&json!({"id":pending.id,"result":result}))?;
                    self.answered_requests.insert(request_id.clone());
                    {
                        let guard = state.writer()?;
                        questions::resolve(&guard.store.connection, &run.run_id, &request_id)?;
                    }
                    run.question_request = None;
                    self.refresh_question_status(run);
                    self.decode_preview(run);
                    persist(state, run)?;
                    self.persisted();
                }
            }
        }
        Ok(())
    }

    fn refresh_question_status(&self, run: &mut AgentRun) {
        run.status = if self
            .pending_questions
            .values()
            .any(|pending| pending.blocking)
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
        if self
            .failure_terminal_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(unavailable(
                self.passing_failure
                    .as_deref()
                    .unwrap_or("ChatGPT did not confirm that the failed turn ended."),
            ));
        }
        if self.start_timed_out() {
            return Err(unavailable(
                "ChatGPT did not acknowledge turn/start within 30 seconds. Delivery remains uncertain; no retry was sent.",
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
            steering::settle(
                state,
                &run.run_id,
                &request_id,
                AgentSteeringStatus::Uncertain,
                Some(
                    "ChatGPT did not acknowledge this message within 30 seconds. It will not be resent.",
                ),
            )?;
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
                let guard = state.writer()?;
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
        steering::settle(
            state,
            &run.run_id,
            &request_id,
            AgentSteeringStatus::Rejected,
            Some("The turn ended before the selected skills were prepared. Nothing was sent."),
        )
    }

    fn finish_if_settled(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<Option<output::FinalOutput>, WorkbenchError> {
        if !self.terminal_received
            || !self.is_acknowledged()
            || self.steering_receipt_is_pending()
            || !self.pending_async_answers.is_empty()
        {
            return Ok(None);
        }
        if let Some(message) = &self.passing_failure {
            self.failure_confirmed = true;
            return Err(passing(message));
        }
        self.decode_preview(run);
        self.work_steps.flush(state, &run.run_id)?;
        self.context_usage.flush(state, &run.run_id);
        let guard = state.writer()?;
        questions::finish(&guard.store.connection, &run.run_id)?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save_published(&guard, run)?;
        drop(guard);
        self.persisted();
        let completed = self.final_output()?;
        Ok(Some(completed))
    }

    fn prepare_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
    ) -> Result<(), WorkbenchError> {
        let StartState::Acknowledged { turn_id } = &self.start else {
            return Ok(());
        };
        if !self.steering_pull.is_wanted()
            || self.terminal_received
            || run.status != AgentRunStatus::Running
            || !self.steering_is_idle()
        {
            return Ok(());
        }
        // Further queued requests are claimed one at a time while this one is prepared and sent.
        if let Some(delivery) =
            self.steering_pull
                .claim(state, &run.run_id, &self.thread_id, turn_id)?
        {
            self.steering = SteeringState::Preparing(skill_steering::Preparation::start(
                state, delivery, capture,
            )?);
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
                steering::settle(
                    state,
                    &run.run_id,
                    &request_id,
                    AgentSteeringStatus::Rejected,
                    Some(&error.to_string()),
                )?;
            }
        }
        Ok(())
    }

    /// A reading may end without a final answer; any other turn needs one.
    fn final_output(&self) -> Result<output::FinalOutput, WorkbenchError> {
        match self.purpose {
            Purpose::Reading => Ok(output::FinalOutput::EmptyReply),
            _ => self.output.finish(),
        }
    }

    fn finish_after_terminal_disconnect(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<output::FinalOutput, WorkbenchError> {
        if let Some(message) = &self.passing_failure {
            return Err(passing(message));
        }
        // A confirmed answer remains valid if only a later steering receipt was lost.
        self.decode_preview(run);
        self.work_steps.flush(state, &run.run_id)?;
        self.context_usage.flush(state, &run.run_id);
        let guard = state.writer()?;
        steering::finish(&guard.store.connection, &run.run_id)?;
        questions::finish(&guard.store.connection, &run.run_id)?;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        persistence::save_published(&guard, run)?;
        drop(guard);
        let completed = self.final_output()?;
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
            let guard = state.writer()?;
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
                    Some("ChatGPT did not take this message; its turn may have ended."),
                )
            } else if frame.result.as_ref().and_then(|v| v["turnId"].as_str()) == self.turn_id() {
                (AgentSteeringStatus::Delivered, None)
            } else {
                (
                    AgentSteeringStatus::Uncertain,
                    Some(
                        "ChatGPT returned an unexpected turn for this message. It will not be resent.",
                    ),
                )
            };
            steering::settle(state, &run.run_id, &request_id, status, detail)?;
            return Ok(true);
        }
        if frame.id != Some(json!(self.start_id)) {
            return Ok(false);
        }
        if let Some(error) = &frame.error {
            let guard = state.writer()?;
            continuity::clear_pending(&guard.store.connection, run)?;
            if let Some(message) = self
                .passing_message(error)
                .or_else(|| self.passing_message(&error["data"]))
            {
                self.passing_failure = Some(message.clone());
                self.failure_confirmed = true;
                return Err(passing(&message));
            }
            return Err(transport::classified(
                run,
                transport::rpc_rejection("turn/start", error),
                error,
            ));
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
            let state = state.writer()?;
            let transaction = state.store.connection.unchecked_transaction()?;
            continuity::acknowledged(&transaction, run, capture)?;
            let listed = steering::record_session(
                &transaction,
                run,
                &[],
                &self.thread_id,
                &acknowledged_turn_id,
            )?;
            transaction.commit()?;
            if listed {
                crate::agent::publish_follow_ups(&state, &run.conversation_id)?;
            }
        }
        self.acknowledge(acknowledged_turn_id);
        // Steering can be admitted from now on; look once instead of waiting for the fallback.
        self.steering_pull.wake();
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
        let approves = codex_approvals::is_approval_method(method);
        if let Some(id) = &frame.id {
            // PeerSpec shows no MCP form; declining lets the turn continue without it.
            if method == codex_approvals::ELICITATION
                || (method != "item/tool/requestUserInput" && !approves)
                || !self.purpose.is_ordinary()
            {
                let refusal = match codex_approvals::parse(method, params) {
                    Some((method, _)) => {
                        json!({"id":id,"result":method.response(approvals::ApprovalDecision::Deny)})
                    }
                    None => codex_approvals::refusal(id, method),
                };
                self.transport.send(&refusal)?;
                return Ok(());
            }
        }
        // Account-wide and thread-less (SPEC-012 U3): a sparse update merges into the held account
        // limits. It never starts a read and never fails the turn.
        if method == "account/rateLimits/updated" {
            if let Some(update) = super::limits::update(params)
                && state
                    .provider_limits()
                    .merge_account_update(ProviderKind::Codex, update)
            {
                crate::agent::limits::publish(state, ProviderKind::Codex);
            }
            return Ok(());
        }
        if params["threadId"].as_str() != Some(&self.thread_id) {
            if let Some(id) = &frame.id {
                self.transport.send(&json!({"id":id,"error":{"code":-32602,"message":"This request does not belong to the active discussion."}}))?;
            } else if let Some(thread) = params["threadId"].as_str() {
                // Only the work of a subagent this turn announced is kept, and only as its work:
                // nothing a child thread reports is this turn's answer, usage or end.
                self.work_steps.record(
                    state,
                    &run.run_id,
                    super::work_steps::subagent_notification(thread, method, params),
                )?;
            }
            return Ok(());
        }
        if method == "thread/name/updated" {
            if let Some(name) = params["threadName"].as_str() {
                let guard = state.writer()?;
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
            match codex_approvals::parse(method, params) {
                Some((method, request)) => {
                    self.record_approval_request(state, run, id, method, request)?
                }
                None => self.record_question_request(state, run, id, frame.params)?,
            }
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
            let guard = state.writer()?;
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
                    "Secret credential questions are not supported in discussions. Complete authentication through ChatGPT's account flow.",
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
        self.hold_request(
            state,
            run,
            PendingRequest {
                id,
                blocking: request.is_blocking,
                approval: None,
            },
            AgentQuestionRequest {
                request_id,
                questions,
                is_blocking: request.is_blocking,
                is_async_message: false,
                approval: None,
            },
        )
    }

    /// Holds an approval request of the active turn for the person's answer
    /// (`agent::approvals`): the run waits for it like for a blocking question. A turn with full
    /// access asks no one (`policy::Approvals::for_turn`). Codex applies an accepted command
    /// exception itself; PeerSpec grants it only for that request.
    fn record_approval_request(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        id: Value,
        method: ApprovalMethod,
        request: AgentApprovalRequest,
    ) -> Result<(), WorkbenchError> {
        let request_id = serde_json::to_string(&id)?;
        self.hold_request(
            state,
            run,
            PendingRequest {
                id,
                blocking: true,
                approval: Some(method),
            },
            approvals::question_request(request_id, request, false, false, false),
        )
    }

    /// Keeps `pending` until its answer arrives and publishes `request` as the run's open question
    /// request. At most 100 questions and approvals wait at once.
    fn hold_request(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        pending: PendingRequest,
        request: AgentQuestionRequest,
    ) -> Result<(), WorkbenchError> {
        if self.pending_questions.len() >= 100 {
            return Err(unavailable(
                "The provider exceeded 100 pending questions and approvals.",
            ));
        }
        if self
            .pending_questions
            .insert(request.request_id.clone(), pending)
            .is_some()
        {
            return Err(unavailable(
                "Provider reused a live question request identity.",
            ));
        }
        run.question_request = Some(request);
        self.refresh_question_status(run);
        self.decode_preview(run);
        let state = state.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        questions::record(&transaction, run)?;
        persistence::save(&transaction, run)?;
        transaction.commit()?;
        persistence::publish_run(&state, &run.run_id)?;
        drop(state);
        self.persisted();
        Ok(())
    }

    fn handle_notification(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        method: &str,
        params: &Value,
    ) -> Result<(), WorkbenchError> {
        let steps = super::work_steps::notification(method, params);
        let began = (method == "item/completed")
            .then(|| self.message_starts.get(params["item"]["id"].as_str()?))
            .flatten();
        match began {
            Some(&(position, started_at)) => {
                let message = steps.into_iter().map(|update| PositionedStep {
                    position,
                    started_at,
                    update,
                });
                self.work_steps
                    .insert(state, &run.run_id, message.collect())?;
            }
            None => self.work_steps.record(state, &run.run_id, steps)?,
        }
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
                        if let Some(id) = params["item"]["id"].as_str() {
                            self.message_starts
                                .entry(id.to_owned())
                                .or_insert_with(|| (self.work_steps.len(), SystemTime::now()));
                        }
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
            "item/completed" => {
                self.reconnecting = false;
                self.complete_item(state, run, &params["item"])?;
            }
            // An invalid report is dropped; the previous observation stays (SPEC-012 D5).
            "thread/tokenUsage/updated" => {
                if let Some(report) = super::usage::report(params) {
                    self.context_usage.record(run, report);
                }
            }
            "turn/completed" => {
                let status = params["turn"]["status"]
                    .as_str()
                    .ok_or_else(|| unavailable("Provider terminal status is missing."))?;
                if status == "failed" {
                    self.passing_failure = self
                        .passing_message(&params["turn"]["error"])
                        .or_else(|| self.passing_failure.take());
                    if self.passing_failure.is_some() {
                        self.terminal_received = true;
                        self.failure_terminal_deadline = None;
                        return Ok(());
                    }
                }
                if status != "completed" {
                    let error = &params["turn"]["error"];
                    return Err(transport::classified(
                        run,
                        unavailable(&format!(
                            "ChatGPT turn ended with status {status}. {} Retained output is provisional.",
                            transport::turn_failure_guidance(error)
                        )),
                        error,
                    ));
                }
                // Outstanding answer receipts can arrive after the terminal event.
                self.pending_questions.clear();
                self.terminal_received = true;
            }
            "error" if params["willRetry"] != true => {
                if let Some(message) = self.passing_message(&params["error"]) {
                    self.passing_failure = Some(message);
                    self.failure_terminal_deadline = Some(Instant::now() + Duration::from_secs(30));
                    return Ok(());
                }
                return Err(transport::classified(
                    run,
                    unavailable(&format!(
                        "ChatGPT reported a turn error. {} Retained output is provisional.",
                        transport::turn_failure_guidance(&params["error"])
                    )),
                    &params["error"],
                ));
            }
            // Codex owns this retry and its backoff. Do not resubmit input or fail the conversation.
            "error" => self.reconnecting |= transport::may_pass(&params["error"]),
            _ => {}
        }
        Ok(())
    }

    /// What to tell the person about the failure `error` when its reason may pass: Codex's own
    /// words for a model at capacity, else the guidance for its category. Codex names no category
    /// when it gives up on a stream it was reconnecting, so its earlier report of that decides.
    fn passing_message(&self, error: &Value) -> Option<String> {
        if let Some(message) = transport::capacity_message(error) {
            return Some(message);
        }
        let reconnection_failed =
            self.reconnecting && !error.is_null() && transport::uncategorized(error);
        (reconnection_failed || transport::may_pass(error)).then(|| {
            transport::error_guidance(error)
                .unwrap_or(transport::CONNECTION_LOST)
                .to_owned()
        })
    }

    fn complete_item(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        item: &Value,
    ) -> Result<(), WorkbenchError> {
        if item["type"] == "contextCompaction" {
            let guard = state.writer()?;
            continuity::compacted(&guard.store.connection, &run.context_id)?;
            scheduling::worker_context_compacted(&guard.store.connection, run)?;
        }
        if item["type"] != "agentMessage" {
            return Ok(());
        }
        if item["delivery"] == "async"
            || item["id"]
                .as_str()
                .is_some_and(|id| self.async_items.contains(id))
        {
            if !self.purpose.is_ordinary()
                || item["questions"].is_null()
                || item["questions"].as_array().is_some_and(Vec::is_empty)
            {
                self.decode_preview(run);
                if run.provisional_text.is_empty()
                    && let Some(text) = item["text"]
                        .as_str()
                        .filter(|text| text.len() <= 256 * 1024)
                {
                    run.provisional_text = text.to_owned();
                    self.live.dirty = true;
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
            self.decode_preview(run);
            let guard = state.writer()?;
            let transaction = guard.store.connection.unchecked_transaction()?;
            questions::record(&transaction, run)?;
            persistence::save(&transaction, run)?;
            transaction.commit()?;
            persistence::publish_run(&guard, &run.run_id)?;
            drop(guard);
            self.persisted();
            return Ok(());
        }
        // A completed message updates only the preview; it is persisted with the next snapshot.
        self.output.completed(item)?;
        self.refresh_preview(run);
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
        approval: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::test_support::ProposalFixture;

    #[test]
    fn subagent_evidence_only_accepts_the_owned_thread_and_turn() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "subagent-provider",
            &json!({"rules":[{"method":"initialize","steps":[{"respond":{}}]}],"default":[]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        let event = |thread: &str, turn: &str| {
            serde_json::from_value(json!({
            "method":"item/completed", "params":{
                "threadId":thread, "turnId":turn,
                "item":{"id":"collab", "type":"collabAgentToolCall", "tool":"spawnAgent",
                    "receiverThreadIds":["child"], "agentsStates":{"child":{"status":"running"}}}
            }
        })).unwrap()
        };
        session
            .handle_provider_frame(&app.core, &mut run, event("foreign", "turn"))
            .unwrap();
        session
            .handle_provider_frame(&app.core, &mut run, event("thread", "foreign"))
            .unwrap();
        assert!(
            app.run_work_steps(&fixture.run_id)
                .unwrap()
                .unwrap()
                .is_empty()
        );
        session
            .handle_provider_frame(&app.core, &mut run, event("thread", "turn"))
            .unwrap();
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), 2, "the tool call and the subagent it names");
        assert_eq!(steps[1].kind, RunWorkStepKind::Subagent);
        assert_eq!(steps[0].subagents.as_ref().unwrap()[0].thread_id, "child");
        assert_eq!(
            steps[0].subagents.as_ref().unwrap()[0].status,
            Some(RunSubagentStatus::Running)
        );
    }

    /// Work reported while a message is written follows it, then and once the message is a step.
    #[test]
    fn a_message_keeps_its_place_before_work_that_starts_while_it_is_written() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "message-provider",
            &json!({"rules":[{"method":"initialize","steps":[{"respond":{}}]}],"default":[]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        let mut item = |method: &str, item: Value| {
            let frame =
                json!({"method":method,"params":{"threadId":"thread","turnId":"turn","item":item}});
            session
                .handle_provider_frame(&app.core, &mut run, serde_json::from_value(frame).unwrap())
                .unwrap();
            session.decode_preview(&mut run);
            session.work_steps.flush(&app.core, &run.run_id).unwrap();
            run.provisional_step.clone()
        };
        let command = |id: &str| json!({"id":id,"type":"commandExecution","command":id,"status":"completed","exitCode":0});
        let message =
            |text: &str| json!({"id":"m","type":"agentMessage","phase":"commentary","text":text});
        item("item/completed", command("before"));
        item("item/started", message("Reading"));
        let place = item("item/completed", command("after")).unwrap();
        assert_eq!((place.id.as_str(), place.position), ("m", 1));
        assert_eq!(item("item/completed", message("Reading it.")), None);
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        let ids: Vec<_> = steps
            .iter()
            .map(|step| step.id.as_deref().unwrap())
            .collect();
        assert_eq!(ids, ["before", "m", "after"]);
        assert_eq!(steps[1].started_at, place.started_at);
    }

    /// Nobody answers during a turn that has to do with the second agent: its requests are refused
    /// and none waits. A reading may end without a final answer.
    #[test]
    fn a_reading_asks_nobody_and_needs_no_answer() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "reading-provider",
            &json!({"rules":[{"method":"initialize","steps":[{"respond":{}}]}],"default":[]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        assert!(session.final_output().is_err(), "an ordinary turn answers");
        session.purpose = Purpose::Reading;
        for (id, method) in [
            (5, "item/tool/requestUserInput"),
            (6, "item/commandExecution/requestApproval"),
            (7, "item/fileChange/requestApproval"),
        ] {
            let frame = json!({"id":id,"method":method,"params":{"threadId":"thread",
                "turnId":"turn","itemId":"i","command":"touch x","cwd":"/repo",
                "questions":[{"id":"q","header":"H","question":"Q?"}]}});
            session
                .handle_provider_frame(&app.core, &mut run, serde_json::from_value(frame).unwrap())
                .unwrap();
        }
        assert!(session.pending_questions.is_empty());
        assert!(run.question_request.is_none());
        assert!(matches!(
            session.final_output().unwrap(),
            output::FinalOutput::EmptyReply
        ));
    }

    /// The order Codex 0.180 reports a subagent in, on the parent's connection.
    #[test]
    fn a_subagents_thread_is_its_own_work_and_never_the_turns_answer_or_end() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "subagent-provider",
            &json!({"rules":[{"method":"initialize","steps":[{"respond":{}}]}],"default":[]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        let activity = |kind: &str| {
            json!({"id":format!("activity-{kind}"),"type":"subAgentActivity","kind":kind,
                "agentThreadId":"child","agentPath":"/root/word_listing"})
        };
        let message = |phase: &str, text: &str| json!({"id":phase,"type":"agentMessage","phase":phase,"text":text});
        let command = json!({"id":"ls","type":"commandExecution","command":"ls","status":"completed",
            "aggregatedOutput":"PRIVATE OUTPUT","exitCode":0});
        for (method, thread, params) in [
            (
                "item/completed",
                "foreign",
                json!({"item":message("commentary", "PRIVATE")}),
            ),
            (
                "item/started",
                "thread",
                json!({"item":activity("started")}),
            ),
            (
                "item/completed",
                "thread",
                json!({"item":activity("started")}),
            ),
            (
                "turn/started",
                "child",
                json!({"turn":{"id":"child-turn","status":"inProgress"}}),
            ),
            ("item/started", "child", json!({"item":command.clone()})),
            ("item/completed", "child", json!({"item":command})),
            (
                "item/completed",
                "child",
                json!({"item":message("commentary", "One word.")}),
            ),
            (
                "item/completed",
                "child",
                json!({"item":message("final_answer", "banana")}),
            ),
            (
                "turn/completed",
                "child",
                json!({"turn":{"id":"child-turn","status":"completed"}}),
            ),
            (
                "item/completed",
                "thread",
                json!({"item":activity("completed")}),
            ),
        ] {
            let mut params = params;
            params["threadId"] = json!(thread);
            params["turnId"] = json!(if thread == "thread" {
                "turn"
            } else {
                "child-turn"
            });
            let frame = serde_json::from_value(json!({"method":method,"params":params})).unwrap();
            session
                .handle_provider_frame(&app.core, &mut run, frame)
                .unwrap();
        }
        assert!(
            !session.terminal_received,
            "a subagent's end is not the turn's"
        );
        let steps = app.run_work_steps(&fixture.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(
            (steps[0].kind, steps[0].label.as_str()),
            (RunWorkStepKind::Subagent, "word listing")
        );
        assert!(steps[0].ended_at.is_some());
        let child = &steps[0].subagents.as_ref().unwrap()[0];
        assert_eq!(child.status, Some(RunSubagentStatus::Completed));
        assert_eq!(
            child.steps.iter().map(|step| step.kind).collect::<Vec<_>>(),
            [
                RunWorkStepKind::Command,
                RunWorkStepKind::Commentary,
                RunWorkStepKind::Commentary
            ]
        );
        assert_eq!(child.steps[2].detail.as_deref(), Some("banana"));
        assert!(!serde_json::to_string(&steps).unwrap().contains("PRIVATE"));
    }

    #[test]
    fn codex_error_guidance_is_safe_and_only_terminal_events_fail_the_owned_turn() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "error-provider",
            &json!({"rules":[{"method":"initialize","steps":[{"respond":{}}]}],"default":[]}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        let notification = |method: &str, params: Value| {
            serde_json::from_value(json!({"method":method,"params":params})).unwrap()
        };
        let mut params = json!({"threadId":"thread","turnId":"turn","willRetry":true,
            "error":{"codexErrorInfo":"unauthorized","message":"SECRET","additionalDetails":"SECRET"}});
        session
            .handle_provider_frame(&app.core, &mut run, notification("error", params.clone()))
            .unwrap();
        params["willRetry"] = json!(false);
        params["turnId"] = json!("foreign-turn");
        session
            .handle_provider_frame(&app.core, &mut run, notification("error", params.clone()))
            .unwrap();
        params["turnId"] = json!("turn");
        let error = session
            .handle_provider_frame(&app.core, &mut run, notification("error", params))
            .unwrap_err()
            .to_string();
        assert!(error.contains("Sign in to ChatGPT again"));
        assert!(error.contains("Retained output is provisional"));
        assert!(!error.contains("SECRET"));
        let error = session
            .handle_provider_frame(
                &app.core,
                &mut run,
                notification(
                    "turn/completed",
                    json!({
                        "threadId":"thread","turn":{"id":"turn","status":"failed","error":{
                            "codexErrorInfo":"usageLimitExceeded","message":"SECRET"}}
                    }),
                ),
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("usage limit was reached"));
        assert!(!error.contains("SECRET"));
        assert!(!run.context_refused);

        let mut overflow = json!({"threadId":"thread","turnId":"turn","willRetry":true,
            "error":{"codexErrorInfo":"contextWindowExceeded"}});
        session
            .handle_provider_frame(&app.core, &mut run, notification("error", overflow.clone()))
            .unwrap();
        assert!(!run.context_refused);
        overflow["willRetry"] = json!(false);
        overflow["turnId"] = json!("foreign-turn");
        session
            .handle_provider_frame(&app.core, &mut run, notification("error", overflow.clone()))
            .unwrap();
        assert!(!run.context_refused);
        overflow["turnId"] = json!("turn");
        let error = session
            .handle_provider_frame(&app.core, &mut run, notification("error", overflow))
            .unwrap_err();
        assert!(run.context_refused);
        assert!(!crate::agent::RunFailureKind::of(&error).retries_automatically());
    }

    /// An approval request of the active turn waits for the person as the run's question request
    /// with its approval; the admitted Allow answers in the method's response shape. Stop answers
    /// a still open approval as declined; an MCP elicitation is declined at once.
    #[test]
    fn approvals_wait_for_the_person_and_stop_declines_them() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let requests = fixture.root.join("approval-requests");
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "approval-provider",
            &json!({"requests": requests, "rules": [
                {"method": "initialize", "steps": [{"respond": {}}]}], "default": []}),
        );
        let cancellation = Cancellation::new();
        let stop = StopCheckpoint::from(&cancellation);
        let transport =
            Transport::spawn(&executable, &fixture.root, &fixture.root, &[], &stop, false).unwrap();
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session = TurnSession::new(transport, "thread".into(), 1, work_steps);
        session.acknowledge("turn".into());
        let request = |id: u64, method: &str, params: Value| -> Frame {
            serde_json::from_value(json!({"id": id, "method": method, "params": params})).unwrap()
        };
        let command = json!({"threadId": "thread", "turnId": "turn", "itemId": "i",
            "startedAtMs": 1, "command": "glab mr view 7", "cwd": "/w",
            "networkApprovalContext": {"host": "gitlab.com", "protocol": "https"}});
        session
            .handle_provider_frame(
                &app.core,
                &mut run,
                request(5, "item/commandExecution/requestApproval", command.clone()),
            )
            .unwrap();
        assert_eq!(run.status, AgentRunStatus::WaitingForAnswers);
        let asked = run.question_request.clone().unwrap();
        let approval = asked.approval.clone().unwrap();
        assert_eq!(approval.kind, AgentApprovalKind::NetworkAccess);
        assert_eq!(approval.network_host.as_deref(), Some("gitlab.com"));
        let draft = app
            .read_agent_question_draft(&run.run_id, &asked.request_id)
            .unwrap();
        assert!(draft.is_live && draft.request.approval.is_some());

        app.writer()
            .unwrap()
            .store
            .connection
            .execute(
                "INSERT INTO agent_answers(run_id,request_id,answers,admission_id,delivery) VALUES(?1,?2,?3,'admission','queued')",
                rusqlite::params![
                    run.run_id,
                    asked.request_id,
                    serde_json::to_string(&[AgentAnswer {
                        question_id: approvals::QUESTION_ID.into(),
                        answers: vec![approvals::ALLOW.into()],
                    }])
                    .unwrap()
                ],
            )
            .unwrap();
        let (commands, receiver) = mpsc::sync_channel(1);
        commands
            .send(Command::Answers {
                request_id: asked.request_id.clone(),
                admission_id: "admission".into(),
            })
            .unwrap();
        session
            .deliver_commands(&app.core, &mut run, &receiver)
            .unwrap();
        assert_eq!(run.status, AgentRunStatus::Running);

        session
            .handle_provider_frame(
                &app.core,
                &mut run,
                request(6, "item/fileChange/requestApproval", command.clone()),
            )
            .unwrap();
        session
            .handle_provider_frame(
                &app.core,
                &mut run,
                request(7, "mcpServer/elicitation/request", command),
            )
            .unwrap();
        cancellation.cancel();
        assert!(session.stop_if_cancelled(&stop).is_err());
        let sent: Vec<Value> = std::fs::read_to_string(&requests)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let answer = |id: u64| {
            sent.iter()
                .find(|frame| frame["id"] == id && frame.get("method").is_none())
        };
        assert_eq!(answer(5).unwrap()["result"], json!({"decision": "accept"}));
        assert_eq!(answer(6).unwrap()["result"], json!({"decision": "decline"}));
        assert_eq!(answer(7).unwrap()["result"], json!({"action": "decline"}));
    }

    /// C-07: an acknowledgement that arrived while the worker was busy past the 30 s deadline is
    /// processed before the deadline is judged, so the turn completes instead of failing.
    #[test]
    fn a_buffered_turn_start_acknowledgement_is_not_a_missed_deadline() {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        let configuration = AgentConfiguration {
            executable_path: "/fixture".into(),
            model: crate::agent::ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        };
        let capture = {
            let guard = app.writer().unwrap();
            capture::prepare(
                &guard,
                &run.conversation_id,
                run.captured_message_version,
                &run.run_id,
                &configuration,
            )
            .unwrap()
        };
        run.capture = AgentCaptureState::Ready {
            digest: capture.digest.clone(),
        };
        // As a turn does before `turn/start`; the acknowledgement records what it delivered.
        capture
            .write_turn_context(
                &crate::agent::continuity::Continuation::new_context(),
                false,
                true,
                &[],
            )
            .unwrap();
        run.status = AgentRunStatus::Running;
        let item = json!({"id": "final", "type": "agentMessage", "phase": "final_answer",
            "text": "Acknowledged late"});
        let executable = crate::test_support::fake_provider::install(
            &fixture.root,
            "late-ack-provider",
            &json!({"rules": [
                {"method": "initialize", "steps": [{"respond": {}}]},
                {"method": "turn/start", "steps": [
                    {"respond": {"turn": {"id": "fixture-turn"}}},
                    {"emit": {"method": "item/completed", "params": {
                        "threadId": "other-thread", "turnId": "fixture-turn", "item": {
                            "id": "foreign", "type": "commandExecution", "command": "foreign command", "exitCode": 0}}}},
                    {"emit": {"method": "item/completed", "params": {
                        "threadId": "fixture-thread", "turnId": "fixture-turn", "item": {
                            "id": "command", "type": "commandExecution", "command": "cargo test", "exitCode": 0}}}},
                    {"emit": {"method": "item/completed", "params": {
                        "threadId": "fixture-thread", "turnId": "fixture-turn", "item": item}}},
                    {"emit": {"method": "turn/completed", "params": {
                        "threadId": "fixture-thread",
                        "turn": {"id": "fixture-turn", "status": "completed"}}}}
                ]}
            ], "default": []}),
        );
        let stop = StopCheckpoint::from(&Cancellation::new());
        let mut transport = Transport::spawn(
            &executable,
            &fixture.root,
            &capture.scratch,
            &[],
            &stop,
            false,
        )
        .unwrap();
        continuity::pending(&app.writer().unwrap().store.connection, &run).unwrap();
        let start_id = transport.begin_request("turn/start", json!({})).unwrap();
        // The acknowledgement is received but not processed, and the deadline has passed.
        transport.hold_received(1, Duration::from_secs(5));
        let work_steps = crate::agent::work_steps::begin(&app.core, &run.run_id).unwrap();
        let mut session =
            TurnSession::new(transport, "fixture-thread".into(), start_id, work_steps);
        session.start = StartState::Awaiting {
            deadline: Instant::now() - Duration::from_secs(1),
            observed_turn_id: None,
        };
        let (_commands, receiver) = mpsc::sync_channel(1);
        let completed = session
            .drive(&app.core, &mut run, &capture, &stop, &receiver)
            .unwrap();
        assert!(session.is_acknowledged());
        let steps = app.run_work_steps(&run.run_id).unwrap().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].kind, crate::agent::RunWorkStepKind::Command);
        assert_eq!(
            steps[0].detail.as_deref(),
            Some("cargo test\nExit status: 0")
        );
        drop(completed);
    }
}

//! One Claude Code turn: checks, continuity, the process, its stream and Stop (SPEC-010 E13).
//!
//! 1. Refuses what this increment does not run (`$` skills, reconciliation) and a Claude Code
//!    that is off, missing, too old or signed out, before anything starts; validates the model
//!    and level against the program's discovered models (`model_cache`, SPEC-021 D7).
//! 2. Loads the context's continuity: a bound context resumes its Claude Code session, whose
//!    boundary must match; a new one gets a session identity chosen here. The continuity fence
//!    is set before the process starts, as for Codex.
//! 3. Chooses the turn's grant from its writable folder (the workspace, or a project
//!    discussion's `new-specification` folder) and the user's commands setting, starts one
//!    process per turn in the working directory (`invocation`), sends one user message with the
//!    turn prompt and the rendered context, and reads its lines (`stream`) until `result`.
//! 4. At `system/init`: verifies the report, binds a new session, records the posted messages it
//!    now holds and the run's containment record.
//! 5. A stop sends Claude Code's interrupt control request, waits a short grace for its `result`,
//!    then the process tree ends; the run settles as Stopped.
//! 6. Steer now (SPEC-016 DD-13a): a session that reports message lifecycle events
//!    (`msg_lifecycle_v1`) registers its live turn; each claimed steering request is written to
//!    the open stdin as a user message with the request id as its `uuid` and `priority: "next"`,
//!    so the model takes it at its next tool boundary without an interrupt. Its `started`
//!    lifecycle event (or its `uuid` in `result.user_message_uuids`) is the delivery evidence;
//!    `cancelled`, `discarded` or `refused` returns it to the list. When the model ends its turn
//!    (the final answer is written), each message not started yet is cancelled
//!    (`cancel_async_message`), and at `result` the turn waits a short grace for the outcomes.
//!    A cancel not confirmed, or a start after `result`,
//!    leaves the request `Sending`, which the terminal save makes `Uncertain`: never re-sent. Such
//!    a message may still be in the session's history, so the context is fenced as after any
//!    uncertain delivery (`continuity::pending`): it is not resumed; a new context starts fresh.
//!    A failure to record an outcome is logged and leaves the request to the terminal save.
//!
//! The terminal output, the `result` line's Markdown (SPEC-026 D1), goes through the neutral
//! [`FinalOutput`] path. Clarifying questions arrive
//! as prose in the answer (E8 end-and-resume is a later increment); answer commands on the run's
//! channel are ignored, because no question form reaches a Claude Code turn.
use super::executable;
use super::invocation::{CONTRACT_VERSION, Grant, Invocation, Session};
use super::model_cache::Freshness;
use super::stream::{Expected, Line, MessageProgress, Stream};
use crate::agent::policy::{
    ContainmentPolicy, ContainmentProperty, Enforcement, Integration, IntegrationRecord,
    IntegrationState, PropertyRecord, RunContainment, ToolClass,
};
use crate::agent::providers::process::ProviderProcess;
use crate::agent::runner::{Command, persist};
use crate::agent::{
    AgentConfiguration, AgentRun, AgentRunStatus, AgentSteeringStatus, Capability, ModelRef,
    ProviderKind, capture::Capture, choice, continuity, instructions, output::FinalOutput,
    persistence, steering, stop::StopCheckpoint, unavailable,
};
use crate::{Cancellation, CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// How long a started process may take to report `system/init`.
const INIT_TIMEOUT: Duration = Duration::from_secs(120);
/// How long an interrupted turn gets to report its `result` before its tree ends.
const INTERRUPT_GRACE: Duration = Duration::from_secs(5);
/// Live run snapshots are persisted at most this often while only the preview changes.
const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(1);
/// How often the turn looks for steering requests whose wake-up was lost (C-06).
const STEERING_RECHECK: Duration = Duration::from_secs(1);
/// How long a finished turn waits for the outcome of cancelling messages that did not start.
const CANCEL_GRACE: Duration = Duration::from_secs(5);

/// Runs one admitted Claude Code turn of `run` to its completed output.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    if !capture.skill_inputs.is_empty() {
        return Err(unavailable(
            "Claude Code cannot use $ skills in Peer Spec yet. Remove the skill mention or choose a Codex model. No agent turn was started.",
        ));
    }
    if capture.is_reconciliation()? {
        return Err(unavailable(
            "Claude Code cannot run reconciliation turns in Peer Spec yet. No agent turn was started.",
        ));
    }
    let settings = persistence::settings_at(state.directory())?;
    let executable =
        executable::require_ready(&settings.claude, &capture.scratch, stop.cancellation())?;
    // The models the program lists (cached; discovered on a miss), as Codex's session opening
    // does: a saved level the model no longer offers becomes its default (SPEC-021 REQ-137.2), a
    // model it does not list is refused.
    let models = state.claude_models().models(
        &executable,
        capture.working_directory(),
        &capture.scratch,
        Freshness::Cached,
        stop.cancellation(),
    )?;
    stop.check()?;
    let configuration = &choice::with_offered_effort(configuration.clone(), &models.models())?;
    let reported_models = models.reported_ids(&configuration.model.model_id);
    let grant = Grant::for_turn(
        capture
            .workspace
            .as_deref()
            .or(capture.new_specification.as_deref()),
        &capture.scratch,
        settings.claude_commands,
        [&capture.repository.root, &capture.directory],
    );
    let policy = {
        let reads = state
            .reads()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        let version = continuity::policy_version(&reads, &run.context_id)?;
        ContainmentPolicy::for_version(version, state.directory())?
    };
    let requested = boundary(capture, &policy);
    let continuation = continuity::load(
        &*state
            .reads()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?,
        run,
    )?;
    if continuation
        .boundary
        .as_ref()
        .is_some_and(|previous| previous != &requested)
    {
        return Err(continuity::refused());
    }
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some(),
        &policy.denied_reads,
    )?;
    let session = match continuation.thread_id {
        Some(id) => Session::Resume(id),
        None => Session::New(uuid::Uuid::new_v4().to_string()),
    };
    let message = user_message(capture, grant)?;
    let invocation = Invocation {
        executable: &executable,
        model: &configuration.model.model_id,
        effort: &configuration.reasoning_effort,
        session: &session,
        repository: &capture.repository.root,
        capture: &capture.directory,
        scratch: &capture.scratch,
        new_specification: capture.new_specification.as_deref(),
        instructions: continuity::DEVELOPER_INSTRUCTIONS,
        policy: &policy,
        grant,
    };
    stop.check()?;
    {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::pending(&guard.store.connection, run)?;
    }
    // Until Claude Code reports the session start, nothing was submitted for certain: a failure
    // to start or to accept the message clears the fence (C-09), like a rejected thread opening.
    let started = ProviderProcess::<Value>::spawn(
        invocation.command(),
        capture.working_directory(),
        &capture.scratch,
        "Claude Code",
    )
    .and_then(|mut process| {
        process.send(&message, stop.cancellation())?;
        Ok(process)
    });
    let process = match started {
        Ok(process) => process,
        Err(error) => {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
            return Err(error);
        }
    };
    run.status = AgentRunStatus::Running;
    let work_steps = crate::agent::work_steps::begin(state, &run.run_id)?;
    persist(state, run)?;
    let mut live = Live {
        process,
        stream: Stream::default(),
        work_steps,
        session,
        requested,
        policy: &policy,
        grant,
        reported_models: &reported_models,
        last_persisted: Instant::now(),
        dirty: false,
        interrupt: None,
        steering: Steering::default(),
    };
    let result = live.drive(state, run, configuration, capture, stop, commands);
    if result.is_err() && run.provisional_text != live.stream.preview() {
        // The terminal snapshot keeps the latest provisional text.
        live.stream.preview().clone_into(&mut run.provisional_text);
    }
    live.process.terminate();
    live.work_steps.flush(state, &run.run_id)?;
    result
}

/// The context boundary a Claude Code session keeps: resuming it with another contract, policy,
/// working directory (the workspace), repository or deny list is refused (D20). The grant is not
/// part of it: a session resumes with another tool set (proven), so the commands setting applies
/// from the next turn (SPEC-016, changed 2026-10-14).
fn boundary(capture: &Capture, policy: &ContainmentPolicy) -> Value {
    let read_rules = json!(super::invocation::read_rules(policy));
    json!({
        "provider": ProviderKind::ClaudeCode.id(),
        "contract": CONTRACT_VERSION,
        "policy_version": policy.version(),
        "working_directory": capture.working_directory(),
        "repository_root": capture.repository.root,
        "settings_digest": crate::files::digest(read_rules.to_string().as_bytes()),
    })
}

/// The one user message of a turn: the turn prompt, then each application or untrusted context
/// entry in its own marked section (Codex receives the same entries as structured context). The
/// turn context states the editing means of `grant`. The prompt and the entries are recorded as
/// the turn's effective input (SPEC-020 REQ-132.3); no output schema is sent (SPEC-026 D1).
fn user_message(capture: &Capture, grant: Grant<'_>) -> Result<Value, WorkbenchError> {
    let prompt = capture.turn_prompt()?;
    let context = capture.additional_context(grant.editing_means())?;
    instructions::record_effective_input(capture, &prompt, &context, None)?;
    let mut text = prompt;
    if let Value::Object(entries) = context {
        for (name, entry) in entries {
            let kind = entry["kind"].as_str().unwrap_or("untrusted");
            let value = entry["value"].as_str().unwrap_or_default();
            text.push_str(&format!("\n\n<{name} kind=\"{kind}\">\n{value}\n</{name}>"));
        }
    }
    Ok(json!({
        "type": "user",
        "message": {"role": "user", "content": [{"type": "text", "text": text}]},
        "parent_tool_use_id": null,
        "session_id": "",
    }))
}

/// The enforcement matrix of a Claude Code run under `policy` with `grant` (REQ-066.2, SPEC-016
/// DD-08). Its file tools are confined by Claude Code itself (working directories, the `Edit`
/// allow rule for the workspace and `Read` deny rules) on every OS, and integrations are verified
/// off at session start. With commands, Bash gets its own rows: confined by the OS sandbox where
/// one exists (unverified until the macOS proof, SCN-322, runs) and not sandboxed at all where
/// none exists (Windows), so the matrix never claims that unconfined commands are contained. None
/// of these rows is probed.
pub(in crate::agent) fn matrix(
    policy: &ContainmentPolicy,
    grant: Grant<'_>,
) -> Vec<PropertyRecord> {
    let record = |tool_class, property, enforcement| PropertyRecord {
        tool_class,
        property,
        enforcement,
        residual_risk: None,
        probed: false,
    };
    let mut rows = Vec::new();
    for property in policy.properties() {
        match property {
            ContainmentProperty::DeniedReads
            | ContainmentProperty::WorkspaceOnlyWrites
            | ContainmentProperty::ScratchOnlyWrites => rows.push(record(
                ToolClass::FileTools,
                property,
                Enforcement::ProviderEnforced,
            )),
            ContainmentProperty::DisabledIntegrations => rows.push(record(
                ToolClass::Integrations,
                property,
                Enforcement::ProviderEnforced,
            )),
            // File tools open no connection; only commands can reach the network.
            ContainmentProperty::NoNetwork => {}
        }
        if let Grant::Commands { sandbox, .. } = grant
            && property != ContainmentProperty::DisabledIntegrations
        {
            let enforcement = match sandbox {
                Some(_) => Enforcement::Unverified,
                None => Enforcement::NotSandboxed,
            };
            rows.push(record(ToolClass::ShellCommands, property, enforcement));
        }
    }
    rows
}

/// The integrations of a verified session start: none is available.
fn integrations() -> Vec<IntegrationRecord> {
    [
        Integration::McpServers,
        Integration::Plugins,
        Integration::WebSearch,
    ]
    .into_iter()
    .map(|integration| IntegrationRecord::new(integration, IntegrationState::Disabled))
    .collect()
}

/// A started turn's process and what its stream has shown so far.
struct Live<'a> {
    process: ProviderProcess<Value>,
    stream: Stream,
    work_steps: crate::agent::work_steps::TurnWorkSteps,
    session: Session,
    requested: Value,
    policy: &'a ContainmentPolicy,
    grant: Grant<'a>,
    /// What `system/init` may report as the chosen model (`stream::Expected::models`).
    reported_models: &'a [&'a str],
    last_persisted: Instant,
    /// The preview changed since the last persisted snapshot.
    dirty: bool,
    /// When the interrupt was sent, with the stop that caused it.
    interrupt: Option<(Instant, WorkbenchError)>,
    steering: Steering,
}

/// The messages steered into the running turn that are not decided yet (SPEC-016 DD-13a). The
/// durable `agent_steering` rows stay the source of truth; this tracks only what this process was
/// sent.
#[derive(Default)]
struct Steering {
    /// The session reported message lifecycle events and its live turn is registered.
    enabled: bool,
    /// A wake-up arrived; claim queued requests now instead of at the re-check.
    wanted: bool,
    last_check: Option<Instant>,
    /// Sent and neither started nor dropped yet, by request id (the message's `uuid`).
    sent: Vec<String>,
    /// Cancel control requests awaiting their response, by control request id → request id.
    cancels: Vec<(String, String)>,
    /// The final answer is written: nothing more is sent, and what did not start is cancelled.
    closed: bool,
    /// The `result` arrived: a message starting now runs after the turn and is not delivered.
    ended: bool,
    /// A message started after `result`: the session holds input the turn did not take.
    started_after_result: bool,
}

impl Live<'_> {
    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        configuration: &AgentConfiguration,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<FinalOutput, WorkbenchError> {
        let started = Instant::now();
        let mut initialized = false;
        loop {
            self.work_steps.flush_due(state, &run.run_id)?;
            // Answer commands are dropped: no question form reaches a Claude Code turn.
            while let Ok(command) = commands.try_recv() {
                if matches!(command, Command::Steering) {
                    self.steering.wanted = true;
                }
            }
            if let Some((sent, _)) = &self.interrupt {
                if sent.elapsed() >= INTERRUPT_GRACE {
                    return Err(self.stopped());
                }
            } else if let Err(error) = stop.check() {
                self.interrupt(error);
            }
            if !initialized && started.elapsed() >= INIT_TIMEOUT && self.interrupt.is_none() {
                return Err(unavailable(&format!(
                    "Claude Code did not start its session within {} seconds.",
                    INIT_TIMEOUT.as_secs()
                )));
            }
            self.flush(state, run)?;
            self.deliver(state, run)?;
            let line = match self
                .process
                .receiver
                .recv_timeout(Duration::from_millis(100))
            {
                Ok(Ok(line)) => line,
                Ok(Err(_)) => {
                    return Err(unavailable(
                        "Claude Code sent output Peer Spec could not read. Retained output is provisional.",
                    ));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if self.interrupt.is_some() {
                        return Err(self.stopped());
                    }
                    return Err(unavailable(
                        "Claude Code ended without a result. Retained output is provisional.",
                    ));
                }
            };
            let expected = Expected {
                session_id: self.session.id(),
                models: self.reported_models,
                minimum_version: executable::MINIMUM_VERSION,
                tools: self.grant.tools(),
            };
            match self.stream.line(&line, &expected)? {
                Line::Init(init) => {
                    if initialized {
                        return Err(unavailable("Claude Code started its session twice."));
                    }
                    initialized = true;
                    self.started(state, run, capture, &init.capabilities)?;
                    run.effective_model = Some(ModelRef {
                        provider: ProviderKind::ClaudeCode,
                        model_id: init.model,
                    });
                    run.effective_reasoning_effort = Some(configuration.reasoning_effort.clone());
                    persist(state, run)?;
                }
                Line::Preview => {
                    self.dirty = true;
                }
                Line::WorkSteps(steps) => {
                    if !initialized {
                        return Err(unavailable(
                            "Claude Code reported work before its session was verified.",
                        ));
                    }
                    self.work_steps.record(state, &run.run_id, steps)?;
                }
                // Limits come only from the user's own runs (REQ-068.4, SPEC-012 D6).
                Line::RateLimit(bucket) => {
                    state
                        .provider_limits()
                        .record_reported(ProviderKind::ClaudeCode, bucket);
                    crate::agent::limits::publish(state, ProviderKind::ClaudeCode);
                }
                Line::Finished(finished) => {
                    if self.interrupt.is_some() {
                        return Err(self.stopped());
                    }
                    if !initialized || finished.session_id != self.session.id() {
                        return Err(unavailable(
                            "Claude Code's result does not belong to this turn's session.",
                        ));
                    }
                    // Also an error result reports what the session holds now.
                    self.record_usage(state, run, configuration)?;
                    self.settle_steering(state, run, &finished.user_message_uuids)?;
                    let Some(output) = finished.output.filter(|_| !finished.is_error) else {
                        let ended = format!(
                            "{}{}",
                            finished.subtype,
                            finished
                                .terminal_reason
                                .map(|reason| format!(", {reason}"))
                                .unwrap_or_default()
                        );
                        // Claude Code's own explanation says what went wrong; the subtype alone
                        // ("success" for an API error) does not.
                        return Err(unavailable(&match finished.error_text {
                            Some(text) => format!("Claude Code stopped the turn: {text} ({ended})"),
                            None => format!(
                                "Claude Code ended the turn with {ended}. Retained output is provisional."
                            ),
                        }));
                    };
                    return FinalOutput::parse(&output, false);
                }
                Line::Answering => self.close_steering(),
                Line::Message { uuid, progress } => {
                    self.message_progress(state, run, &uuid, progress);
                }
                Line::ControlResponse {
                    request_id,
                    cancelled,
                } => self.cancel_response(state, run, &request_id, cancelled),
                Line::Other => {}
            }
        }
    }

    /// Records a verified session start: binds a new session, records which posted messages the
    /// session now holds (clearing the fence), the run's containment record, and whether the
    /// session takes steered messages (its live turn, else the reason Steer now is disabled).
    fn started(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
        capabilities: &[String],
    ) -> Result<(), WorkbenchError> {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        let connection = &guard.store.connection;
        if let Session::New(id) = &self.session {
            continuity::bind(connection, run, id, &self.requested)?;
            continuity::pending(connection, run)?;
        }
        let transaction = connection.unchecked_transaction()?;
        continuity::acknowledged(&transaction, run, capture)?;
        persistence::record_containment(
            &transaction,
            &run.run_id,
            &RunContainment::new(
                ProviderKind::ClaudeCode,
                self.policy,
                matrix(self.policy, self.grant),
                integrations(),
            ),
        )?;
        let listed = steering::record_session(
            &transaction,
            run,
            capabilities,
            self.session.id(),
            &run.run_id,
        )?;
        transaction.commit()?;
        if listed {
            crate::agent::publish_follow_ups(&guard, &run.conversation_id)?;
        }
        self.steering.enabled =
            ProviderKind::ClaudeCode.steer_turn(capabilities) == Capability::Available;
        // A resumed session continues from here on, like a bound new one.
        self.session = Session::Resume(self.session.id().to_owned());
        Ok(())
    }

    /// Records the turn's context usage (SPEC-012 D6): the last main-conversation request against
    /// the window the result reported for the session's model. Nothing is recorded when no
    /// request reported readable usage; the previous observation stays.
    fn record_usage(
        &self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        configuration: &AgentConfiguration,
    ) -> Result<(), WorkbenchError> {
        let model = run
            .effective_model
            .as_ref()
            .map_or(configuration.model.model_id.as_str(), |model| {
                model.model_id.as_str()
            });
        let Some(report) = self.stream.usage_report(model) else {
            return Ok(());
        };
        let mut usage = crate::agent::usage::TurnContextUsage::new();
        usage.record(run, report);
        usage.flush(state, &run.run_id)
    }

    /// Persists the preview when it changed and the interval passed.
    fn flush(&mut self, state: &Arc<CoreState>, run: &mut AgentRun) -> Result<(), WorkbenchError> {
        if !self.dirty || self.last_persisted.elapsed() < SNAPSHOT_INTERVAL {
            return Ok(());
        }
        self.stream.preview().clone_into(&mut run.provisional_text);
        persist(state, run)?;
        self.dirty = false;
        self.last_persisted = Instant::now();
        Ok(())
    }

    /// Claims the queued steering requests (after a wake-up, or at the re-check) and writes each
    /// to stdin as a user message for the next tool boundary. A message that could not be written
    /// is `Uncertain`: part of it may have reached Claude Code.
    fn deliver(&mut self, state: &Arc<CoreState>, run: &AgentRun) -> Result<(), WorkbenchError> {
        if !self.steering.enabled || self.steering.closed || self.interrupt.is_some() {
            return Ok(());
        }
        if !self.steering.wanted
            && self
                .steering
                .last_check
                .is_none_or(|checked| checked.elapsed() >= STEERING_RECHECK)
        {
            self.steering.last_check = Some(Instant::now());
            let reads = state.reads()?;
            self.steering.wanted = steering::has_queued(&reads, &run.run_id)?;
        }
        if !std::mem::take(&mut self.steering.wanted) {
            return Ok(());
        }
        loop {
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
            let Some(delivery) = delivery else {
                return Ok(());
            };
            if delivery.thread_id != self.session.id() || delivery.turn_id != run.run_id {
                return Err(unavailable(
                    "Steering belongs to a different provider turn.",
                ));
            }
            let id = delivery.receipt.request_id;
            let message = json!({
                "type": "user",
                "uuid": id,
                "priority": "next",
                "message": {"role": "user", "content": [{"type": "text", "text": delivery.body}]},
                "parent_tool_use_id": null,
                "session_id": "",
            });
            match self.process.send(&message, &Cancellation::new()) {
                Ok(()) => self.steering.sent.push(id),
                Err(error) => {
                    let detail = format!(
                        "Claude Code may not have received this message ({error}). It will not be resent."
                    );
                    self.settle(state, run, &id, AgentSteeringStatus::Uncertain, &detail);
                }
            }
        }
    }

    /// The final answer is written: no more messages are sent, and each sent message that did
    /// not start is cancelled. A cancel that cannot be sent is decided at the terminal save.
    fn close_steering(&mut self) {
        self.steering.closed = true;
        for id in &self.steering.sent {
            if self.steering.cancels.iter().any(|(_, sent)| sent == id) {
                continue;
            }
            let request_id = format!("cancel-{id}");
            let request = json!({"type": "control_request", "request_id": request_id,
                "request": {"subtype": "cancel_async_message", "message_uuid": id}});
            if self.process.send(&request, &Cancellation::new()).is_ok() {
                self.steering.cancels.push((request_id, id.clone()));
            }
        }
    }

    /// A lifecycle event of a sent message: `started` delivers it (after `result` it runs after
    /// the turn, so it is `Uncertain`); dropped returns it to the list.
    fn message_progress(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        uuid: &str,
        progress: MessageProgress,
    ) {
        let Some(index) = self.steering.sent.iter().position(|id| id == uuid) else {
            return;
        };
        let id = self.steering.sent.remove(index);
        match progress {
            MessageProgress::Started if self.steering.ended => {
                self.steering.started_after_result = true;
                self.settle(
                    state,
                    run,
                    &id,
                    AgentSteeringStatus::Uncertain,
                    steering::ENDED_UNCONFIRMED,
                );
            }
            MessageProgress::Started => {
                self.settle(state, run, &id, AgentSteeringStatus::Delivered, "")
            }
            MessageProgress::Dropped => self.settle(
                state,
                run,
                &id,
                AgentSteeringStatus::Rejected,
                steering::RETURNED,
            ),
        }
    }

    /// The response to a cancel: a confirmed cancel returns the message to the list; otherwise it
    /// stays sent until its lifecycle or the terminal save decides it.
    fn cancel_response(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        request_id: &str,
        cancelled: Option<bool>,
    ) {
        let Some(index) = self
            .steering
            .cancels
            .iter()
            .position(|(sent, _)| sent == request_id)
        else {
            return;
        };
        let (_, id) = self.steering.cancels.remove(index);
        if cancelled == Some(true) {
            self.message_progress(state, run, &id, MessageProgress::Dropped);
        }
    }

    /// At `result`: the messages the turn took are delivered; the others are cancelled, and the
    /// turn waits up to [`CANCEL_GRACE`] for those outcomes. Lines other than lifecycle events and
    /// control responses after `result` belong to no turn of Peer Spec's and are not read. A
    /// message that started after `result`, or whose cancel was not confirmed, may be in the
    /// session's history: the context is fenced, so it is never resumed with that input.
    fn settle_steering(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        taken: &[String],
    ) -> Result<(), WorkbenchError> {
        for uuid in taken {
            self.message_progress(state, run, uuid, MessageProgress::Started);
        }
        self.steering.ended = true;
        self.close_steering();
        let deadline = Instant::now() + CANCEL_GRACE;
        while !self.steering.cancels.is_empty() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let line = match self.process.receiver.recv_timeout(left) {
                Ok(Ok(line)) => line,
                Ok(Err(_)) | Err(_) => break,
            };
            if !matches!(
                line["type"].as_str(),
                Some("command_lifecycle" | "control_response")
            ) {
                continue;
            }
            let expected = Expected {
                session_id: self.session.id(),
                models: &[],
                minimum_version: executable::MINIMUM_VERSION,
                tools: &[],
            };
            match self.stream.line(&line, &expected)? {
                Line::Message { uuid, progress } => {
                    self.message_progress(state, run, &uuid, progress);
                }
                Line::ControlResponse {
                    request_id,
                    cancelled,
                } => self.cancel_response(state, run, &request_id, cancelled),
                _ => {}
            }
        }
        if self.steering.started_after_result || !self.steering.sent.is_empty() {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage is unavailable."))?;
            continuity::pending(&guard.store.connection, run)?;
        }
        Ok(())
    }

    /// Records a steering outcome (an empty `detail` records none) and publishes it. A failure is
    /// logged with its code only and leaves the request `Sending`, which the terminal save
    /// decides; it never ends the turn.
    fn settle(
        &self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        id: &str,
        status: AgentSteeringStatus,
        detail: &str,
    ) {
        let settled = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))
            .and_then(|guard| {
                steering::settle(
                    &guard,
                    &run.run_id,
                    id,
                    status,
                    (!detail.is_empty()).then_some(detail),
                )
            });
        if let Err(error) = settled {
            crate::diagnostics_log::warning(
                "agent.steering",
                format_args!(
                    "steering request {id} of run {} was not recorded ({})",
                    run.run_id,
                    error.code()
                ),
            );
        }
    }

    /// Sends Claude Code's interrupt control request once; the turn then waits up to
    /// [`INTERRUPT_GRACE`] for its result. A failed send leaves the teardown to end the tree.
    fn interrupt(&mut self, stop: WorkbenchError) {
        let request = json!({"type": "control_request", "request_id": format!("stop-{}", uuid::Uuid::new_v4()),
            "request": {"subtype": "interrupt"}});
        // The stop already happened, so the send gets its whole input deadline.
        let _ = self.process.send(&request, &Cancellation::new());
        self.interrupt = Some((Instant::now(), stop));
    }

    /// The stop error that caused the interrupt.
    fn stopped(&mut self) -> WorkbenchError {
        self.interrupt
            .take()
            .map_or_else(Cancellation::cancelled, |(_, error)| error)
    }
}

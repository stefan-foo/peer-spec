//! One Claude Code turn: checks, continuity, the process, its stream and Stop (SPEC-010 E13).
//!
//! 1. Refuses what this increment does not run (`$` skills, reconciliation) and a Claude Code
//!    that is off, missing, too old or signed out, before anything starts.
//! 2. Loads the context's continuity: a bound context resumes its Claude Code session, whose
//!    boundary must match; a new one gets a session identity chosen here. The continuity fence
//!    is set before the process starts, as for Codex.
//! 3. Chooses the turn's grant from its workspace and the user's commands setting, starts one
//!    process per turn in the working directory (`invocation`), sends one user message with the
//!    turn prompt and the rendered context, and reads its lines (`stream`) until `result`.
//! 4. At `system/init`: verifies the report, binds a new session, records the posted messages it
//!    now holds and the run's containment record.
//! 5. A stop sends Claude Code's interrupt control request, waits a short grace for its `result`,
//!    then the process tree ends; the run settles as Stopped.
//!
//! The terminal output goes through the neutral [`FinalOutput`] path. Clarifying questions arrive
//! as prose in the answer (E8 end-and-resume is a later increment); the run's command channel is
//! drained and ignored, because no question or steering reaches a Claude Code turn.
use super::executable;
use super::invocation::{CONTRACT_VERSION, Grant, Invocation, Session};
use super::stream::{Expected, Line, Stream};
use crate::agent::policy::{
    ContainmentPolicy, ContainmentProperty, Enforcement, Integration, IntegrationRecord,
    IntegrationState, PropertyRecord, RunContainment, ToolClass,
};
use crate::agent::providers::process::ProviderProcess;
use crate::agent::runner::{Command, persist};
use crate::agent::{
    AgentConfiguration, AgentRun, AgentRunStatus, ModelRef, ProviderKind, capture::Capture,
    continuity, output::FinalOutput, persistence, stop::StopCheckpoint, unavailable,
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
    let settings = persistence::settings_at(state.directory(), || state.reads())?;
    let executable =
        executable::require_ready(&settings.claude, &capture.scratch, stop.cancellation())?;
    let grant = Grant::for_turn(
        capture.workspace.as_deref(),
        settings.claude_commands,
        [&capture.repository.root, &capture.directory],
    );
    let policy = {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        let version = continuity::policy_version(&guard.store.connection, &run.context_id)?;
        ContainmentPolicy::for_version(version, state.directory())?
    };
    let requested = boundary(capture, &policy);
    let continuation = {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::load(&guard.store.connection, run)?
    };
    if continuation
        .boundary
        .as_ref()
        .is_some_and(|previous| previous != &requested)
    {
        return Err(continuity::refused());
    }
    capture.write_turn_context(
        &continuation.sent_messages,
        continuation.thread_id.is_some(),
    )?;
    let session = match continuation.thread_id {
        Some(id) => Session::Resume(id),
        None => Session::New(uuid::Uuid::new_v4().to_string()),
    };
    let schema = capture.output_schema()?;
    let message = user_message(capture, grant, &policy)?;
    let invocation = Invocation {
        executable: &executable,
        model: &configuration.model.model_id,
        effort: &configuration.reasoning_effort,
        session: &session,
        repository: &capture.repository.root,
        capture: &capture.directory,
        instructions: continuity::DEVELOPER_INSTRUCTIONS,
        schema: &schema,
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
        creation: capture.uses_creation()?,
        last_persisted: Instant::now(),
        dirty: false,
        interrupt: None,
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
/// action states the editing means of `grant`.
fn user_message(
    capture: &Capture,
    grant: Grant<'_>,
    policy: &ContainmentPolicy,
) -> Result<Value, WorkbenchError> {
    let mut text = capture.turn_prompt()?;
    if let Value::Object(entries) =
        capture.additional_context(grant.editing_means(), &policy.denied_reads)?
    {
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
    creation: bool,
    last_persisted: Instant,
    /// The preview changed since the last persisted snapshot.
    dirty: bool,
    /// When the interrupt was sent, with the stop that caused it.
    interrupt: Option<(Instant, WorkbenchError)>,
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
            // No question or steering reaches a Claude Code turn; wake-ups are dropped.
            while commands.try_recv().is_ok() {}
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
                model: &configuration.model.model_id,
                minimum_version: executable::MINIMUM_VERSION,
                tools: self.grant.tools(),
            };
            match self.stream.line(&line, &expected)? {
                Line::Init(init) => {
                    if initialized {
                        return Err(unavailable("Claude Code started its session twice."));
                    }
                    initialized = true;
                    self.started(state, run, capture)?;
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
                    let Some(output) = finished.output.filter(|_| !finished.is_error) else {
                        return Err(unavailable(&format!(
                            "Claude Code ended the turn with {}{}. Retained output is provisional.",
                            finished.subtype,
                            finished
                                .terminal_reason
                                .map(|reason| format!(" ({reason})"))
                                .unwrap_or_default()
                        )));
                    };
                    return FinalOutput::parse(&output, self.creation);
                }
                Line::ControlResponse { .. } | Line::Other => {}
            }
        }
    }

    /// Records a verified session start: binds a new session, records which posted messages the
    /// session now holds (clearing the fence) and the run's containment record.
    fn started(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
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
        transaction.commit()?;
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

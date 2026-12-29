//! One admitted ACP turn. Setup restores the context before sending new input; a durable fence
//! precedes the prompt and is cleared only by its correlated successful response. Stops cancel the
//! session, deny open approvals, then reap the child. Shell approval grants one call.
//!
//! Steer now (SPEC-016 DD-13a): the session's live turn is registered when the prompt is sent.
//! A claimed steering request (after a `Command::Steering` wake-up or the periodic re-check) is
//! sent as another `session/prompt` on the same session; the running agent loop takes it at its
//! next step, and if the loop already ended the agent runs it as its own loop. ACP sends no
//! separate acknowledgement, so only the steer's correlated `end_turn` response settles it
//! `Delivered`; an error response settles it `Rejected` (it returns to the list). One steer is in
//! flight at a time, and none is sent once the primary prompt has answered. The turn completes
//! after the primary prompt and the steer in flight have both answered; their chunks form one
//! final text. A steer still unanswered when the turn stops or fails stays `Sending`, which the
//! terminal save (`steering::finish`) makes `Uncertain`: it is never re-sent. A steer naming a
//! skill is refused (`Rejected`) and runs after the turn, where the prompt captures its skill.
use super::client::{self, Client};
use super::file_authority::{FileAuthority, FileDecision};
use crate::agent::{
    Access, AgentApprovalKind, AgentApprovalRequest, AgentConfiguration, AgentRun, AgentRunStatus,
    AgentSteeringStatus, Capability, InputSupport, ProviderKind, approvals,
    capture::{Capture, attachments::ImageInput},
    choice, continuity, extensions, fork_start, images_unreadable, instructions,
    output::{FinalOutput, preview::text as preview_text, segments::TextSegments},
    persistence,
    policy::{
        ContainmentPolicy, Enforcement, Integration, IntegrationRecord, IntegrationState,
        PropertyRecord, RunContainment, ToolClass,
    },
    providers::{
        EditingMeans,
        context_process::{ContextProcess, ContextProcesses},
        program_identity::ProgramIdentity,
    },
    questions,
    runner::{Command, persist},
    side_chat_start::{SideChatStart, TranscriptReason},
    steering,
    stop::StopCheckpoint,
    unavailable,
    usage::{SessionCost, TokenCounts, TurnContextUsage, UsageReport},
    work_steps::{self, FileEdits, RunWorkStepKind, StepUpdate},
};
use crate::{Cancellation, CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// A loaded ACP workspace session. No per-turn approval or file authority survives.
/// The server list can include a bearer token and must never be logged.
pub(crate) struct WorkspaceProcess {
    client: Client,
    session_id: String,
    program: ProgramIdentity,
    mode: &'static str,
    web: bool,
    boundary: Value,
    servers: Vec<extensions::McpServer>,
}

impl ContextProcess for WorkspaceProcess {
    const PROVIDER: &'static str = "OpenCode";

    fn usable(&mut self) -> bool {
        self.client.usable()
    }
}

/// The workbench's bounded registry of ACP workspace sessions.
pub(crate) type WorkspaceProcesses = ContextProcesses<WorkspaceProcess>;

/// What a provider supplies to one ACP turn: the parts its agent program does differently.
pub(in crate::agent) struct Agent<'a> {
    /// The provider of record: its name in messages, its id in boundaries, approvals and steps.
    pub kind: ProviderKind,
    /// The provider's isolated launch of its ACP server.
    pub command: std::process::Command,
    /// The reasoning levels the provider prefers per model. The turn reads the selected model's
    /// levels from its own session, so no separate model discovery runs per turn.
    pub preference: client::EffortPreference,
    pub session: Session<'a>,
    /// The provider's Web access switch.
    pub web: bool,
}

/// Where a session starts and which operations it may expose.
pub(in crate::agent) enum Session<'a> {
    /// The provider's controlled workspace agent, selected by its configured mode ID.
    Workspace {
        mode: &'static str,
        program: ProgramIdentity,
        scratch: std::path::PathBuf,
        processes: &'a WorkspaceProcesses,
        /// The provider session copied for this turn, which starts a fork's context.
        forked: Option<String>,
    },
    /// A provider-native text/image agent with no tools, running outside the repository.
    Answers {
        directory: std::path::PathBuf,
        scratch: std::path::PathBuf,
        auth_method: Option<&'static str>,
    },
}

/// Runs Ask and Request edit through ACP; unsupported actions are refused by the provider
/// before any prompt.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
    agent: Agent<'_>,
) -> Result<FinalOutput, WorkbenchError> {
    let Agent {
        kind,
        command,
        preference,
        session,
        web,
    } = agent;
    let policy = {
        let reads = state.reads()?;
        ContainmentPolicy::for_version(
            continuity::policy_version(&reads, &run.context_id)?,
            state.directory(),
        )?
    };
    // Web access is not part of the boundary: PeerSpec
    // decides the web tools' permission requests by this turn's switch, so a session resumes
    // with the switch changed (as Claude Code's does). The extensions' MCP servers are, when
    // there are any: a changed set opens a replacement session and replays the local discussion.
    let answers_only = matches!(&session, Session::Answers { .. });
    let (directory, scratch, auth_method, mcp_servers) = match &session {
        Session::Workspace { scratch, .. } => (
            capture.working_directory(),
            scratch.as_path(),
            None,
            capture.place().mcp_servers()?,
        ),
        Session::Answers {
            directory,
            scratch,
            auth_method,
        } => (
            directory.as_path(),
            scratch.as_path(),
            *auth_method,
            Vec::new(),
        ),
    };
    let mut boundary = json!({"provider":kind.id(),"contract":1,"policy_version":policy.version(),
        "working_directory":directory});
    if answers_only {
        boundary["answer_only"] = json!(true);
        boundary["mcp_servers"] = json!([]);
    } else {
        boundary["repository_root"] = json!(capture.repository.root);
        boundary["denied_reads"] = json!(policy.denied_reads);
        if let Some(project) = &capture.project_directory {
            boundary["project_write_directory"] = json!(project);
        }
        extensions::add_to_boundary(&mut boundary, &mcp_servers);
        continuity::mark_access(&mut boundary, capture.access);
    }
    let mut continuation =
        continuity::load(&*state.reads()?, run)?.for_extension_boundary(&boundary)?;
    let mut workspace = match &session {
        Session::Workspace {
            processes,
            program,
            mode,
            ..
        } => Some((processes.checkout(&run.context_id)?, program, *mode)),
        Session::Answers { .. } => None,
    };
    let reused = workspace.as_mut().and_then(|(lease, program, mode)| {
        lease.live.take().filter(|live| {
            continuation.thread_id.as_ref() == Some(&live.session_id)
                && &live.program == *program
                && live.mode == *mode
                && live.web == web
                && live.boundary == boundary
                && live.servers == mcp_servers
        })
    });
    let attached = reused.is_some();
    let mut client = if let Some(live) = reused {
        live.client
    } else {
        let (mut client, initialized) =
            Client::start(kind, command, directory, scratch, stop.cancellation())?;
        if answers_only {
            let (_, version) = crate::agent::providers::antigravity::runtime_version(&initialized)?;
            crate::agent::providers::antigravity::require_version(version)?;
            crate::agent::providers::antigravity::authenticate(
                &mut client,
                &initialized,
                auth_method,
                stop.cancellation(),
            )?;
        }
        client
    };
    let mut forked = match &session {
        Session::Workspace { forked, .. } => forked.clone(),
        Session::Answers { .. } => None,
    };
    if !attached && let Some(id) = continuation.thread_id.as_ref().or(forked.as_ref()) {
        let resumed = client.request(
            "session/load",
            json!({"sessionId":id,"cwd":directory,"mcpServers":client::session_servers(&mcp_servers)}),
            stop.cancellation(),
        );
        match resumed {
            // Only a correlated resource-not-found response on the empty, validated workspace
            // permits replay into a fresh session. No user prompt has been issued.
            Err(WorkbenchError::ContextRefused(_)) if answers_only => {
                continuation = continuity::Continuation::new_context();
            }
            Err(WorkbenchError::ContextRefused(_)) if forked.is_some() => {
                forked = None;
                capture.settle_side_chat_start(SideChatStart::Transcript {
                    reason: TranscriptReason::Rejected,
                })?;
            }
            other => {
                other?;
            }
        }
    }
    let session_id = match &continuation.thread_id {
        Some(id) => id.clone(),
        None if let Some((id, fork)) = forked.zip(capture.planned_fork()) => {
            let writer = state.writer()?;
            let connection = &writer.store.connection;
            continuity::pending(connection, run)?;
            continuity::bind(connection, run, &id, &boundary)?;
            fork_start::bound(connection, run, capture)?;
            crate::agent::cost::seed_fork(
                connection,
                &crate::agent::cost::Entry {
                    run_id: &run.run_id,
                    conversation_id: &run.conversation_id,
                    context_id: &run.context_id,
                    provider: kind,
                    currency: "USD",
                },
                &fork.parent_thread_id,
                fork.after_run.as_deref(),
                &crate::diagnostics_log::utc_timestamp(std::time::SystemTime::now()),
            )?;
            capture.settle_side_chat_start(SideChatStart::Fork(fork.clone()))?;
            id
        }
        None => {
            let session = client.new_session(directory, &mcp_servers, stop.cancellation())?;
            let id = client::required_text(kind, &session, "sessionId")?.to_owned();
            // An agent that lists no model has no connected backend: it is not signed in, and
            // no prompt is sent (its own session tells, so no discovery runs per turn).
            if client::model_options(kind, &session)?.is_empty() {
                return Err(crate::agent::turn_failure(
                    crate::TurnFailureKind::ProviderSetup,
                    &format!(
                        "{name} has no connected model backend. Sign in to one, then check {name} in Settings → Providers. No prompt was sent.",
                        name = kind.display_name()
                    ),
                ));
            }
            let writer = state.writer()?;
            continuity::pending(&writer.store.connection, run)?;
            continuity::bind(&writer.store.connection, run, &id, &boundary)?;
            id
        }
    };
    // Selecting the provider's explicit mode prevents a user's default agent from changing
    // permissions.
    if let Session::Workspace { mode, .. } = &session {
        client.set_option(&session_id, "mode", *mode, stop.cancellation())?;
    }
    let model_configuration = client.set_option(
        &session_id,
        "model",
        &configuration.model.model_id,
        stop.cancellation(),
    )?;
    // The selected model's levels as this session offers them: a saved level it no longer
    // offers runs at the model's default (SCN-405), as with a discovered list.
    let configuration = choice::with_offered_effort(
        configuration.clone(),
        &[client::selected_model(
            &client,
            &configuration.model.model_id,
            preference,
            &model_configuration,
        )?],
    )?;
    let efforts = client::efforts(kind, &model_configuration)?;
    if !efforts.contains(&configuration.reasoning_effort) {
        return Err(unavailable(&format!(
            "{} no longer offers the selected reasoning level. Check its models again. No prompt was sent.",
            kind.display_name()
        )));
    }
    if efforts.len() > 1 {
        // Set the effort explicitly: a resumed session can retain a prior high/low variant.
        client.set_option(
            &session_id,
            client::effort_id(kind, &model_configuration)?,
            &configuration.reasoning_effort,
            stop.cancellation(),
        )?;
    }
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some(),
        web,
        &policy.denied_reads,
    )?;
    let prompt = if answers_only {
        prompt_with_scope(capture, stop.cancellation(), true)?
    } else {
        prompt(capture, stop.cancellation())?
    };
    let blocks = prompt_blocks(
        &prompt,
        &capture.image_inputs()?,
        client.images(),
        client.provider(),
    )?;
    let authority = FileAuthority::for_place(&capture.place(), state.directory(), &policy);
    run.effective_model = Some(configuration.model.clone());
    run.effective_reasoning_effort = Some(configuration.reasoning_effort.clone());
    run.status = AgentRunStatus::Running;
    persist(state, run)?;
    {
        let writer = state.writer()?;
        persistence::record_containment(
            &writer.store.connection,
            &run.run_id,
            &if answers_only {
                crate::agent::providers::antigravity::containment(&policy)
            } else {
                matrix(kind, &policy, capture.access, web)
            },
        )?;
        if steering::record_session(&writer.store.connection, run, &[], &session_id, &run.run_id)? {
            crate::agent::publish_follow_ups(&writer, &run.conversation_id)?;
        }
        continuity::pending(&writer.store.connection, run)?;
    }
    stop.check()?;
    let prompt_id = client.send(
        "session/prompt",
        json!({"sessionId":session_id,"prompt":blocks}),
        stop.cancellation(),
    )?;
    let mut live = Live {
        client,
        session_id,
        prompt_id,
        answered: false,
        worked: false,
        text: TextSegments::new(kind),
        message: None,
        messages: 0,
        open: None,
        thought: None,
        authority,
        conversation_id: run.conversation_id.clone(),
        access: capture.access,
        another_persons_request: capture.another_persons_request,
        phone_origin: approvals::is_phone_origin(
            &*state.reads()?,
            &run.run_id,
            &run.conversation_id,
        )?,
        web,
        last_persisted: Instant::now(),
        steps: work_steps::begin(state, &run.run_id)?,
        usage: TurnContextUsage::new(),
        tools: BTreeMap::new(),
        steering: Steering {
            enabled: kind.steer_turn(&[]) == Capability::Available,
            ..Steering::default()
        },
    };
    let result = live.drive(state, run, capture, stop, commands);
    // A turn that ends without an answer keeps its last message as the partial answer; the
    // earlier ones are its commentary steps (SPEC-034 D5).
    run.provisional_text = preview_text(live.text.answer()).to_owned();
    run.provisional_step = live.text.answer_step();
    // Whatever the outcome, the stream has ended, and so has its last reasoning part.
    live.end_thought(state, run)?;
    live.steps.flush(state, &run.run_id)?;
    live.usage.flush(state, &run.run_id);
    if let Some((mut lease, program, mode)) = workspace
        && result.is_ok()
        && live.open.is_none()
        && live.steering.sent.is_none()
        && live.client.usable()
    {
        lease.live = Some(WorkspaceProcess {
            client: live.client,
            session_id: live.session_id,
            program: program.clone(),
            mode,
            web,
            boundary,
            servers: mcp_servers,
        });
        lease.keep();
    }
    result
}

/// The prompt's content blocks: the text, then an image block for each image of the triggering
/// message when the agent said it takes them (`images`). The person's own images the agent cannot
/// take refuse the turn, so none is dropped silently; a design request's pictures are not among
/// `images` then, its context entry names them by path (SPEC-024 REQ-184.2). Files that are not
/// images are listed in the text by path.
fn prompt_blocks(
    prompt: &str,
    images: &[ImageInput],
    support: InputSupport,
    provider: ProviderKind,
) -> Result<Vec<Value>, WorkbenchError> {
    if !images.is_empty() && support != InputSupport::Supported {
        return Err(images_unreadable(provider.display_name()));
    }
    let mut blocks = vec![json!({"type":"text","text":prompt})];
    for image in images {
        let bytes = std::fs::read(&image.path)?;
        blocks.push(json!({"type":"image","mimeType":image.media_type,
            "data":crate::agent::providers::base64::encode(&bytes)}));
    }
    Ok(blocks)
}

/// The turn prompt with the selected skills and the captured context appended, as every ACP and
/// OpenCode 2.x turn sends it; records the effective input. These sessions have no instructions
/// of their own, so a context's first turn starts with the stable instructions.
pub(in crate::agent) fn prompt(
    capture: &Capture,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    prompt_with_scope(capture, cancellation, false)
}

fn prompt_with_scope(
    capture: &Capture,
    cancellation: &Cancellation,
    answers_only: bool,
) -> Result<String, WorkbenchError> {
    let mut turn = capture.turn_prompt()?;
    let context = if answers_only {
        capture.answer_only_context()?
    } else {
        if let Some(skills) = crate::agent::skills::selected_skills_prompt(capture, cancellation)? {
            turn.push_str(&skills);
        }
        capture.additional_context(EditingMeans::UnconfinedCommands, None)?
    };
    if answers_only {
        instructions::record_answer_only_input(capture, &turn, &context)?;
    } else {
        instructions::record_effective_input(capture, &turn, &context)?;
    }
    let mut prompt = String::new();
    if !answers_only
        && capture.instructions_delivery()? == instructions::AgentInstructionsDelivery::Initial
    {
        prompt.push_str(&instructions::instructions_message());
    }
    prompt.push_str(&turn);
    let entries = context
        .as_object()
        .ok_or_else(|| unavailable("The captured agent context is invalid."))?;
    for (name, entry) in entries {
        let kind = entry["kind"]
            .as_str()
            .ok_or_else(|| unavailable("The captured context has no trust classification."))?;
        let value = entry["value"]
            .as_str()
            .ok_or_else(|| unavailable("The captured context has no text."))?;
        prompt.push_str(&format!("\n\n<{name} kind=\"{kind}\">\n{value}\n</{name}>"));
    }
    Ok(prompt)
}

/// A single pending provider request, retained until the person's durable answer is sent.
struct OpenApproval {
    rpc_id: Value,
    request_id: String,
    allow_option: String,
    deny_option: Option<String>,
}

/// The message steered into the running turn that is not decided yet. The durable
/// `agent_steering` rows stay the source of truth; this tracks only what this process was sent.
#[derive(Default)]
struct Steering {
    /// The session takes messages during its turn and its live turn is registered.
    enabled: bool,
    pull: steering::Pull,
    /// The steer prompt awaiting its response: its RPC id and steering request id.
    sent: Option<(u64, String)>,
}

/// The agent message that text chunks continue until other output follows.
struct OpenMessage {
    /// The message's key in [`Live::text`].
    key: String,
    /// The identity the provider reported for it, when it reports one.
    message_id: Option<String>,
}

/// Turn-local protocol and evidence state. No child or receiver escapes its owning worker.
struct Live {
    client: Client,
    session_id: String,
    prompt_id: u64,
    /// The primary prompt answered `end_turn`; the turn ends once no steer is in flight.
    answered: bool,
    /// The agent reported work on the turn: answer or thinking text, a tool call or usage. A
    /// prompt answered without any (OpenCode ends a prompt it reads as one of its commands so)
    /// never reached the model, so the context is not counted as having received it.
    worked: bool,
    /// The agent's messages of the turn; the last one is the answer (SPEC-034 D5).
    text: TextSegments,
    /// The message text is going to, while no other output followed it.
    message: Option<OpenMessage>,
    /// Messages begun this turn; names the next one.
    messages: u64,
    open: Option<OpenApproval>,
    /// The reasoning step still open. ACP sends no completion for a reasoning part, so it ends
    /// when the stream moves on to other output or the turn ends ([`Self::end_thought`]).
    thought: Option<String>,
    authority: FileAuthority,
    /// The conversation and access of the turn, and whether it answers another person's
    /// request, for [`approvals::automatic_decision`].
    conversation_id: String,
    access: Access,
    another_persons_request: bool,
    phone_origin: bool,
    web: bool,
    last_persisted: Instant,
    steps: work_steps::TurnWorkSteps,
    usage: TurnContextUsage,
    /// In-flight tool authority only (paths and command); source text and results are not kept.
    tools: BTreeMap<String, Value>,
    steering: Steering,
}

impl Live {
    fn name(&self) -> &'static str {
        self.client.provider().display_name()
    }

    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<FinalOutput, WorkbenchError> {
        loop {
            if let Err(error) = stop.check() {
                self.cancel();
                return Err(error);
            }
            while let Ok(command) = commands.try_recv() {
                match command {
                    Command::Answers {
                        request_id,
                        admission_id,
                    } => self.answer(state, run, &request_id, &admission_id)?,
                    Command::Steering => self.steering.pull.wake(),
                }
            }
            self.deliver(state, run, capture)?;
            let frame = match self
                .client
                .process
                .receiver
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(Ok(frame)) => frame,
                Ok(Err(reason)) => return Err(unavailable(&reason)),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if self.client.provider() == ProviderKind::Antigravity {
                        // The prompt was sent. A broken pipe cannot establish whether Google
                        // processed or billed it, even when no text was received.
                        return Err(unavailable(
                            "Antigravity disconnected before it confirmed the answer. You can send another message when ready.",
                        ));
                    }
                    return Err(crate::agent::turn_failure(
                        crate::TurnFailureKind::Transient,
                        &format!(
                            "{} ended before completing the prompt. Its context will not be resumed automatically.",
                            self.name()
                        ),
                    ));
                }
            };
            let response = frame.get("method").is_none();
            if response && frame["id"] == self.prompt_id {
                self.end_turn(frame)?;
                self.answered = true;
            } else if response
                && let Some((rpc, id)) = &self.steering.sent
                && frame["id"] == *rpc
            {
                let id = id.clone();
                self.steering.sent = None;
                self.steered(state, run, &id, frame)?;
            } else {
                match frame["method"].as_str() {
                    Some("session/update") if frame["params"]["sessionId"] == self.session_id => {
                        self.update(state, run, &frame["params"]["update"])?;
                    }
                    Some("session/request_permission") => self.permission(state, run, &frame)?,
                    _ => self.client.reject_request(&frame)?,
                }
            }
            if self.answered && self.steering.sent.is_none() {
                if self.open.is_some() {
                    return Err(unavailable(&format!(
                        "{} completed with an unanswered approval.",
                        self.name()
                    )));
                }
                if !self.worked && self.text.answer().is_empty() {
                    return Err(crate::agent::no_output(self.name()));
                }
                let writer = state.writer()?;
                continuity::acknowledged(&writer.store.connection, run, capture)?;
                return FinalOutput::parse(self.text.answer());
            }
            self.steps.flush_due(state, &run.run_id)?;
            self.usage.flush_due(state, &run.run_id);
            if self.last_persisted.elapsed() >= Duration::from_millis(250) {
                run.provisional_text = preview_text(self.text.answer()).to_owned();
                run.provisional_step = self.text.answer_step();
                persist(state, run)?;
                self.last_persisted = Instant::now();
            }
        }
    }

    /// Requires a prompt response to report a completed agent loop. An error response is a
    /// provider-setup failure when it is ACP's `auth_required`, else a passing failure of the turn
    /// (an overloaded or rate-limited backend reports one).
    fn end_turn(&self, frame: Value) -> Result<(), WorkbenchError> {
        if frame.get("error").is_some() {
            if let Some(failure) = client::sign_in_required(self.client.provider(), &frame) {
                return Err(failure);
            }
            // Provider error details may include source, credentials or tool output.
            return Err(crate::agent::turn_failure(
                crate::TurnFailureKind::Transient,
                &format!(
                    "{} reported an error for the turn; its model backend may be busy or limited.",
                    self.name()
                ),
            ));
        }
        let result = client::response(self.client.provider(), frame)?;
        if result["stopReason"] != "end_turn" {
            return Err(unavailable(&format!(
                "{} did not complete the turn (cancelled, refused or limited).",
                self.name()
            )));
        }
        Ok(())
    }

    /// The response to the steer prompt `id`: an error response means the agent did not take
    /// the message (`Rejected`); `end_turn` is its delivery evidence (`Delivered`). Any other
    /// outcome ends the turn and leaves the request `Sending` for the terminal save
    /// (`Uncertain`): the message may be in the session's history.
    fn steered(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        id: &str,
        frame: Value,
    ) -> Result<(), WorkbenchError> {
        if frame.get("error").is_some() {
            return steering::settle(
                state,
                &run.run_id,
                id,
                AgentSteeringStatus::Rejected,
                Some(steering::RETURNED),
            );
        }
        self.end_turn(frame)?;
        steering::settle(state, &run.run_id, id, AgentSteeringStatus::Delivered, None)
    }

    /// Claims one queued steering request (after a wake-up, or at the re-check) and sends it as
    /// another prompt on the session. Nothing is claimed while a steer is in flight, while the
    /// turn waits for an answer (other than an approval its provider takes prompts during), or
    /// after the primary prompt answered. A message that could not
    /// be written is `Uncertain`: part of it may have reached the agent.
    fn deliver(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
    ) -> Result<(), WorkbenchError> {
        // An open approval does not hold a steer back when the provider takes prompts then.
        let awaiting_approval =
            self.open.is_some() && steering::awaits_approval_taking_messages(run);
        if !self.steering.enabled
            || self.answered
            || self.steering.sent.is_some()
            || !(run.status == AgentRunStatus::Running || awaiting_approval)
        {
            return Ok(());
        }
        // Further queued requests are claimed one at a time, after this one's response.
        let delivery = match self.steering.pull.next(
            state,
            &run.run_id,
            self.client.provider(),
            &self.session_id,
            &run.run_id,
        )? {
            None => return Ok(()),
            Some(steering::Pulled::Refused { request_id, reason }) => {
                return steering::settle(
                    state,
                    &run.run_id,
                    &request_id,
                    AgentSteeringStatus::Rejected,
                    Some(&reason),
                );
            }
            Some(steering::Pulled::Send(delivery)) => delivery,
        };
        let id = delivery.receipt.request_id;
        let blocks = (|| {
            let files = crate::agent::capture::attachments::prepare_steering(
                state.directory(),
                &capture.directory.join("steering").join(&id),
                &delivery.body,
                &delivery.attachments,
            )?;
            prompt_blocks(
                &files.text,
                &files.images,
                self.client.images(),
                self.client.provider(),
            )
        })();
        let blocks = match blocks {
            Ok(blocks) => blocks,
            Err(error) => {
                return steering::settle(
                    state,
                    &run.run_id,
                    &id,
                    AgentSteeringStatus::Rejected,
                    Some(&error.to_string()),
                );
            }
        };
        let sent = self.client.send(
            "session/prompt",
            json!({"sessionId":self.session_id,"prompt":blocks}),
            &Cancellation::new(),
        );
        match sent {
            Ok(rpc) => self.steering.sent = Some((rpc, id)),
            Err(error) => {
                let detail = format!(
                    "{} may not have received this message ({error}). It will not be resent.",
                    self.name()
                );
                steering::settle(
                    state,
                    &run.run_id,
                    &id,
                    AgentSteeringStatus::Uncertain,
                    Some(&detail),
                )?;
            }
        }
        Ok(())
    }

    fn update(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        update: &Value,
    ) -> Result<(), WorkbenchError> {
        let provider = self.client.provider();
        let name = provider.display_name();
        if matches!(
            update["sessionUpdate"].as_str(),
            Some(
                "agent_thought_chunk"
                    | "agent_message_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "usage_update"
                    | "plan"
            )
        ) {
            self.worked = true;
        }
        // The agent moved on from its reasoning to other output. Usage and session metadata
        // say nothing about where the reasoning stands, so they leave it open.
        if matches!(
            update["sessionUpdate"].as_str(),
            Some(
                "agent_message_chunk"
                    | "user_message_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "plan"
            )
        ) {
            self.end_thought(state, run)?;
        }
        // ACP reports no message boundaries either: a message ends when other output follows it,
        // so the next text is a new message (SPEC-034 D5).
        if matches!(
            update["sessionUpdate"].as_str(),
            Some(
                "agent_thought_chunk"
                    | "user_message_chunk"
                    | "tool_call"
                    | "tool_call_update"
                    | "plan"
            )
        ) {
            self.message = None;
        }
        match update["sessionUpdate"].as_str() {
            Some("agent_thought_chunk") if update["content"]["type"] == "text" => {
                let text = update["content"]["text"].as_str().ok_or_else(|| {
                    unavailable(&format!("{name} returned a thinking chunk without text."))
                })?;
                // OpenCode reports the reasoning part identity as an extension. Older ACP
                // senders omit it, in which case the turn has one combined thinking step.
                let part = match update.get("messageId") {
                    Some(_) => client::required_text(provider, update, "messageId")?,
                    None => "turn",
                };
                let id = format!("{}-thought-{part}", provider.id());
                if self.thought.as_ref().is_some_and(|open| *open != id) {
                    self.end_thought(state, run)?;
                }
                self.steps.record(
                    state,
                    &run.run_id,
                    vec![StepUpdate {
                        id: id.clone(),
                        kind: RunWorkStepKind::ReasoningSummary,
                        label: "Reasoning summary".into(),
                        detail: Some(work_steps::bounded(text, work_steps::DETAIL_LIMIT)),
                        started: true,
                        ended: false,
                        append_detail: true,
                        subagents: None,
                        parent: None,
                        edits: FileEdits::None,
                    }],
                )?;
                self.thought = Some(id);
            }
            Some("agent_message_chunk") => {
                if update["content"]["type"] != "text" {
                    return Err(unavailable(&format!(
                        "{name} returned an unsupported answer content type."
                    )));
                }
                let text = update["content"]["text"].as_str().ok_or_else(|| {
                    unavailable(&format!("{name} returned a text chunk without text."))
                })?;
                // OpenCode names the message as an extension; a different one is a new message.
                let message_id = match update.get("messageId") {
                    Some(_) => Some(client::required_text(provider, update, "messageId")?),
                    None => None,
                };
                let key = match &self.message {
                    Some(open)
                        if message_id.is_none() || open.message_id.as_deref() == message_id =>
                    {
                        open.key.clone()
                    }
                    _ => {
                        self.messages += 1;
                        let key = self.messages.to_string();
                        self.message = Some(OpenMessage {
                            key: key.clone(),
                            message_id: message_id.map(str::to_owned),
                        });
                        key
                    }
                };
                let commentary = self.text.append(&key, text, self.steps.len())?;
                self.steps.insert(state, &run.run_id, commentary)?;
            }
            Some("tool_call" | "tool_call_update") => {
                let id = client::required_text(provider, update, "toolCallId")?;
                // OpenCode names MCP tools `<server>_<tool>` in the call's title. Later updates
                // may omit the title or supply the tool's arguments.
                use crate::agent::observations;
                let named_visual = update["title"].as_str().and_then(observations::Tool::acp);
                let visual = named_visual.or_else(|| {
                    self.tools
                        .get(id)
                        .and_then(|known| known["visual_tool"].as_str())
                        .and_then(observations::Tool::acp)
                });
                let edits = file_edits(update, self.tools.get(id));
                if matches!(update["status"].as_str(), Some("completed" | "failed")) {
                    self.tools.remove(id);
                } else {
                    if self.tools.len() >= 64 && !self.tools.contains_key(id) {
                        return Err(unavailable(&format!(
                            "{name} reported more than 64 simultaneous tool calls."
                        )));
                    }
                    let known = self.tools.entry(id.into()).or_insert_with(|| json!({}));
                    if let Some(visual) = visual {
                        known["visual_tool"] = json!(visual.acp_name());
                    }
                    for key in ["kind", "locations"] {
                        if let Some(value) = update.get(key) {
                            known[key] = value.clone();
                        }
                    }
                    if let Some(input) = update["rawInput"].as_object() {
                        let mut authority = serde_json::Map::new();
                        for key in [
                            "command",
                            "cmd",
                            "cwd",
                            "workdir",
                            "parentDir",
                            "directories",
                            "query",
                            "url",
                            "screen",
                            "snapshot_id",
                        ] {
                            if let Some(value) = input.get(key) {
                                authority.insert(key.into(), value.clone());
                            }
                        }
                        known["rawInput"] = Value::Object(authority);
                    }
                    if serde_json::to_vec(known)?.len() > 64 * 1024 {
                        return Err(unavailable(&format!(
                            "{name}'s tool authority metadata exceeded 64 KiB."
                        )));
                    }
                }
                let label = match visual {
                    Some(tool) if named_visual.is_some() || update.get("rawInput").is_some() => {
                        tool.label(&update["rawInput"])
                    }
                    Some(_) => "",
                    None => update["title"].as_str().unwrap_or_default(),
                };
                let kind = match update["kind"].as_str() {
                    _ if visual.is_some() => RunWorkStepKind::ViewedImage,
                    Some("read") => RunWorkStepKind::FileRead,
                    Some("edit" | "delete" | "move") => RunWorkStepKind::FileEdit,
                    Some("search") => RunWorkStepKind::Search,
                    Some("execute") => RunWorkStepKind::Command,
                    Some("fetch") => RunWorkStepKind::WebFetch,
                    _ => RunWorkStepKind::ToolCall,
                };
                self.steps.record(
                    state,
                    &run.run_id,
                    vec![StepUpdate {
                        id: id.into(),
                        kind,
                        label: label.into(),
                        detail: visual.map(|visual| {
                            let receipt = (update["status"] == "completed"
                                && update["rawOutput"]["isError"] != true)
                                .then(|| {
                                    visual
                                        .receipt(&update["rawOutput"])
                                        .or_else(|| visual.receipt(&update["content"]))
                                })
                                .flatten();
                            receipt.unwrap_or_else(|| observations::PENDING.into())
                        }),
                        started: update["status"] == "in_progress",
                        ended: matches!(update["status"].as_str(), Some("completed" | "failed")),
                        append_detail: false,
                        subagents: None,
                        parent: None,
                        edits,
                    }],
                )?;
            }
            Some("usage_update") => {
                if let Some(report) = usage(update) {
                    self.usage.record(run, report);
                }
            }
            // Tool contents and unsupported optional notifications are not retained as evidence.
            _ => {}
        }
        Ok(())
    }

    /// Ends the open reasoning step, if any. ACP reports no reasoning-part completion, so the
    /// order of the stream decides it: a part ends when other output follows or the turn ends.
    fn end_thought(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
    ) -> Result<(), WorkbenchError> {
        let Some(id) = self.thought.take() else {
            return Ok(());
        };
        self.steps.record(
            state,
            &run.run_id,
            vec![StepUpdate {
                id,
                kind: RunWorkStepKind::ReasoningSummary,
                label: "Reasoning summary".into(),
                detail: None,
                started: true,
                ended: true,
                append_detail: true,
                subagents: None,
                parent: None,
                edits: FileEdits::None,
            }],
        )
    }

    /// Routes one permission request: file tools are checked by the turn's [`FileAuthority`]
    /// (an edit outside the turn's folders asks the person, [`Self::hold_approval`]), web tools
    /// by the Web access switch, and commands follow the turn's access
    /// ([`Self::command_approval`]). A refused request (a file or web request, or one of a kind
    /// it does not know) selects the agent's reject option, so the agent sees a rejection rather
    /// than a cancelled request; ACP's permission response carries no reason. A request of a
    /// foreign session, one without an allow option or a second request while one waits for the
    /// person is cancelled.
    fn permission(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        frame: &Value,
    ) -> Result<(), WorkbenchError> {
        let id = frame.get("id").ok_or_else(|| {
            unavailable(&format!(
                "{} sent an approval without an RPC id.",
                self.name()
            ))
        })?;
        let params = &frame["params"];
        if self.client.provider() == ProviderKind::Antigravity {
            // This session has no tool authority, even if its process asks for an approval.
            return self.reply(id, None);
        }
        if params["sessionId"] != self.session_id {
            return self.reply(id, None);
        }
        // A request that arrives while one waits for the person is refused.
        if self.open.is_some() {
            return self.reply(id, None);
        }
        let authority = &self.authority;
        let call = permission_call(self.client.provider(), &params["toolCall"], &self.tools)?;
        let Some(allow) = option_id(params, "allow_once") else {
            return self.reply(id, None);
        };
        let input = &call["rawInput"];
        let permitted = match call["kind"].as_str() {
            Some("execute") => {
                let deny = option_id(params, "reject_once");
                return self.command_approval(state, run, id, &call, allow, deny);
            }
            Some("read" | "search") => authority.allows(&call, false),
            Some("other")
                if input.get("parentDir").is_some() || input.get("directories").is_some() =>
            {
                authority.allows(&call, false)
            }
            Some("edit") => match authority.decide(&call, true) {
                FileDecision::Allow => true,
                FileDecision::Deny => false,
                FileDecision::Ask => {
                    let deny = option_id(params, "reject_once");
                    let approval = AgentApprovalRequest {
                        kind: AgentApprovalKind::FileChange,
                        command: None,
                        tool: Some(format!("{} edit", self.name())),
                        input: None,
                        cwd: None,
                        paths: locations(&call),
                        network_host: None,
                        reason: Some(
                            "This file is outside the folders the agent may change.".into(),
                        ),
                    };
                    return self.hold_approval(state, run, id, approval, false, allow, deny);
                }
            },
            Some("fetch") => self.web,
            Some("other") if input.get("query").is_some() => self.web,
            _ => false,
        };
        if permitted {
            self.reply(id, Some(allow))
        } else {
            self.reply(id, option_id(params, "reject_once"))
        }
    }

    /// A shell command is allowed at once under full access, or while the discussion allows its
    /// commands (read when the request arrives: ACP agents run commands without a sandbox);
    /// otherwise it asks the person ([`Self::hold_approval`]). A request without a command is
    /// cancelled.
    fn command_approval(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        id: &Value,
        call: &Value,
        allow: &str,
        deny: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        let command = call["rawInput"]["command"]
            .as_str()
            .or_else(|| call["rawInput"]["cmd"].as_str());
        let Some(command) = command.filter(|command| !command.trim().is_empty()) else {
            return self.reply(id, None);
        };
        let provider = self.client.provider();
        match approvals::automatic_decision(
            &*state.reads()?,
            &self.conversation_id,
            self.access,
            self.another_persons_request,
            self.phone_origin,
            true,
        )? {
            Some(approvals::ApprovalDecision::Allow) => return self.reply(id, Some(allow)),
            Some(approvals::ApprovalDecision::Deny) => return self.reply(id, deny),
            None => {}
        }
        let approval = AgentApprovalRequest {
            kind:AgentApprovalKind::Command, command:Some(command.into()), tool:Some(format!("{} command", provider.display_name())), input:None,
            cwd:call["rawInput"]["cwd"].as_str().or_else(|| call["rawInput"]["workdir"].as_str()).map(str::to_owned),
            paths:Vec::new(), network_host:None, reason:Some("This command runs without an OS sandbox and can access files and the network with your permissions.".into()),
        };
        self.hold_approval(state, run, id, approval, true, allow, deny)
    }

    /// Holds `approval` as the run's question until the admitted answer ([`Self::answer`]);
    /// `for_discussion` offers "Allow for this discussion".
    #[allow(clippy::too_many_arguments)]
    fn hold_approval(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        id: &Value,
        approval: AgentApprovalRequest,
        for_discussion: bool,
        allow: &str,
        deny: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        let request_id = format!("{}-{}", self.client.provider().id(), uuid::Uuid::new_v4());
        run.question_request = Some(approvals::question_request(
            request_id.clone(),
            approval,
            self.another_persons_request,
            self.phone_origin,
            for_discussion,
        ));
        run.status = AgentRunStatus::WaitingForAnswers;
        {
            let writer = state.writer()?;
            let tx = writer.store.connection.unchecked_transaction()?;
            questions::record(&tx, run)?;
            persistence::save(&tx, run)?;
            tx.commit()?;
            persistence::publish_run(&writer, &run.run_id)?;
        }
        self.open = Some(OpenApproval {
            rpc_id: id.clone(),
            request_id,
            allow_option: allow.into(),
            deny_option: deny.map(str::to_owned),
        });
        Ok(())
    }

    fn answer(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
        admission_id: &str,
    ) -> Result<(), WorkbenchError> {
        let Some(open) = self
            .open
            .as_ref()
            .filter(|open| open.request_id == request_id)
        else {
            return Ok(());
        };
        let decision = {
            // The writer, not a read connection: the answer is sent to this worker before its
            // admission commits, and the writer waits for that commit.
            let guard = state.writer()?;
            let connection = &guard.store.connection;
            let Some(answers) =
                questions::admitted_answers(connection, &run.run_id, request_id, admission_id)?
            else {
                return Ok(());
            };
            questions::validate_answers(connection, run, request_id, &answers)?;
            approvals::decision(&answers)?
        };
        let rpc_id = open.rpc_id.clone();
        let option = if decision == approvals::ApprovalDecision::Allow {
            Some(open.allow_option.clone())
        } else {
            open.deny_option.clone()
        };
        self.reply(&rpc_id, option.as_deref())?;
        self.open = None;
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        let writer = state.writer()?;
        let tx = writer.store.connection.unchecked_transaction()?;
        questions::resolve(&tx, &run.run_id, request_id)?;
        // ACP has no acknowledgement of a permission reply. Delivery stays unconfirmed.
        persistence::save(&tx, run)?;
        tx.commit()?;
        persistence::publish_run(&writer, &run.run_id)
    }

    fn reply(&mut self, id: &Value, allow: Option<&str>) -> Result<(), WorkbenchError> {
        let outcome = match allow {
            Some(option) => json!({"outcome":"selected","optionId":option}),
            None => json!({"outcome":"cancelled"}),
        };
        self.client.process.send(
            &json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}),
            &Cancellation::new(),
        )
    }

    /// Denies the open approval, cancels the session and waits briefly for the primary prompt's
    /// response before reaping the child. A steer in flight stays `Sending`; the terminal save
    /// makes it `Uncertain`.
    fn cancel(&mut self) {
        if let Some(open) = self.open.take() {
            let _ = self.reply(&open.rpc_id, None);
        }
        let _ = self.client.process.send(&json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.session_id}}), &Cancellation::new());
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self
                .client
                .process
                .receiver
                .recv_timeout(Duration::from_millis(50))
            {
                Ok(Ok(frame)) if frame["id"] == self.prompt_id && frame.get("method").is_none() => {
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        self.client.process.terminate();
    }
}

/// The files a tool `update` writes. Its kind may have been reported only by an earlier update of
/// the call (`known`); its title is a label, never a path.
fn file_edits(update: &Value, known: Option<&Value>) -> FileEdits {
    let kind = update["kind"]
        .as_str()
        .or_else(|| known.and_then(|known| known["kind"].as_str()));
    if !matches!(kind, Some("edit" | "delete" | "move")) {
        return FileEdits::None;
    }
    if update["status"] == "failed" {
        return FileEdits::NotWritten;
    }
    let listed = |value: &'_ Value| value.as_array().cloned().unwrap_or_default();
    let locations = listed(&update["locations"]);
    let mut diffs = listed(&update["content"]);
    diffs.retain(|content| content["type"] == "diff");
    let input = &update["rawInput"];
    FileEdits::paths(
        locations
            .iter()
            .chain(&diffs)
            .filter_map(|entry| entry["path"].as_str())
            .chain(
                ["filePath", "filepath"]
                    .iter()
                    .filter_map(|key| input[*key].as_str()),
            ),
    )
}

/// The id of the permission request's first option of `kind` (`allow_once`, `reject_once`); an
/// empty or oversized id is no option.
fn option_id<'a>(params: &'a Value, kind: &str) -> Option<&'a str> {
    params["options"]
        .as_array()?
        .iter()
        .find(|option| option["kind"] == kind)?["optionId"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)
}

/// The paths a permission call names, for an approval card.
fn locations(call: &Value) -> Vec<String> {
    call["locations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|location| location["path"].as_str().map(str::to_owned))
        .collect()
}

/// ACP permission metadata may omit read/search paths and shell input. Its toolCallId joins it
/// to the preceding tool update, which reports those arguments. Combine both sets of locations
/// so neither a permission's rename destination nor a tool's original path can be omitted.
/// External-directory prerequisites reuse the invoking tool's ID but have their own kind and
/// authority: validating a directory never grants the associated command or edit permission.
fn permission_call(
    provider: ProviderKind,
    call: &Value,
    tools: &BTreeMap<String, Value>,
) -> Result<Value, WorkbenchError> {
    let name = provider.display_name();
    let input = &call["rawInput"];
    if call["kind"] == "other"
        && (input.get("parentDir").is_some() || input.get("directories").is_some())
    {
        let mut directory = call.clone();
        let mut locations = match call.get("locations") {
            Some(Value::Array(locations)) => locations.clone(),
            None => Vec::new(),
            _ => {
                return Err(unavailable(&format!(
                    "{name} sent invalid directory locations."
                )));
            }
        };
        let invalid = || unavailable(&format!("{name} sent an invalid directory target."));
        // Include the raw targets too; an incomplete locations list must not hide a target.
        for key in ["filePath", "filepath", "parentDir"] {
            if let Some(path) = input.get(key) {
                let path = path.as_str().ok_or_else(invalid)?;
                locations.push(json!({"path":path}));
            }
        }
        if let Some(directories) = input.get("directories") {
            for path in directories
                .as_array()
                .ok_or_else(|| unavailable(&format!("{name} sent invalid directory targets.")))?
            {
                let path = path.as_str().ok_or_else(invalid)?;
                locations.push(json!({"path":path}));
            }
        }
        directory["locations"] = json!(locations);
        return Ok(directory);
    }
    let Some(known) = call["toolCallId"].as_str().and_then(|id| tools.get(id)) else {
        return Ok(call.clone());
    };
    if call.get("kind").is_some() && known.get("kind").is_some() && call["kind"] != known["kind"] {
        return Err(unavailable(&format!(
            "{name}'s permission does not match its reported tool."
        )));
    }
    let mut combined = known.clone();
    let mut locations = known["locations"].as_array().cloned().unwrap_or_default();
    if let Some(requested) = call["locations"].as_array() {
        locations.extend(requested.iter().cloned());
    }
    combined["locations"] = json!(locations);
    if let Some(input) = call["rawInput"].as_object() {
        if !combined["rawInput"].is_object() {
            combined["rawInput"] = json!({});
        }
        for (key, value) in input {
            if let Some(previous) = combined["rawInput"].get(key)
                && previous != value
            {
                return Err(unavailable(&format!(
                    "{name}'s permission input differs from its reported tool."
                )));
            }
            combined["rawInput"][key] = value.clone();
        }
    }
    Ok(combined)
}

/// The containment record for unconfined commands and file tools checked by PeerSpec. Full access
/// does not confine file tools either. The Web access switch affects the web tools only.
pub(in crate::agent) fn matrix(
    provider: ProviderKind,
    policy: &ContainmentPolicy,
    access: Access,
    web: bool,
) -> RunContainment {
    let mut properties = Vec::new();
    for property in policy.properties() {
        properties.push(PropertyRecord {
            tool_class: ToolClass::ShellCommands,
            property,
            enforcement: Enforcement::NotSandboxed,
            residual_risk: None,
            probed: false,
        });
        properties.push(PropertyRecord {
            tool_class: ToolClass::FileTools,
            property,
            enforcement: if access.is_full() {
                Enforcement::NotSandboxed
            } else {
                Enforcement::Unverified
            },
            residual_risk: None,
            probed: false,
        });
    }
    RunContainment::new(
        provider,
        policy,
        properties,
        vec![
            IntegrationRecord::new(Integration::McpServers, IntegrationState::Disabled),
            IntegrationRecord::new(Integration::Plugins, IntegrationState::Disabled),
            IntegrationRecord::new(
                Integration::WebSearch,
                if web {
                    IntegrationState::Enabled
                } else {
                    IntegrationState::Disabled
                },
            ),
        ],
        true,
    )
}

/// ACP reports its current context footprint and cumulative session cost, never remaining
/// account credits. Invalid or missing figures are not converted to zero.
fn usage(update: &Value) -> Option<UsageReport> {
    let mut report = UsageReport::new(
        update["used"].as_u64()?,
        update["size"].as_u64(),
        false,
        TokenCounts::default(),
        None,
    );
    if let Some(amount) = update["cost"]["amount"].as_number()
        && amount.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
        && let Some(currency) = update["cost"]["currency"]
            .as_str()
            .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase()))
    {
        report.session_cost = Some(SessionCost {
            amount: amount.to_string(),
            currency: currency.into(),
        });
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROVIDER: ProviderKind = ProviderKind::OpenCode;

    #[test]
    fn permission_correlation_keeps_all_paths_and_refuses_changed_commands() {
        let tools = BTreeMap::from([(
            "tool".into(),
            json!({"kind":"execute","locations":[{"path":"/workspace"}],"rawInput":{"command":"git status"}}),
        )]);
        let call = permission_call(PROVIDER, &json!({"toolCallId":"tool","kind":"execute","locations":[{"path":"/other"}],"rawInput":{}}), &tools).unwrap();
        assert_eq!(call["rawInput"]["command"], "git status");
        assert_eq!(call["locations"].as_array().unwrap().len(), 2);
        assert!(permission_call(PROVIDER, &json!({"toolCallId":"tool","kind":"execute","rawInput":{"command":"rm -rf /workspace"}}), &tools).is_err());
        assert!(
            permission_call(
                PROVIDER,
                &json!({"toolCallId":"tool","kind":"edit"}),
                &tools
            )
            .is_err()
        );
    }

    #[test]
    fn directory_prerequisite_checks_every_target_without_granting_its_command() {
        let root =
            std::env::temp_dir().join(format!("peer-acp-directory-{}", uuid::Uuid::new_v4()));
        let allowed = root.join("allowed");
        let outside = root.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        // Reads go anywhere but the denied paths: the denied folder stands for one outside.
        let authority = FileAuthority::new(
            vec![allowed.clone()],
            Vec::new(),
            &ContainmentPolicy {
                denied_reads: vec![outside.clone()],
            },
            Access::ASK,
        );
        let tools = BTreeMap::from([(
            "shell".into(),
            json!({"kind":"execute","rawInput":{"command":"pwd"}}),
        )]);
        let mut request = json!({"toolCallId":"shell","kind":"other","locations":[{"path":allowed}],"rawInput":{"parentDir":allowed}});
        let directory = permission_call(PROVIDER, &request, &tools).unwrap();
        assert_eq!(directory["kind"], "other");
        assert!(directory["rawInput"].get("command").is_none());
        assert!(authority.allows(&directory, false));
        request["rawInput"]["directories"] = json!([outside]);
        let directory = permission_call(PROVIDER, &request, &tools).unwrap();
        assert!(
            !authority.allows(&directory, false),
            "unreported raw targets must not escape validation"
        );
        request["rawInput"]["directories"] = json!([42]);
        assert!(permission_call(PROVIDER, &request, &tools).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn usage_preserves_zero_cost_and_never_invents_missing_or_invalid_cost() {
        let report =
            usage(&json!({"used":42,"size":1000,"cost":{"amount":0,"currency":"USD"}})).unwrap();
        assert_eq!(report.session_cost.unwrap().amount, "0");
        for cost in [
            Value::Null,
            json!({"amount":-1,"currency":"USD"}),
            json!({"amount":"unknown","currency":"USD"}),
        ] {
            assert!(
                usage(&json!({"used":42,"size":1000,"cost":cost}))
                    .unwrap()
                    .session_cost
                    .is_none()
            );
        }
        assert!(usage(&json!({"size":1000})).is_none());
    }

    #[test]
    fn an_edit_reports_its_paths_and_never_its_title() {
        let known = json!({"kind":"edit"});
        let update = json!({"title":"Edit notes","status":"in_progress",
            "locations":[{"path":"/spec/a.md"}],
            "content":[{"type":"diff","path":"/spec/b.md"},{"type":"content","path":"/no"}],
            "rawInput":{"filePath":"c.md"}});
        assert_eq!(
            file_edits(&update, Some(&known)),
            FileEdits::paths(["/spec/a.md", "/spec/b.md", "c.md"])
        );
        assert_eq!(file_edits(&update, None), FileEdits::None);
        assert_eq!(
            file_edits(&json!({"kind":"delete","status":"failed"}), None),
            FileEdits::NotWritten
        );
    }
}

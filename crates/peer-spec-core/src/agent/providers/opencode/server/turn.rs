//! One admitted OpenCode 2.x turn over the shared server (see the parent module).
//!
//! Setup subscribes to the event stream first (events are live only), then opens or resumes
//! the context's session with the `peer-spec` agent, the chosen model and reasoning variant and
//! PeerSpec's permission rules, refuses a session whose project has saved ("always") approvals,
//! sets the commands' environment (the turn's scratch as their temporary folder) and sends the
//! prompt under a PeerSpec message ID. A durable fence precedes the prompt; only the session's
//! idle return after the delivered prompt clears it.
//!
//! The turn follows its session and the child sessions created under it: streamed text and
//! reasoning, tool steps, usage and cost (`session.usage.updated` is the session's cumulative
//! cost in USD), permission requests ([`super::permissions`]) and question forms. Requests that
//! need the person wait in arrival order; one at a time is the run's open request. A refusal is
//! sent with a reason, so the model continues without the tool (OpenCode then refuses every other
//! pending request of that session, which arrives as `permission.replied` and closes them here).
//!
//! Steer now (SPEC-016 DD-13a): a claimed request is sent as another prompt with delivery
//! `steer`; OpenCode records it in the session's inbox and takes it into the running agent loop
//! at its next step. `session.inbox.delivered` for its message is the delivery evidence, so it
//! settles `Delivered` as soon as OpenCode records the message, not when the loop ends. A refused
//! prompt settles `Rejected` (it returns to the list); a send that may have reached OpenCode
//! settles `Uncertain`. A steer still undelivered when the turn stops stays `Sending`, which the
//! terminal save makes `Uncertain`. The turn completes when the prompt and every steer were
//! delivered and the session's execution ended after the last of them.
//!
//! Stop interrupts the child sessions and the session (OpenCode also interrupts a running
//! subagent with its parent), refuses the open requests and waits briefly for the interruption;
//! the shared server keeps running. A turn that fails for any other reason after its prompt was
//! sent does the same unless the session's execution has already ended, so no failed turn leaves
//! its session generating on the shared server. Each of these requests is bounded by the short
//! stop timeout and all of them by [`STOP_LIMIT`].
use super::catalog::CatalogModel;
use super::http::{EventStream, Http, Method, Reply, SILENCE_LIMIT, StreamItem};
use super::permissions::{self, Decision};
use super::{Lease, launch};
use crate::agent::providers::acp::file_authority::FileAuthority;
use crate::agent::providers::acp::turn::{matrix, prompt};
use crate::agent::{
    Access, AgentAnswer, AgentAnswerDelivery, AgentApprovalKind, AgentApprovalRequest,
    AgentConfiguration, AgentQuestion, AgentQuestionOption, AgentQuestionRequest, AgentRun,
    AgentRunStatus, AgentSteeringStatus, Capability, InputSupport, ProviderKind, approvals,
    capture::{Capture, SessionPlace},
    choice, continuity, images_unreadable,
    output::{
        FinalOutput,
        preview::text as preview_text,
        segments::{TextSegments, commentary_step},
    },
    persistence,
    policy::ContainmentPolicy,
    questions,
    runner::{Command, persist},
    steering,
    stop::StopCheckpoint,
    unavailable,
    usage::{SessionCost, TokenCounts, TurnContextUsage, UsageReport},
    work_steps::{self, FileEdits, RunSubagentStatus, RunWorkStepKind, StepUpdate},
};
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const PROVIDER: ProviderKind = ProviderKind::OpenCode;
/// Longest wait for the event stream's first event.
const CONNECT_LIMIT: Duration = Duration::from_secs(10);
/// Longest wait for the interruption after Stop.
const INTERRUPT_GRACE: Duration = Duration::from_secs(2);
/// Longest time Stop spends refusing requests and interrupting child sessions; the session's
/// own interrupt is always sent.
const STOP_LIMIT: Duration = Duration::from_secs(5);
/// The most tool calls whose input is kept for their permission requests.
const TOOL_LIMIT: usize = 64;
/// The most requests waiting for the person behind the open one.
const WAITING_LIMIT: usize = 32;
/// The reason OpenCode passes to the model when the person denies a request.
const DENIED: &str = "The person denied this request. Continue without it.";
/// The reason for a form PeerSpec cannot show.
const UNSHOWN_FORM: &str = "PeerSpec cannot show this form. Continue without the answer.";
/// The reason for requests of a turn that only reads.
const READS_ONLY: &str = "This turn only reads, and nobody answers during it. Continue without it.";
/// The reason for requests refused because the turn stopped.
const STOPPED: &str = "The person stopped the turn.";

/// What the caller resolved for this turn: the server lease, the offered models and the switch.
pub(in crate::agent) struct Agent {
    pub lease: Lease,
    pub models: Vec<CatalogModel>,
    pub web: bool,
}

/// Runs Ask and Request edit on the OpenCode server.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
    agent: Agent,
) -> Result<FinalOutput, WorkbenchError> {
    let Agent { lease, models, web } = agent;
    let offered: Vec<_> = models.iter().map(|entry| entry.model.clone()).collect();
    let configuration = choice::with_offered_effort(configuration.clone(), &offered)?;
    let model = models
        .iter()
        .find(|entry| entry.model.id == configuration.model.model_id)
        .ok_or_else(|| {
            unavailable("OpenCode no longer offers the selected model. Check its models again. No prompt was sent.")
        })?
        .clone();
    let policy = {
        let reads = state.reads()?;
        ContainmentPolicy::for_version(
            continuity::policy_version(&reads, &run.context_id)?,
            state.directory(),
        )?
    };
    let boundary = boundary(&policy, &capture.place());
    let continuation =
        continuity::load(&*state.reads()?, run)?.for_extension_boundary(&boundary)?;
    let server = lease.server.clone();
    let http = server.http();
    let events = http.events()?;
    await_connected(&events, stop)?;
    let model_ref = model_reference(&model, &configuration.reasoning_effort);
    let rules = launch::rules();
    let session = match &continuation.thread_id {
        Some(id) => {
            // A refusal marks the run, and the next turn starts a new context like any other
            // unusable context.
            let session = resume_session(&http, id)?;
            for (path, body) in [
                ("agent", json!({"agent":launch::AGENT})),
                ("model", json!({"model":model_ref})),
            ] {
                http.post(
                    &format!("/api/session/{}/{path}", segment(id)?),
                    &body,
                    "the session's setup",
                )?;
            }
            http.request(
                Method::Patch,
                &format!("/api/session/{}", segment(id)?),
                &[],
                Some(&json!({"permissions":rules})),
            )?
            .into_success("the session's permissions")?;
            session["data"].clone()
        }
        None => {
            let created = http.post(
                "/api/session",
                &json!({"agent":launch::AGENT,"model":model_ref,"permissions":rules,
                    "location":{"directory":capture.working_directory()}}),
                "a new session",
            )?;
            let session = created["data"].clone();
            let id = session_id(&session)?;
            let writer = state.writer()?;
            continuity::pending(&writer.store.connection, run)?;
            continuity::bind(&writer.store.connection, run, &id, &boundary)?;
            session
        }
    };
    let session_id = session_id(&session)?;
    if continuation
        .thread_id
        .as_ref()
        .is_some_and(|id| id != &session_id)
    {
        return Err(continuity::refused());
    }
    let project = session["projectID"]
        .as_str()
        .filter(|project| !project.is_empty() && project.len() <= 256)
        .ok_or_else(|| unavailable("OpenCode sent a session without its project."))?;
    let saved = http
        .request(
            Method::Get,
            "/api/permission/saved",
            &[("projectID", project)],
            None,
        )?
        .into_success("its saved approvals read")?;
    if saved["data"]
        .as_array()
        .is_none_or(|saved| !saved.is_empty())
    {
        return Err(unavailable(
            "OpenCode has saved approvals (Always allow) for this project, which would let its tools run without PeerSpec's checks. Remove them in OpenCode, then try again. No prompt was sent.",
        ));
    }
    let environment = json!({"variables":
        launch::session_environment(server.launch_environment(), &capture.scratch)});
    http.request(
        Method::Put,
        &format!("/api/session/{}/environment", segment(&session_id)?),
        &[],
        Some(&environment),
    )?
    .into_success("the session's command environment")?;
    capture.write_turn_context(
        &continuation,
        continuation.thread_id.is_some(),
        web,
        &policy.denied_reads,
    )?;
    let text = prompt(capture, stop.cancellation())?;
    let files = attachments(capture, model.model.image_input)?;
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
            &matrix(PROVIDER, &policy, capture.access, web),
        )?;
        if steering::record_session(&writer.store.connection, run, &[], &session_id, &run.run_id)? {
            crate::agent::publish_follow_ups(&writer, &run.conversation_id)?;
        }
        continuity::pending(&writer.store.connection, run)?;
    }
    let steps = work_steps::begin(state, &run.run_id)?;
    stop.check()?;
    let prompt_id = message_id();
    http.post(
        &format!("/api/session/{}/prompt", segment(&session_id)?),
        &json!({"id":prompt_id,"text":text,"files":files}),
        "the prompt",
    )?;
    let mut live = Live {
        lease,
        events: events.receiver,
        last_item: Instant::now(),
        directory: capture.working_directory().to_owned(),
        session_id: session_id.clone(),
        sessions: BTreeSet::from([session_id]),
        running_children: BTreeSet::new(),
        environment,
        prompt_id,
        prompt_delivered: false,
        worked: false,
        idle: false,
        execution_ended: false,
        stopping: false,
        text: TextSegments::new(PROVIDER),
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
        steps,
        usage: TurnContextUsage::new(),
        reading: Reading {
            window: model.context_window,
            ..Reading::default()
        },
        tools: BTreeMap::new(),
        open: None,
        waiting: VecDeque::new(),
        answered: None,
        steering: Steering {
            enabled: PROVIDER.steer_turn(&[]) == Capability::Available,
            ..Steering::default()
        },
        image_input: model.model.image_input,
    };
    let result = live.drive(state, run, capture, stop, commands);
    // A turn that ends without an answer keeps its last message as the partial answer; the
    // earlier ones are its commentary steps (SPEC-034 D5).
    run.provisional_text = preview_text(live.text.answer()).to_owned();
    run.provisional_step = live.text.answer_step();
    live.steps.flush(state, &run.run_id)?;
    live.usage.flush(state, &run.run_id);
    result
}

/// The session's model reference: OpenCode's backend and model, and the variant unless the
/// level is the no-override `default`.
fn model_reference(model: &CatalogModel, effort: &str) -> Value {
    let mut reference = json!({"providerID":model.provider_id,"id":model.model_id});
    if effort != "default" {
        reference["variant"] = json!(effort);
    }
    reference
}

/// The prompt's image attachments as `data:` URIs; the person's own images the model cannot take
/// refuse the turn (a design request's pictures are then named by path only, SPEC-024 REQ-184.2).
fn attachments(capture: &Capture, support: InputSupport) -> Result<Vec<Value>, WorkbenchError> {
    let images = capture.image_inputs()?;
    image_attachments(&images, support)
}

/// Encodes images identically for ordinary prompts and messages steered into an active session.
fn image_attachments(
    images: &[crate::agent::capture::attachments::ImageInput],
    support: InputSupport,
) -> Result<Vec<Value>, WorkbenchError> {
    if !images.is_empty() && support != InputSupport::Supported {
        return Err(images_unreadable(PROVIDER.display_name()));
    }
    images
        .iter()
        .map(|image| {
            let bytes = std::fs::read(&image.path)?;
            Ok(json!({"uri":format!("data:{};base64,{}", image.media_type, crate::agent::providers::base64::encode(&bytes)),
                "name":image.name}))
        })
        .collect()
}

/// A message ID in OpenCode's ascending form (`msg_` + 12 hex digits of the time in
/// milliseconds times 4096 + 14 random base62 characters), so a PeerSpec message sorts where
/// OpenCode's own would. Message IDs are unique across OpenCode's whole database.
pub(super) fn message_id() -> String {
    const CHARACTERS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 0x1000;
    let value = (millis * 0x1000 + counter) & 0xffff_ffff_ffff;
    let random = uuid::Uuid::new_v4();
    let suffix: String = random.as_bytes()[..14]
        .iter()
        .map(|byte| CHARACTERS[usize::from(*byte) % CHARACTERS.len()] as char)
        .collect();
    format!("msg_{value:012x}{suffix}")
}

/// The boundary an OpenCode context driven over the server keeps: contract 2 (the HTTP driver; a
/// context bound over ACP, contract 1, is not resumed here), its paths and its containment
/// policy. A turn binds it; Compact now (`super::compaction`) requires it.
pub(super) fn boundary(policy: &ContainmentPolicy, place: &SessionPlace<'_>) -> Value {
    let mut boundary = json!({"provider":PROVIDER.id(),"contract":2,"policy_version":policy.version(),
        "working_directory":place.working_directory(),"repository_root":place.repository.root,
        "denied_reads":policy.denied_reads});
    if let Some(project) = place.project_directory {
        boundary["project_write_directory"] = json!(project);
    }
    continuity::mark_access(&mut boundary, place.access);
    boundary
}

/// Waits, at most [`CONNECT_LIMIT`], for `events` to connect: the stream is live only, so nothing
/// is sent before it is.
///
/// Errors: the stream ended or did not connect in time (`Unavailable`), a stop (`Cancelled`).
pub(super) fn await_connected(
    events: &EventStream,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    let deadline = Instant::now() + CONNECT_LIMIT;
    loop {
        stop.check()?;
        match events.receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(StreamItem::Connected)) => return Ok(()),
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(unavailable(
                    "OpenCode's event stream ended before it connected.",
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                return Err(unavailable("OpenCode's event stream did not connect."));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Reads the context's session `id` to resume it. A session the server no longer knows
/// (removed, or OpenCode's data reset) cannot continue ([`continuity::refused`]).
pub(super) fn resume_session(http: &Http, id: &str) -> Result<Value, WorkbenchError> {
    let read = http.request(
        Method::Get,
        &format!("/api/session/{}", segment(id)?),
        &[],
        None,
    )?;
    if read.status == 404 {
        return Err(continuity::refused());
    }
    read.into_success("the session read")
}

/// Asks the server to interrupt session `id`, bounded by the stop timeout. Best effort: a stop
/// does not wait on its answer. Returns whether the server took the request.
pub(super) fn interrupt_session(http: &Http, id: &str) -> bool {
    let Ok(session) = segment(id) else {
        return false;
    };
    http.stop_request(
        Method::Post,
        &format!("/api/session/{session}/interrupt"),
        &[],
        None,
    )
    .is_ok_and(|reply| reply.succeeded())
}

fn session_id(session: &Value) -> Result<String, WorkbenchError> {
    session["id"]
        .as_str()
        .filter(|id| id.starts_with("ses") && id.len() <= 128)
        .map(str::to_owned)
        .ok_or_else(|| unavailable("OpenCode sent a session without a valid ID."))
}

/// An identifier OpenCode chose, as one path segment: letters, digits, `_` and `-` only.
pub(super) fn segment(id: &str) -> Result<&str, WorkbenchError> {
    if !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Ok(id)
    } else {
        Err(unavailable("OpenCode sent an invalid identifier."))
    }
}

/// The figures of the latest usage report.
#[derive(Default)]
struct Reading {
    window: Option<u64>,
    /// The last finished step's tokens: its request's context footprint.
    last: Option<TokenCounts>,
    cumulative: Option<TokenCounts>,
    cost: Option<SessionCost>,
}

/// One request that needs the person.
enum Ask {
    Permission {
        id: String,
        session: String,
        approval: AgentApprovalRequest,
    },
    Form {
        id: String,
        session: String,
        question: AgentQuestionRequest,
        /// Each field's key and whether it takes several values.
        fields: Vec<(String, bool)>,
    },
}

impl Ask {
    fn provider_id(&self) -> &str {
        match self {
            Self::Permission { id, .. } | Self::Form { id, .. } => id,
        }
    }

    fn session(&self) -> &str {
        match self {
            Self::Permission { session, .. } | Self::Form { session, .. } => session,
        }
    }

    /// The run's request ID of this ask.
    fn request_id(&self) -> String {
        format!("{}-{}", PROVIDER.id(), self.provider_id())
    }
}

/// The message steered into the running turn that is not decided yet. The durable
/// `agent_steering` rows stay the source of truth.
#[derive(Default)]
struct Steering {
    enabled: bool,
    pull: steering::Pull,
    /// The steer awaiting its delivery: its OpenCode message ID and steering request ID.
    sent: Option<(String, String)>,
}

/// Turn-local protocol and evidence state. Nothing here outlives the turn but the lease's server.
struct Live {
    lease: Lease,
    events: mpsc::Receiver<Result<StreamItem, String>>,
    last_item: Instant,
    /// The session's directory, which relative paths of its requests are resolved against.
    directory: std::path::PathBuf,
    session_id: String,
    /// The session and every child session it works with during the turn.
    sessions: BTreeSet<String>,
    /// The child sessions whose work has not ended.
    running_children: BTreeSet<String>,
    /// The variables of the session's commands, which its child sessions get too.
    environment: Value,
    prompt_id: String,
    prompt_delivered: bool,
    /// The agent reported work on the turn (text, reasoning, a tool, a step, usage, a request).
    /// A delivered prompt that ends without any never reached the model, so the context is not
    /// counted as having received it.
    worked: bool,
    /// The session's execution ended after the last delivered input.
    idle: bool,
    /// OpenCode ended the session's execution with a failure or an interruption.
    execution_ended: bool,
    /// The turn is stopping ([`Self::cancel`]): its requests are stop-time requests, and it
    /// stops once.
    stopping: bool,
    /// The text parts of the turn's assistant messages, keyed by part; the last one is the answer
    /// and earlier ones become commentary (SPEC-034 D5). A part's ended value replaces its deltas.
    text: TextSegments,
    authority: FileAuthority,
    /// The conversation and access of the turn, and whether it answers another person's
    /// request, for [`approvals::automatic_decision`].
    conversation_id: String,
    access: Access,
    another_persons_request: bool,
    /// Phone-origin turns require an individual computer decision for every approval.
    phone_origin: bool,
    web: bool,
    last_persisted: Instant,
    steps: work_steps::TurnWorkSteps,
    usage: TurnContextUsage,
    reading: Reading,
    /// Tool calls by ID: their name and input, kept until they end.
    tools: BTreeMap<String, (String, Value)>,
    /// The request shown to the person.
    open: Option<Ask>,
    /// Requests waiting behind it, in arrival order.
    waiting: VecDeque<Ask>,
    /// The answered form awaiting OpenCode's confirmation: its form ID and request ID.
    answered: Option<(String, String)>,
    steering: Steering,
    /// The selected model's discovered support, also applied to later steering images.
    image_input: InputSupport,
}

impl Live {
    /// Follows the turn after its prompt was sent. A failure stops the session ([`Self::cancel`])
    /// unless its execution has already ended; the failure stays the turn's result.
    fn drive(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        stop: &StopCheckpoint,
        commands: &mpsc::Receiver<Command>,
    ) -> Result<FinalOutput, WorkbenchError> {
        let result = self.follow(state, run, capture, stop, commands);
        if result.is_err() && !self.execution_over() {
            self.cancel();
        }
        result
    }

    /// Whether the session has nothing left to interrupt: OpenCode ended its execution, or it
    /// went idle after its input.
    fn execution_over(&self) -> bool {
        self.execution_ended || self.idle_after_input()
    }

    /// The session went idle after the prompt and every sent steer.
    fn idle_after_input(&self) -> bool {
        self.prompt_delivered && self.idle && self.steering.sent.is_none()
    }

    fn follow(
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
            match self.events.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(StreamItem::Event(event))) => {
                    self.last_item = Instant::now();
                    self.event(state, run, capture, &event)?;
                }
                Ok(Ok(StreamItem::Heartbeat | StreamItem::Connected)) => {
                    self.last_item = Instant::now();
                }
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(self.ended());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.last_item.elapsed() >= SILENCE_LIMIT {
                        self.cancel();
                        return Err(crate::agent::turn_failure(
                            crate::TurnFailureKind::Transient,
                            "OpenCode stopped sending events. Its context will not be resumed automatically.",
                        ));
                    }
                }
            }
            if self.idle_after_input() {
                self.end_background_children(state, run)?;
                if self.open.is_some() || !self.waiting.is_empty() {
                    return Err(unavailable(
                        "OpenCode completed with an unanswered request.",
                    ));
                }
                if !self.worked && self.text.answer().is_empty() {
                    return Err(crate::agent::no_output("OpenCode"));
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

    /// The failure of a turn whose event stream ended: the server ended, or it closed the stream.
    fn ended(&self) -> WorkbenchError {
        // The connection closes moments before the ended process can be observed.
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.lease.server.running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let transient =
            |message: &str| crate::agent::turn_failure(crate::TurnFailureKind::Transient, message);
        if self.lease.server.running() {
            transient(
                "OpenCode closed its event stream before completing the prompt. Its context will not be resumed automatically.",
            )
        } else {
            transient(
                "OpenCode ended before completing the prompt. Its context will not be resumed automatically.",
            )
        }
    }

    fn event(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        capture: &Capture,
        event: &Value,
    ) -> Result<(), WorkbenchError> {
        let data = &event["data"];
        let kind = event["type"].as_str().unwrap_or_default();
        // Form events carry their session inside the form.
        let session = data["sessionID"]
            .as_str()
            .or_else(|| data["form"]["sessionID"].as_str());
        if kind == "session.created" {
            if let (Some(child), Some(parent)) = (session, data["parentID"].as_str())
                && self.sessions.contains(parent)
            {
                let child = child.to_owned();
                self.child_started(state, run, &child, data["title"].as_str())?;
            }
            return Ok(());
        }
        let Some(session) = session.filter(|session| self.sessions.contains(*session)) else {
            return Ok(());
        };
        let root = session == self.session_id;
        let session = session.to_owned();
        if kind.starts_with("session.text.")
            || kind.starts_with("session.reasoning.")
            || kind.starts_with("session.tool.")
            || matches!(
                kind,
                "session.step.ended"
                    | "session.usage.updated"
                    | "permission.asked"
                    | "form.created"
            )
        {
            self.worked = true;
        }
        match kind {
            "session.inbox.delivered" if root => {
                let inbox = data["inboxID"].as_str();
                if inbox == Some(self.prompt_id.as_str()) {
                    self.prompt_delivered = true;
                    self.idle = false;
                } else if let Some((message, id)) = &self.steering.sent
                    && inbox == Some(message.as_str())
                {
                    let id = id.clone();
                    self.steering.sent = None;
                    self.idle = false;
                    steering::settle(
                        state,
                        &run.run_id,
                        &id,
                        AgentSteeringStatus::Delivered,
                        None,
                    )?;
                }
            }
            // OpenCode's own compaction: what the context received is no longer known to be in it
            // (SPEC-026 D7).
            "session.compaction.ended" if root => {
                let writer = state.writer()?;
                continuity::compacted_in_turn(&writer.store.connection, run, capture)?;
            }
            "session.execution.started" if root => self.idle = false,
            "session.execution.succeeded" if root => self.idle = true,
            "session.execution.failed" if root => {
                let reason = data["error"]["type"]
                    .as_str()
                    .filter(|reason| {
                        reason.len() <= 64
                            && reason
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    })
                    .unwrap_or("unknown");
                self.execution_ended = true;
                return Err(execution_failure(reason));
            }
            "session.execution.interrupted" if root => {
                self.execution_ended = true;
                return Err(unavailable("OpenCode interrupted the turn."));
            }
            "session.text.delta" if root => {
                let delta = data["delta"].as_str().ok_or_else(malformed)?;
                let commentary = self
                    .text
                    .append(&part_key(data)?, delta, self.steps.len())?;
                self.steps.insert(state, &run.run_id, commentary)?;
            }
            "session.text.ended" if root => {
                let text = data["text"].as_str().ok_or_else(malformed)?;
                let commentary = self
                    .text
                    .replace(&part_key(data)?, text, self.steps.len())?;
                self.steps.insert(state, &run.run_id, commentary)?;
            }
            "session.text.ended" => {
                let message = data["text"].as_str().ok_or_else(malformed)?;
                let step = commentary_step(part_key(data)?, message);
                self.record(state, run, &session, step)?;
            }
            "session.execution.started" => {
                self.running_children.insert(session.clone());
                self.child_reported(state, run, &session, RunSubagentStatus::Running)?;
            }
            "session.execution.succeeded" => {
                self.child_reported(state, run, &session, RunSubagentStatus::Completed)?;
            }
            "session.execution.failed" => {
                self.child_reported(state, run, &session, RunSubagentStatus::Errored)?;
            }
            "session.execution.interrupted" => {
                self.child_reported(state, run, &session, RunSubagentStatus::Interrupted)?;
            }
            "session.reasoning.started" | "session.reasoning.delta" | "session.reasoning.ended" => {
                self.reasoning(state, run, &session, kind, data)?;
            }
            "session.tool.input.started" => {
                let id = text(data, "id")?;
                let name = text(data, "name")?;
                self.remember_tool(id, name, Value::Null)?;
            }
            "session.tool.called" => {
                let id = text(data, "id")?;
                let name = self
                    .tools
                    .get(id)
                    .map(|(name, _)| name.clone())
                    .unwrap_or_default();
                let input = data["input"].clone();
                let label = tool_label(&name, &input);
                let edits = file_edits(&name, &input);
                if name == "subagent" {
                    // Its child session is the step, also one it continues from an earlier turn.
                    if let Some(child) = input["sessionID"].as_str() {
                        self.child_continued(state, run, child, input["description"].as_str())?;
                    }
                    return self.remember_tool(id, &name, Value::Null);
                }
                self.remember_tool(id, &name, input)?;
                self.record(
                    state,
                    run,
                    &session,
                    Some(StepUpdate {
                        id: id.into(),
                        kind: tool_kind(&name),
                        label,
                        detail: None,
                        started: true,
                        ended: false,
                        append_detail: false,
                        subagents: None,
                        parent: None,
                        edits,
                    }),
                )?;
            }
            "session.tool.success" | "session.tool.failed" => {
                let id = text(data, "id")?;
                let name = self
                    .tools
                    .remove(id)
                    .map(|(name, _)| name)
                    .unwrap_or_default();
                self.record(
                    state,
                    run,
                    &session,
                    Some(StepUpdate {
                        id: id.into(),
                        kind: tool_kind(&name),
                        label: String::new(),
                        detail: None,
                        started: false,
                        ended: true,
                        append_detail: false,
                        subagents: None,
                        parent: None,
                        edits: FileEdits::ended(kind == "session.tool.failed"),
                    }),
                )?;
            }
            "session.step.ended" if root => {
                self.reading.last = data.get("tokens").and_then(tokens);
                self.report(run);
            }
            "session.usage.updated" if root => {
                self.reading.cumulative = data.get("tokens").and_then(tokens);
                self.reading.cost = cost(&data["cost"]);
                self.report(run);
            }
            "permission.asked" => self.permission(state, run, data)?,
            "permission.replied" => {
                let id = data["requestID"].as_str().unwrap_or_default();
                self.withdrawn(state, run, id)?;
            }
            "form.created" => self.form(state, run, &data["form"])?,
            "form.replied" | "form.cancelled" => {
                let id = data["id"].as_str().unwrap_or_default();
                if kind == "form.replied"
                    && let Some((form, request)) = &self.answered
                    && form == id
                {
                    let request = request.clone();
                    self.answered = None;
                    let guard = state.writer()?;
                    questions::mark_answer_delivery(
                        &guard.store.connection,
                        &run.run_id,
                        &request,
                        AgentAnswerDelivery::Delivered,
                    )?;
                    persistence::publish_run(&guard, &run.run_id)?;
                }
                self.withdrawn(state, run, id)?;
            }
            // Other events (instructions, statuses, shells, retries, a compaction starting) are not
            // evidence.
            _ => {}
        }
        Ok(())
    }

    /// Records `step` as the work of `session`: the turn's own or a subagent's.
    fn record(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        session: &str,
        step: Option<StepUpdate>,
    ) -> Result<(), WorkbenchError> {
        let steps = step.map(|step| {
            if session == self.session_id {
                step
            } else {
                step.of(session)
            }
        });
        self.steps
            .record(state, &run.run_id, steps.into_iter().collect())
    }

    /// Follows the child session a subagent works in, whose commands get the session's variables.
    fn child_started(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        child: &str,
        name: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        if self.sessions.len() >= 64 {
            return Ok(());
        }
        self.sessions.insert(child.to_owned());
        self.running_children.insert(child.to_owned());
        self.request(
            Method::Put,
            &format!("/api/session/{}/environment", segment(child)?),
            &[],
            Some(&self.environment),
        )?
        .into_success("the subagent's command environment")?;
        let status = Some(RunSubagentStatus::Running);
        let step = StepUpdate::subagent(child, name.unwrap_or_default(), status, true);
        self.steps.record(state, &run.run_id, vec![step])
    }

    /// Follows a child session of an earlier turn again. The agent chose the identity, so the
    /// server must confirm that the session is this one's child.
    fn child_continued(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        child: &str,
        name: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        if self.sessions.contains(child) || segment(child).is_err() {
            return Ok(());
        }
        let http = self.lease.server.http();
        match resume_session(http, child) {
            Ok(session) if session["data"]["parentID"] == self.session_id.as_str() => {
                self.child_started(state, run, child, name)
            }
            _ => Ok(()),
        }
    }

    fn child_reported(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        child: &str,
        status: RunSubagentStatus,
    ) -> Result<(), WorkbenchError> {
        let started = status == RunSubagentStatus::Running;
        if !started {
            self.running_children.remove(child);
        }
        let step = StepUpdate::subagent(child, "", Some(status), started);
        self.record(state, run, child, Some(step))
    }

    /// Interrupts the subagents that still work when the turn's agent ended: nobody would see or
    /// answer them after the turn. Their open requests go with them.
    fn end_background_children(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
    ) -> Result<(), WorkbenchError> {
        for child in std::mem::take(&mut self.running_children) {
            interrupt_session(self.lease.server.http(), &child);
            self.child_reported(state, run, &child, RunSubagentStatus::Interrupted)?;
            let asks: Vec<String> = self
                .waiting
                .iter()
                .chain(&self.open)
                .filter(|ask| ask.session() == child)
                .map(|ask| ask.provider_id().to_owned())
                .collect();
            for ask in asks {
                self.withdrawn(state, run, &ask)?;
            }
        }
        Ok(())
    }

    fn remember_tool(&mut self, id: &str, name: &str, input: Value) -> Result<(), WorkbenchError> {
        if self.tools.len() >= TOOL_LIMIT && !self.tools.contains_key(id) {
            return Err(unavailable(
                "OpenCode reported more than 64 simultaneous tool calls.",
            ));
        }
        if serde_json::to_vec(&input)?.len() > 64 * 1024 {
            // Only the authority fields matter; a large input (an edit's text) keeps those.
            let mut kept = serde_json::Map::new();
            for key in [
                "command", "workdir", "path", "filePath", "pattern", "url", "query",
            ] {
                if let Some(value) = input
                    .get(key)
                    .filter(|value| value.as_str().is_some_and(|text| text.len() <= 16 * 1024))
                {
                    kept.insert(key.into(), value.clone());
                }
            }
            self.tools
                .insert(id.into(), (name.into(), Value::Object(kept)));
        } else {
            self.tools.insert(id.into(), (name.into(), input));
        }
        Ok(())
    }

    fn reasoning(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        session: &str,
        kind: &str,
        data: &Value,
    ) -> Result<(), WorkbenchError> {
        let ended = kind == "session.reasoning.ended";
        let detail = match kind {
            "session.reasoning.delta" => Some(data["delta"].as_str().ok_or_else(malformed)?),
            _ => None,
        };
        self.record(
            state,
            run,
            session,
            Some(StepUpdate {
                id: format!("{}-thought-{}", PROVIDER.id(), part_key(data)?),
                kind: RunWorkStepKind::ReasoningSummary,
                label: "Reasoning summary".into(),
                detail: detail.map(|detail| work_steps::bounded(detail, work_steps::DETAIL_LIMIT)),
                started: true,
                ended,
                append_detail: true,
                subagents: None,
                parent: None,
                edits: FileEdits::None,
            }),
        )
    }

    /// Records the latest usage: the last step's footprint against the model's window, the
    /// session's cumulative tokens and its cumulative cost. Nothing is reported before a step
    /// has finished; a missing figure stays missing.
    fn report(&mut self, run: &AgentRun) {
        let Some(last) = self.reading.last.clone() else {
            return;
        };
        let footprint = [
            last.input,
            last.cached_input,
            last.cache_write_input,
            last.output,
        ]
        .iter()
        .flatten()
        .sum();
        let mut report = UsageReport::new(
            footprint,
            self.reading.window,
            false,
            last,
            self.reading.cumulative.clone(),
        );
        report.session_cost = self.reading.cost.clone();
        self.usage.record(run, report);
    }

    /// Decides one permission request of the turn's sessions: at once when PeerSpec's rules
    /// or the turn's access decide it, otherwise it waits for the person.
    fn permission(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request: &Value,
    ) -> Result<(), WorkbenchError> {
        let id = text(request, "id")?.to_owned();
        segment(&id)?;
        let session = text(request, "sessionID")?.to_owned();
        let input = request["source"]["id"]
            .as_str()
            .and_then(|tool| self.tools.get(tool))
            .map(|(_, input)| input);
        match permissions::decide(request, input, &self.directory, &self.authority, self.web) {
            Decision::Allow => self.reply_permission(&session, &id, true, None),
            Decision::Deny(reason) => self.reply_permission(&session, &id, false, Some(reason)),
            Decision::Command { .. } if self.access.reads_only() => {
                self.reply_permission(&session, &id, false, Some(READS_ONLY))
            }
            Decision::Command { .. } if self.commands_allowed(state)? => {
                self.reply_permission(&session, &id, true, None)
            }
            Decision::Edit { paths } => {
                let approval = AgentApprovalRequest {
                    kind: AgentApprovalKind::FileChange,
                    command: None,
                    tool: Some(format!("{} edit", PROVIDER.display_name())),
                    input: None,
                    cwd: None,
                    paths,
                    network_host: None,
                    reason: Some("This file is outside the folders the agent may change.".into()),
                };
                self.ask(
                    state,
                    run,
                    Ask::Permission {
                        id,
                        session,
                        approval,
                    },
                )
            }
            Decision::Command { command, cwd } => {
                let approval = AgentApprovalRequest {
                    kind: AgentApprovalKind::Command,
                    command: Some(command),
                    tool: Some(format!("{} command", PROVIDER.display_name())),
                    input: None,
                    cwd,
                    paths: Vec::new(),
                    network_host: None,
                    reason: Some("This command runs without an OS sandbox and can access files and the network with your permissions.".into()),
                };
                self.ask(
                    state,
                    run,
                    Ask::Permission {
                        id,
                        session,
                        approval,
                    },
                )
            }
        }
    }

    /// Maps a question form to PeerSpec's question form; any other form, or one whose fields
    /// the form cannot show, is cancelled with the reason.
    fn form(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        form: &Value,
    ) -> Result<(), WorkbenchError> {
        let id = text(form, "id")?.to_owned();
        segment(&id)?;
        let session = text(form, "sessionID")?.to_owned();
        if self.access.reads_only() {
            return self.cancel_form(&session, &id, READS_ONLY);
        }
        match question_form(&id, form) {
            Some((question, fields)) => self.ask(
                state,
                run,
                Ask::Form {
                    id,
                    session,
                    question,
                    fields,
                },
            ),
            None => self.cancel_form(&session, &id, UNSHOWN_FORM),
        }
    }

    /// Shows `ask` when nothing else is shown, else queues it.
    fn ask(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        ask: Ask,
    ) -> Result<(), WorkbenchError> {
        if self.open.is_some() {
            if self.waiting.len() >= WAITING_LIMIT {
                return self.refuse(&ask, "Too many requests are waiting for the person.");
            }
            self.waiting.push_back(ask);
            return Ok(());
        }
        self.show(state, run, ask)
    }

    /// Records `ask` as the run's open request. One the question form cannot hold (over its
    /// bounds) is refused with the reason instead.
    fn show(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        ask: Ask,
    ) -> Result<(), WorkbenchError> {
        let request = match &ask {
            // OpenCode runs every command without a sandbox.
            Ask::Permission { approval, .. } => approvals::question_request(
                ask.request_id(),
                approval.clone(),
                self.another_persons_request,
                self.phone_origin,
                approval.kind == AgentApprovalKind::Command,
            ),
            Ask::Form { question, .. } => question.clone(),
        };
        run.question_request = Some(request);
        run.status = AgentRunStatus::WaitingForAnswers;
        let recorded = {
            let writer = state.writer()?;
            let tx = writer.store.connection.unchecked_transaction()?;
            match questions::record(&tx, run) {
                Ok(()) => {
                    persistence::save(&tx, run)?;
                    tx.commit()?;
                    persistence::publish_run(&writer, &run.run_id)?;
                    Ok(())
                }
                Err(error) => Err(error),
            }
        };
        match recorded {
            Ok(()) => {
                self.open = Some(ask);
                Ok(())
            }
            Err(WorkbenchError::InvalidInput(reason) | WorkbenchError::Limit(reason)) => {
                run.question_request = None;
                run.status = AgentRunStatus::Running;
                crate::diagnostics_log::warning(
                    "agent.opencode",
                    format_args!(
                        "a request could not be shown ({} bytes of reason).",
                        reason.len()
                    ),
                );
                self.refuse(&ask, "PeerSpec could not show this request.")
            }
            Err(error) => Err(error),
        }
    }

    /// Refuses `ask` at OpenCode with `reason`.
    fn refuse(&mut self, ask: &Ask, reason: &str) -> Result<(), WorkbenchError> {
        match ask {
            Ask::Permission { id, session, .. } => {
                self.reply_permission(session, id, false, Some(reason))
            }
            Ask::Form { id, session, .. } => self.cancel_form(session, id, reason),
        }
    }

    /// The admitted answer to the open request: the approval decision or the form's answers.
    fn answer(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        request_id: &str,
        admission_id: &str,
    ) -> Result<(), WorkbenchError> {
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.request_id() != request_id)
        {
            return Ok(());
        }
        let answers = {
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
            answers
        };
        let open = self.open.take().expect("the open request was checked");
        let delivery = match &open {
            Ask::Permission { id, session, .. } => {
                let allow = approvals::decision(&answers)? == approvals::ApprovalDecision::Allow;
                self.reply_permission(session, id, allow, (!allow).then_some(DENIED))?;
                None
            }
            Ask::Form {
                id,
                session,
                fields,
                ..
            } => {
                let reply = json!({"answer": form_answer(fields, &answers)});
                let sent = self.lease.server.http().request(
                    Method::Post,
                    &format!(
                        "/api/session/{}/form/{}/reply",
                        segment(session)?,
                        segment(id)?
                    ),
                    &[],
                    Some(&reply),
                );
                match sent {
                    Ok(reply) if reply.succeeded() => {
                        self.answered = Some((id.clone(), request_id.to_owned()));
                        None
                    }
                    // Settled meanwhile (cancelled by OpenCode): the answer was not taken.
                    Ok(_) => Some(AgentAnswerDelivery::Uncertain),
                    Err(_) => Some(AgentAnswerDelivery::Uncertain),
                }
            }
        };
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        {
            let writer = state.writer()?;
            let tx = writer.store.connection.unchecked_transaction()?;
            questions::resolve(&tx, &run.run_id, request_id)?;
            if let Some(delivery) = delivery {
                questions::mark_answer_delivery(&tx, &run.run_id, request_id, delivery)?;
            }
            persistence::save(&tx, run)?;
            tx.commit()?;
            persistence::publish_run(&writer, &run.run_id)?;
        }
        self.next(state, run)
    }

    /// Shows the next waiting request. While the discussion allows its commands (chosen
    /// meanwhile by "Allow for this discussion") waiting commands are allowed at once.
    fn next(&mut self, state: &Arc<CoreState>, run: &mut AgentRun) -> Result<(), WorkbenchError> {
        let commands_allowed = self.commands_allowed(state)?;
        while self.open.is_none()
            && let Some(ask) = self.waiting.pop_front()
        {
            match ask {
                Ask::Permission {
                    id,
                    session,
                    approval,
                } if commands_allowed && approval.kind == AgentApprovalKind::Command => {
                    self.reply_permission(&session, &id, true, None)?;
                }
                ask => self.show(state, run, ask)?,
            }
        }
        Ok(())
    }

    /// Whether a command request is allowed without asking: under full access, or while the
    /// discussion allows its commands (read now; OpenCode runs commands without a sandbox).
    fn commands_allowed(&self, state: &Arc<CoreState>) -> Result<bool, WorkbenchError> {
        Ok(approvals::automatic_decision(
            &*state.reads()?,
            &self.conversation_id,
            self.access,
            self.another_persons_request,
            self.phone_origin,
            true,
        )? == Some(approvals::ApprovalDecision::Allow))
    }

    /// A request OpenCode settled itself (another refusal of its session, a cancelled form):
    /// its card closes and the next waiting request is shown.
    fn withdrawn(
        &mut self,
        state: &Arc<CoreState>,
        run: &mut AgentRun,
        id: &str,
    ) -> Result<(), WorkbenchError> {
        self.waiting.retain(|ask| ask.provider_id() != id);
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.provider_id() != id)
        {
            return Ok(());
        }
        let open = self.open.take().expect("the open request was checked");
        run.question_request = None;
        run.status = AgentRunStatus::Running;
        {
            let writer = state.writer()?;
            let tx = writer.store.connection.unchecked_transaction()?;
            questions::resolve(&tx, &run.run_id, &open.request_id())?;
            persistence::save(&tx, run)?;
            tx.commit()?;
            persistence::publish_run(&writer, &run.run_id)?;
        }
        self.next(state, run)
    }

    fn reply_permission(
        &mut self,
        session: &str,
        id: &str,
        allow: bool,
        reason: Option<&str>,
    ) -> Result<(), WorkbenchError> {
        let mut body = json!({"decision": if allow { "once" } else { "reject" }});
        if let Some(reason) = reason {
            body["message"] = json!(reason);
        }
        let reply = self.request(
            Method::Post,
            &format!(
                "/api/session/{}/permission/{}/reply",
                segment(session)?,
                segment(id)?
            ),
            &[],
            Some(&body),
        )?;
        // A request OpenCode settled meanwhile (404) needs no answer.
        if reply.succeeded() || reply.status == 404 {
            return Ok(());
        }
        reply.into_success("the permission reply").map(|_| ())
    }

    /// One request of a reply or refusal; bounded by the stop timeout once the turn stops.
    fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Reply, WorkbenchError> {
        let http = self.lease.server.http();
        if self.stopping {
            http.stop_request(method, path, query, body)
        } else {
            http.request(method, path, query, body)
        }
    }

    fn cancel_form(&mut self, session: &str, id: &str, reason: &str) -> Result<(), WorkbenchError> {
        let reply = self.request(
            Method::Delete,
            &format!("/api/session/{}/form/{}", segment(session)?, segment(id)?),
            &[("message", reason)],
            None,
        )?;
        if reply.succeeded() || matches!(reply.status, 404 | 409) {
            return Ok(());
        }
        reply.into_success("the form cancellation").map(|_| ())
    }

    /// Claims one queued steering request (after a wake-up, or at the re-check) and sends it as
    /// a `steer` prompt. Nothing is claimed while a steer is undelivered, while the turn waits
    /// for answers to a question form, or once the turn has completed. An open approval does not
    /// hold a steer back: OpenCode records it in the session's inbox meanwhile and delivers it
    /// at the loop's next step ([`steering::awaits_approval_taking_messages`]).
    fn deliver(
        &mut self,
        state: &Arc<CoreState>,
        run: &AgentRun,
        capture: &Capture,
    ) -> Result<(), WorkbenchError> {
        let awaiting_approval = matches!(self.open, Some(Ask::Permission { .. }))
            && steering::awaits_approval_taking_messages(run);
        if !self.steering.enabled
            || self.steering.sent.is_some()
            || !(run.status == AgentRunStatus::Running || awaiting_approval)
            || (self.prompt_delivered && self.idle)
        {
            return Ok(());
        }
        let delivery = match self.steering.pull.next(
            state,
            &run.run_id,
            PROVIDER,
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
        let prepared = (|| {
            let files = crate::agent::capture::attachments::prepare_steering(
                state.directory(),
                &capture.directory.join("steering").join(&id),
                &delivery.body,
                &delivery.attachments,
            )?;
            Ok::<_, WorkbenchError>((
                files.text,
                image_attachments(&files.images, self.image_input)?,
            ))
        })();
        let (text, files) = match prepared {
            Ok(prepared) => prepared,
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
        let message = message_id();
        let sent = self.lease.server.http().request(
            Method::Post,
            &format!("/api/session/{}/prompt", segment(&self.session_id)?),
            &[],
            Some(&json!({"id":message,"text":text,"files":files,"delivery":"steer"})),
        );
        match sent {
            Ok(reply) if reply.succeeded() => {
                self.steering.sent = Some((message, id));
                Ok(())
            }
            // Refused before admission: the message never reached the session.
            Ok(_) => steering::settle(
                state,
                &run.run_id,
                &id,
                AgentSteeringStatus::Rejected,
                Some(steering::RETURNED),
            ),
            Err(error) => {
                let detail = format!(
                    "OpenCode may not have received this message ({error}). It will not be resent."
                );
                steering::settle(
                    state,
                    &run.run_id,
                    &id,
                    AgentSteeringStatus::Uncertain,
                    Some(&detail),
                )
            }
        }
    }

    /// Refuses the open and waiting requests, interrupts the child sessions and the session and
    /// waits briefly for the interruption. The server keeps running. Runs once per turn: the
    /// refusals and child interrupts stop at [`STOP_LIMIT`], each request is bounded by the stop
    /// timeout, and the number not sent is logged.
    fn cancel(&mut self) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        let limit = Instant::now() + STOP_LIMIT;
        let mut unsent = 0usize;
        let asks: Vec<_> = self
            .open
            .take()
            .into_iter()
            .chain(self.waiting.drain(..))
            .collect();
        for ask in &asks {
            if Instant::now() >= limit || self.refuse(ask, STOPPED).is_err() {
                unsent += 1;
            }
        }
        let http = self.lease.server.http();
        let children: Vec<_> = self
            .sessions
            .iter()
            .filter(|session| **session != self.session_id)
            .cloned()
            .collect();
        for session in &children {
            if Instant::now() >= limit || !interrupt_session(http, session) {
                unsent += 1;
            }
        }
        if !interrupt_session(http, &self.session_id) {
            unsent += 1;
        }
        if unsent > 0 {
            crate::diagnostics_log::warning(
                "agent.opencode",
                format_args!("stopping a turn left {unsent} refusals or interrupts unsent."),
            );
        }
        // A server that did not take the interrupts within the limit is not waited on further.
        let deadline = (Instant::now() + INTERRUPT_GRACE).min(limit);
        while Instant::now() < deadline {
            match self.events.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(StreamItem::Event(event)))
                    if event["data"]["sessionID"] == self.session_id.as_str()
                        && event["type"].as_str().is_some_and(|kind| {
                            matches!(
                                kind,
                                "session.execution.interrupted"
                                    | "session.execution.succeeded"
                                    | "session.execution.failed"
                            )
                        }) =>
                {
                    break;
                }
                Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
    }
}

fn malformed() -> WorkbenchError {
    unavailable("OpenCode sent a malformed event.")
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, WorkbenchError> {
    value[key]
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 256)
        .ok_or_else(malformed)
}

/// The key of a text or reasoning part: its assistant message and ordinal.
fn part_key(data: &Value) -> Result<String, WorkbenchError> {
    let message = text(data, "assistantMessageID")?;
    let ordinal = data["ordinal"].as_u64().ok_or_else(malformed)?;
    Ok(format!("{message}-{ordinal}"))
}

fn tool_kind(name: &str) -> RunWorkStepKind {
    match name {
        "read" => RunWorkStepKind::FileRead,
        "edit" | "write" | "patch" => RunWorkStepKind::FileEdit,
        "glob" | "grep" | "websearch" => RunWorkStepKind::Search,
        "shell" => RunWorkStepKind::Command,
        "webfetch" => RunWorkStepKind::WebFetch,
        _ => RunWorkStepKind::ToolCall,
    }
}

/// The files the call of tool `name` writes: its path, or every file its patch names.
fn file_edits(name: &str, input: &Value) -> FileEdits {
    if tool_kind(name) != RunWorkStepKind::FileEdit {
        return FileEdits::None;
    }
    let named = ["path", "filePath"]
        .iter()
        .filter_map(|key| input[*key].as_str());
    let patched = ["patchText", "patch"]
        .iter()
        .filter_map(|key| input[*key].as_str())
        .flat_map(str::lines)
        .filter_map(|line| {
            let (action, path) = line.strip_prefix("*** ")?.split_once(": ")?;
            matches!(
                action,
                "Add File" | "Update File" | "Delete File" | "Move to"
            )
            .then(|| path.trim())
        });
    FileEdits::paths(named.chain(patched))
}

/// The step's label: the tool and its main argument, bounded.
fn tool_label(name: &str, input: &Value) -> String {
    let argument = ["command", "path", "filePath", "pattern", "url", "query"]
        .iter()
        .find_map(|key| input[*key].as_str());
    let label = match argument {
        Some(argument) => format!("{name} {argument}"),
        None => name.to_owned(),
    };
    work_steps::bounded(&label, 200)
}

/// OpenCode's token usage (`TokenUsage.Info`) as token counts; a malformed figure is no report.
fn tokens(usage: &Value) -> Option<TokenCounts> {
    let number = |value: &Value| {
        value
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0 && n.fract() == 0.0)
            .map(|n| n as u64)
    };
    Some(TokenCounts {
        input: Some(number(&usage["input"])?),
        cached_input: Some(number(&usage["cache"]["read"])?),
        cache_write_input: Some(number(&usage["cache"]["write"])?),
        output: Some(number(&usage["output"])?),
        reasoning_output: Some(number(&usage["reasoning"])?),
        total: None,
    })
}

/// The session's cumulative cost (OpenCode's `Money.USD`, a number of dollars). A negative or
/// non-finite figure is no cost, never zero.
fn cost(amount: &Value) -> Option<SessionCost> {
    let number = amount.as_number()?;
    number.as_f64().filter(|n| n.is_finite() && *n >= 0.0)?;
    Some(SessionCost {
        amount: number.to_string(),
        currency: "USD".into(),
    })
}

/// The question form of an OpenCode question tool form (`metadata.kind` = `question`: fields of
/// type `string` with options, or `multiselect`), with each field's key and whether it takes
/// several values; `None` for any other form.
fn question_form(id: &str, form: &Value) -> Option<(AgentQuestionRequest, Vec<(String, bool)>)> {
    if form["metadata"]["kind"] != "question" {
        return None;
    }
    let mut questions = Vec::new();
    let mut fields = Vec::new();
    for field in form["fields"].as_array()? {
        let key = field["key"]
            .as_str()
            .filter(|key| !key.is_empty() && key.len() <= 64)?;
        let multiple = match field["type"].as_str()? {
            "string" => false,
            "multiselect" => true,
            _ => return None,
        };
        let options = match &field["options"] {
            Value::Null => Vec::new(),
            Value::Array(options) => options
                .iter()
                .map(|option| {
                    Some(AgentQuestionOption {
                        label: option["value"].as_str()?.to_owned(),
                        description: option["description"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    })
                })
                .collect::<Option<_>>()?,
            _ => return None,
        };
        let question = field["description"]
            .as_str()
            .or_else(|| field["title"].as_str())
            .filter(|question| !question.trim().is_empty())?;
        questions.push(AgentQuestion {
            id: key.to_owned(),
            header: field["title"].as_str().unwrap_or_default().to_owned(),
            question: question.to_owned(),
            is_other: options.is_empty() || field["custom"] == true,
            options,
            is_secret: false,
        });
        fields.push((key.to_owned(), multiple));
    }
    if questions.is_empty() {
        return None;
    }
    Some((
        AgentQuestionRequest {
            request_id: format!("{}-{id}", PROVIDER.id()),
            questions,
            is_blocking: true,
            is_async_message: false,
            approval: None,
        },
        fields,
    ))
}

/// The form reply's answer: each answered field by key, several values as a list, one value as
/// its text (several chosen labels of a single-value field joined with ", ").
fn form_answer(fields: &[(String, bool)], answers: &[AgentAnswer]) -> Value {
    let mut answer = serde_json::Map::new();
    for (key, multiple) in fields {
        let Some(given) = answers.iter().find(|answer| &answer.question_id == key) else {
            continue;
        };
        if given.answers.is_empty() {
            continue;
        }
        let value = if *multiple {
            json!(given.answers)
        } else {
            json!(given.answers.join(", "))
        };
        answer.insert(key.clone(), value);
    }
    Value::Object(answer)
}

/// OpenCode's error types (`session.execution.failed`) that say its model backend is not set up:
/// a missing or expired sign-in, or a model the backend does not know. Every next turn repeats
/// them until the person fixes the provider.
const SETUP_ERRORS: [&str; 4] = [
    "ProviderAuthError",
    "ProviderModelNotFoundError",
    "ModelNotFoundError",
    "ProviderInitError",
];

/// The failure of a turn OpenCode ended with the error type `reason`: a provider-setup failure
/// for [`SETUP_ERRORS`], else a passing one (an overloaded, rate-limited or unreachable backend).
fn execution_failure(reason: &str) -> WorkbenchError {
    if SETUP_ERRORS.contains(&reason) {
        return crate::agent::turn_failure(
            crate::TurnFailureKind::ProviderSetup,
            &format!(
                "OpenCode could not use its model backend ({reason}). Sign in to the backend or choose another model, then check OpenCode in Settings → Providers."
            ),
        );
    }
    crate::agent::turn_failure(
        crate::TurnFailureKind::Transient,
        &format!("OpenCode could not complete the turn ({reason})."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backend_that_is_not_set_up_fails_as_provider_setup() {
        for (reason, code) in [
            ("ProviderAuthError", "turn_provider_setup"),
            ("ProviderModelNotFoundError", "turn_provider_setup"),
            ("APIError", "turn_transient"),
            ("unknown", "turn_transient"),
        ] {
            let failure = execution_failure(reason);
            assert_eq!(failure.code(), code, "{reason}");
            assert!(failure.to_string().contains(reason), "{failure}");
        }
    }

    #[test]
    fn message_ids_ascend_in_opencode_form() {
        let first = message_id();
        let second = message_id();
        assert!(first.starts_with("msg_") && first.len() == 30, "{first}");
        assert!(first[4..16].bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(second[..16] >= first[..16]);
        assert_ne!(first, second);
    }

    #[test]
    fn question_forms_map_to_the_shared_form_and_answers_back() {
        let form = json!({"id":"frm_1","sessionID":"ses_1","title":"Questions","metadata":{"kind":"question"},
            "fields":[{"key":"q0","title":"Colour","description":"Your favourite colour?","type":"string","custom":true,
                "options":[{"value":"Blue","label":"Blue","description":"Calm"},{"value":"Red","label":"Red"}]},
                {"key":"q1","title":"Days","description":"Which days?","type":"multiselect","options":[{"value":"Mon","label":"Mon"},{"value":"Tue","label":"Tue"}]}]});
        let (question, fields) = question_form("frm_1", &form).unwrap();
        assert_eq!(question.request_id, "opencode-frm_1");
        assert_eq!(question.questions[0].id, "q0");
        assert_eq!(question.questions[0].header, "Colour");
        assert_eq!(question.questions[0].question, "Your favourite colour?");
        assert_eq!(question.questions[0].options[0].description, "Calm");
        assert!(question.questions[0].is_other);
        assert!(!question.questions[1].is_other);
        assert_eq!(fields, [("q0".to_owned(), false), ("q1".to_owned(), true)]);
        let answers = [
            AgentAnswer {
                question_id: "q0".into(),
                answers: vec!["Teal".into()],
            },
            AgentAnswer {
                question_id: "q1".into(),
                answers: vec!["Mon".into(), "Tue".into()],
            },
        ];
        assert_eq!(
            form_answer(&fields, &answers),
            json!({"q0":"Teal","q1":["Mon","Tue"]})
        );
        let mut other = form.clone();
        other["metadata"]["kind"] = json!("mcp");
        assert!(question_form("frm_1", &other).is_none());
        let mut boolean = form;
        boolean["fields"][0]["type"] = json!("boolean");
        assert!(question_form("frm_1", &boolean).is_none());
    }

    #[test]
    fn usage_figures_are_never_invented() {
        let usage = json!({"input":101,"output":49,"reasoning":31,"cache":{"read":2944,"write":0}});
        let counts = tokens(&usage).unwrap();
        assert_eq!(
            (counts.input, counts.cached_input, counts.output),
            (Some(101), Some(2944), Some(49))
        );
        assert!(tokens(&json!({"input":1})).is_none());
        assert!(
            tokens(&json!({"input":-1,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}))
                .is_none()
        );
        assert_eq!(cost(&json!(0)).unwrap().amount, "0");
        assert_eq!(cost(&json!(0.01234)).unwrap().amount, "0.01234");
        assert!(
            cost(&json!(-1)).is_none()
                && cost(&Value::Null).is_none()
                && cost(&json!("1")).is_none()
        );
    }

    #[test]
    fn identifiers_are_single_path_segments() {
        assert!(segment("ses_example0123456789").is_ok());
        for bad in ["", "a/b", "..", "a b", "ses%2F"] {
            assert!(segment(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_patch_reports_every_file_it_names() {
        let patch = "*** Begin Patch\n*** Update File: a.md\n*** Move to: b.md\n@@\n+*** text\n*** Add File: dir/c.md\n*** Delete File: d.md\n*** End Patch";
        assert_eq!(
            file_edits("patch", &json!({"patchText":patch})),
            FileEdits::paths(["a.md", "b.md", "dir/c.md", "d.md"])
        );
        assert_eq!(
            file_edits("write", &json!({"filePath":"a.md"})),
            FileEdits::paths(["a.md"])
        );
        assert_eq!(file_edits("read", &json!({"path":"a.md"})), FileEdits::None);
    }
}

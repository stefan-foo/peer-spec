//! Product-owned Codex conversations, live repository access and immutable specification/discussion captures.
//! Native views submit explicit commands; navigation and stored message text never invoke a provider.
//!
//! Turn lifecycle (REQ-054, design §5): admission resolves and freezes per-turn choices
//! ([`choice`]), one worker thread per admitted run owns its provider session (`runner`), stops
//! are signals that return at once (the worker settles the run), and `Workbench::close` joins
//! workers with a bound before it releases the data directory.
mod approvals;
mod asks;
mod capture;
#[cfg(test)]
pub(crate) use capture::with_legacy_project_creation;
mod choice;
mod compaction;
pub(crate) mod companion;
mod composer;
mod continuity;
mod corrections;
pub(crate) mod cost;
mod extensions;
mod follow_ups;
mod fork_start;
pub(crate) mod in_place;
pub mod instructions;
mod launch_discovery;
mod limits;
mod new_specification;
pub(crate) mod observations;
pub(crate) mod output;
mod ownership;
mod persistence;
mod policy;
mod probe;
pub mod prompts;
mod providers;
mod questions;
pub mod refinement;
pub(crate) mod reply_metadata;
pub(crate) mod repository;
mod requests;
mod retries;
mod review_comments;
pub(crate) mod run_summaries;
mod runner;
#[cfg(test)]
mod runtime_tests;
pub mod scheduling;
mod shutdown;
mod side_chat_start;
mod sign_in;
pub mod skills;
pub(crate) mod steering;
mod stop;
pub(crate) mod submission;
pub(crate) mod tools;
mod types;
mod usage;
mod work_steps;
pub(crate) mod workspace;
use crate::conversations::DiscussionOwner;
use crate::execution::recover_lock;
use crate::preferences::InlineChatDefaults;
use crate::{Cancellation, SettingsArea, Workbench, WorkbenchError, WriterSection};
pub use asks::AskInProgress;
pub(crate) use asks::upgrade_to_39;
pub(crate) use choice::offered_effort;
pub use choice::{AgentChoice, AgentIntegrations};
pub(crate) use compaction::DIRECTORY as COMPACTIONS_DIRECTORY;
pub use compaction::{CompactCommand, CompactUnavailableReason, CompactionOutcome};
pub use companion::{CompanionFailure, CompanionState};
pub use composer::{
    ComposerSelection, ComposerState, DesignComposerRequest, EditingAction, SendUnavailableReason,
};
pub(crate) use corrections::{exhausted_fix_attempts, upgrade_to_41};
pub use cost::{ContextCost, CostTotal, ProviderCost};
pub use follow_ups::{
    FollowUp, FollowUpAsked, FollowUpDelivery, FollowUpHoldReason, FollowUpList, FollowUpMode,
    FollowUpReceipt, FollowUpRequest, FollowUpState,
};
pub(crate) use follow_ups::{
    WAITING_FOLLOW_UP, hold_after_restart as hold_follow_ups_after_restart, publish_follow_ups,
    upgrade_to_13, upgrade_to_49,
};
pub(crate) use in_place::record_unsettled as record_unsettled_in_place;
pub(crate) use limits::ProviderLimitsStore;
pub use limits::{
    LIMITS_FRESH_FOR, LimitBucket, LimitStatus, LimitWindow, LimitWindowSlot, LimitsFailure,
    LimitsFailureKind, LimitsRefresh, LimitsScope, LimitsSnapshot, LimitsSource, LimitsState,
    NonSubscriptionAuth, ProviderLimits, StaleReason,
};
pub(crate) use ownership::RunLease;
pub(crate) use persistence::publish_run;
pub(crate) use persistence::{load as load_run, recover};
pub(crate) use persistence::{repair_default_model, saved_default_model};
pub(crate) use policy::CONTAINMENT_POLICY_VERSION;
pub use policy::{
    ContainmentProperty, ContainmentStatus, Enforcement, Integration, IntegrationRecord,
    IntegrationState, OperatingSystem, PropertyRecord, ProviderState, ResidualRisk, RunContainment,
    SandboxState, ToolClass,
};
pub(crate) use providers::claude::live::ClaudeProcesses;
pub(crate) use providers::claude::model_cache::ClaudeModelCache;
use providers::claude::model_cache::Freshness;
pub(crate) use providers::codex::live::CodexProcesses;
pub(crate) use providers::codex::provider_cache::ProviderCache;
pub(crate) use providers::legacy_model;
pub(crate) use providers::opencode::{OpenCodeProcesses, OpenCodeServers};
pub use providers::{
    Capability, ModelRef, ProviderKind, UsageActionSupport, UsageActionUnavailable,
    UsageCapabilities, UsageSupport,
};
pub(crate) use questions::AWAITING_ANSWER;
pub(crate) use requests::steerable_after_ordinal;
pub use requests::{AgentRequestReceipt, PersonAgent, RecipientUnavailable, SteerWithMessage};

/// Returns the stable, domain-separated draft identity reserved for a phone submission.
///
/// The phone API and the agent approval boundary both use this value to bind a durable receipt
/// to the request ID that created it. Keeping the derivation here prevents either boundary from
/// accepting a look-alike phone receipt with an independently chosen draft ID.
pub(crate) fn phone_draft_id(request_id: &str) -> String {
    let mut context = ring::digest::Context::new(&ring::digest::SHA256);
    context.update(b"peer-spec-phone-draft\0");
    context.update(request_id.as_bytes());
    let digest = context.finish();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest.as_ref()[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}
pub(crate) use run_summaries::{
    ACTIVE_RUN, DISCUSSION_TURN, WORKER_RUN, discussion_turn_id, failure_dismissed,
    is_discussion_turn, latest_personal_run_failed, personal_run_ids, upgrade_to_34,
};
use rusqlite::{Connection, OptionalExtension, params};
pub use shutdown::{
    ShutdownDraft, ShutdownOperation, ShutdownPreparation, ShutdownQueue, ShutdownRun,
    ShutdownSourceOperation,
};
pub use sign_in::ApiKey;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
pub use submission::{
    SubmitAction, SubmitReceipt, SubmitRequest, SuggestedReplyReceipt, TurnStartReason,
};
pub use types::*;
pub use usage::{
    ContextObservation, ContextScope, ContextState, ContextUsage, TokenCounts, UsageGap,
};
pub use work_steps::{
    ConversationRunWorkSteps, RunSubagent, RunSubagentStatus, RunWorkStep, RunWorkStepKind,
};
pub use workspace::{ExcludedFile, ExcludedReason, OutsideChange, WorkspaceNote};

/// A provider, process or storage resource the agent needs is unavailable.
pub(crate) fn unavailable(message: &str) -> WorkbenchError {
    WorkbenchError::Unavailable(message.into())
}

/// A provider turn that ended without its result for `kind` ([`WorkbenchError::TurnFailed`]).
pub(crate) fn turn_failure(kind: crate::TurnFailureKind, message: &str) -> WorkbenchError {
    WorkbenchError::TurnFailed {
        kind,
        detail: message.into(),
    }
}

/// The failure of a turn that `provider` (its display name) ended without answer text, work or
/// usage: the person's message is not counted as received ([`crate::TurnFailureKind::NoOutput`]).
pub(crate) fn no_output(provider: &str) -> WorkbenchError {
    turn_failure(
        crate::TurnFailureKind::NoOutput,
        &format!("{provider} ended the turn without answering."),
    )
}

/// `error` as a provider-setup failure of a turn when it refuses an unready provider
/// (`Unavailable`), so the run offers its settings; every other error is returned unchanged.
pub(crate) fn setup_failure(error: WorkbenchError) -> WorkbenchError {
    match error {
        WorkbenchError::Unavailable(detail) => WorkbenchError::TurnFailed {
            kind: crate::TurnFailureKind::ProviderSetup,
            detail,
        },
        other => other,
    }
}

/// The refusal of a turn that carries images for a model that cannot read them; `subject` names
/// the model or its provider. Every provider refuses before it starts the turn, so no image is
/// dropped silently.
pub(crate) fn images_unreadable(subject: &str) -> WorkbenchError {
    unavailable(&format!(
        "{subject} can't read images. Remove the images or choose another model. No agent turn was started."
    ))
}

/// Replaces just one provider's model list, retaining its order and the other providers' facts.
fn replace_models(setup: &mut AgentSetup, provider: ProviderKind, models: &[AgentModel]) {
    setup.models.retain(|model| model.provider != provider);
    setup.models.extend(models.iter().cloned());
    setup
        .models
        .sort_by_key(|model| provider_order(model.provider));
}

/// Replaces `status`'s provider entry in `setup`, keeping its models and the other providers'
/// facts (a sign-in changes the status, not the models).
fn replace_status(setup: &mut AgentSetup, status: &ProviderStatus) {
    setup
        .providers
        .retain(|entry| entry.provider != status.provider);
    setup.providers.push(status.clone());
    setup
        .providers
        .sort_by_key(|entry| provider_order(entry.provider));
    if status.provider == ProviderKind::Codex {
        summarize_codex(setup, status);
    }
}

/// The position of `provider` in [`ProviderKind::all`].
fn provider_order(provider: ProviderKind) -> Option<usize> {
    ProviderKind::all()
        .iter()
        .position(|each| *each == provider)
}

/// Sets the setup's `available` and `diagnostic`, which describe Codex discovery, from Codex's
/// status: available when it listed its models, and the reason when it
/// could not; a turned-off Codex is neither.
fn summarize_codex(setup: &mut AgentSetup, codex: &ProviderStatus) {
    setup.available = matches!(codex.state, InstallState::Ready | InstallState::NotSignedIn);
    setup.diagnostic = match &codex.state {
        InstallState::Unavailable { reason } => Some(reason.clone()),
        InstallState::NotInstalled => {
            Some(providers::codex::executable::NOT_INSTALLED_MESSAGE.into())
        }
        InstallState::Ready
        | InstallState::NotSignedIn
        | InstallState::Disabled
        | InstallState::TooOld { .. } => None,
    };
}

/// Provider turns that may run at once, across personal and specification-worker sessions.
const AGENT_CAPACITY: i64 = 10;
/// How long [`AgentRuntime`]'s drop waits for cancelled workers before it detaches the rest;
/// see its `Drop`.
const SHUTDOWN_JOIN_BOUND: Duration = Duration::from_secs(10);
/// How long [`Workbench::close`] waits for stopped workers and dispatchers before it refuses to
/// release storage that a worker could still write.
const CLOSE_WAIT: Duration = Duration::from_secs(10);

pub(crate) fn install_schema(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(persistence::SCHEMA)?;
    connection.execute_batch(questions::SCHEMA)?;
    connection.execute_batch(continuity::SCHEMA)?;
    connection.execute_batch(steering::SCHEMA)?;
    connection.execute_batch(submission::SCHEMA)?;
    Ok(())
}

/// The agent tables' part of the schema 11 → 12 upgrade, inside the caller's transaction: context
/// policy versions and providers (`continuity`), run containment records (`persistence`) and
/// stored models as [`ModelRef`] (`providers`).
pub(crate) fn upgrade_to_12(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    continuity::upgrade_to_12(connection)?;
    persistence::upgrade_to_12(connection)?;
    providers::upgrade_to_12(connection)
}

/// The agent tables' part of the schema 32 → 33 upgrade, inside the caller's transaction: the
/// repository instructions each context holds (`continuity`).
pub(crate) fn upgrade_to_33(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    continuity::upgrade_to_33(connection)
}

/// The agent tables' part of the schema 35 → 36 upgrade, inside the caller's transaction: what
/// each context has received (`continuity`).
pub(crate) fn upgrade_to_36(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    continuity::upgrade_to_36(connection)
}

/// The agent tables' part of the schema 14 → 15 upgrade, inside the caller's transaction: run
/// reservations owned by a specification or a project (`persistence`).
pub(crate) fn upgrade_to_15(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    persistence::upgrade_to_15(connection)
}

/// Owns bounded live processes independently of presentation. Drop cancels and joins every worker.
///
/// The `active` map is recovered after a panic poisoned it: its entries are revalidated on use
/// (finished workers are removed before capacity checks). Stopped workers stay in the map until
/// they finish; [`Workbench::wait_for_agents_to_stop`] and admission remove finished ones.
///
/// `in_flight` counts submissions and prompt refinements that are running now, for shutdown
/// preparation (they replace the interface's own "posting" and "admitting" flags).
///
/// `closing` is set once by the owning workbench when it is closed or dropped, under the writer:
/// a worker settling its discussion's follow-ups checks it under the writer and then delivers
/// nothing, and no editing queue dispatcher starts.
#[derive(Default)]
pub(crate) struct AgentRuntime {
    active: Mutex<HashMap<String, ActiveRun>>,
    in_flight: Mutex<InFlight>,
    closing: AtomicBool,
    /// The launch's provider discovery and the latest discovery result (SPEC-014 D12).
    latest_discovery: launch_discovery::LatestDiscovery,
    /// The provider sign-in or sign-out in progress (SPEC-021 REQ-135.2).
    sign_in: sign_in::ActiveSignIn,
    /// The last rendered answer preview of each active run by run id, as (preview text, HTML), so
    /// the several reads of one persisted snapshot render it once (D13). Bounded by
    /// [`PREVIEW_CACHE_LIMIT`]; a run's entry goes when it is read settled.
    previews: Mutex<HashMap<String, (String, String)>>,
    /// The discussions whose agent context is compacting now (Compact now, `compaction`).
    compactions: compaction::Compactions,
}
/// How long an admission waits for a worker whose run already ended to leave its discussion's
/// turn ([`Workbench::await_ended_turns`]) before it judges the discussion as it finds it.
const ENDED_TURN_WAIT: Duration = Duration::from_secs(5);
/// At most this many runs keep a rendered preview; more active runs than that start over.
const PREVIEW_CACHE_LIMIT: usize = 16;
/// Which slot of its discussion a run holds; each slot takes one run at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunLane {
    /// The discussion's own turn, in its own agent context.
    Turn,
    /// A Single worker's run, in the specification's worker context.
    Worker,
    /// An ask beside the discussion's turn (`asks`), in a context of its own.
    Ask,
    /// A run of the discussion's second agent (`companion`), in the context that agent keeps.
    /// Nothing of the discussion waits for it.
    Companion,
}
/// One worker exclusively owns its provider transport; commands are bounded and run-bound.
struct ActiveRun {
    conversation_id: String,
    /// `None` for a project discussion's run, which no specification's close waits for.
    specification_id: Option<String>,
    project_id: Option<String>,
    lane: RunLane,
    /// The run answers only; while it is in progress, a new ask of its discussion waits.
    answer: bool,
    /// Nobody asked for the run (`companion`).
    automatic: bool,
    cancellation: Cancellation,
    commands: mpsc::SyncSender<runner::Command>,
    worker: JoinHandle<Result<(), WorkbenchError>>,
    phase: Arc<WorkerPhase>,
}
/// How far a run's worker is, shared by the worker and its [`ActiveRun`] entry. While its run is
/// in progress the worker holds a turn of its discussion (admission refuses another and counts it
/// against capacity). After the run's outcome is committed the worker settles the discussion's
/// follow-ups (`follow_ups`); until that is done a follow-up queued for the discussion still
/// waits for this worker, which then delivers it.
#[derive(Default)]
pub(crate) struct WorkerPhase(AtomicU8);
impl WorkerPhase {
    const RUNNING: u8 = 0;
    const SETTLING: u8 = 1;
    const SETTLED: u8 = 2;

    /// The run is in progress: the worker holds its turn and a provider slot.
    fn is_running(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::RUNNING
    }
    /// The worker has not settled its discussion's follow-ups yet.
    fn awaits_settlement(&self) -> bool {
        self.0.load(Ordering::Acquire) != Self::SETTLED
    }
    fn settling(&self) {
        self.0.store(Self::SETTLING, Ordering::Release);
    }
    fn settled(&self) {
        self.0.store(Self::SETTLED, Ordering::Release);
    }
}
/// Commands that are running now and would be interrupted by closing.
#[derive(Default)]
struct InFlight {
    submissions: HashSet<String>,
    refinements: usize,
}
/// Removes its in-flight entry when the command returns, also by unwinding.
pub(crate) struct InFlightGuard<'a> {
    runtime: &'a AgentRuntime,
    submission: Option<String>,
}
impl AgentRuntime {
    /// Records a running prompt refinement until the guard drops.
    pub(crate) fn begin_refinement(&self) -> InFlightGuard<'_> {
        recover_lock(&self.in_flight).refinements += 1;
        InFlightGuard {
            runtime: self,
            submission: None,
        }
    }
    /// Records a running submission until the guard drops.
    fn begin_submission(&self, submission_id: &str) -> InFlightGuard<'_> {
        recover_lock(&self.in_flight)
            .submissions
            .insert(submission_id.to_owned());
        InFlightGuard {
            runtime: self,
            submission: Some(submission_id.to_owned()),
        }
    }
    /// The running submissions and the number of running refinements.
    fn in_flight(&self) -> (Vec<String>, usize) {
        let in_flight = recover_lock(&self.in_flight);
        let mut submissions: Vec<String> = in_flight.submissions.iter().cloned().collect();
        submissions.sort();
        (submissions, in_flight.refinements)
    }
}
impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        let mut in_flight = recover_lock(&self.runtime.in_flight);
        match &self.submission {
            Some(id) => {
                in_flight.submissions.remove(id);
            }
            None => in_flight.refinements = in_flight.refinements.saturating_sub(1),
        }
    }
}
impl Drop for AgentRuntime {
    /// Cancels every live worker and joins those that stop within [`SHUTDOWN_JOIN_BOUND`], also
    /// after a panic poisoned the map (SPEC-008 T1.17, a deviation from SPEC-007 F-04's
    /// unbounded join).
    ///
    /// A worker still running after the bound is detached with a diagnostic instead of blocking
    /// the caller's drop forever. It never writes against a released store: each worker holds its
    /// own reference to the core state, so the store and the data-directory lock stay held until
    /// it exits, and [`Workbench::close`] refuses to release them while a worker is stopping.
    fn drop(&mut self) {
        self.stop_and_join_workers();
    }
}
impl AgentRuntime {
    /// Whether the owning workbench is closing; see the type's documentation.
    pub(crate) fn is_closing(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    /// Marks the runtime closing inside the writer section (when the store still has one), so
    /// every follow-up settlement after it sees the flag before it admits anything.
    pub(crate) fn begin_closing(&self, core: &crate::CoreState) {
        let _writer = core.writer().ok();
        self.closing.store(true, Ordering::Release);
    }

    /// Cancels every live worker, including one that only settles follow-ups and one a settlement
    /// launched meanwhile, and joins those that stop within [`SHUTDOWN_JOIN_BOUND`]. The map is
    /// never held during a join (a settling worker takes it). Must not run on a worker thread;
    /// the owning workbench's drop and the runtime's own drop call it.
    pub(crate) fn stop_and_join_workers(&self) {
        let started = Instant::now();
        loop {
            let finished: Vec<ActiveRun> = {
                let mut active = recover_lock(&self.active);
                for run in active.values() {
                    run.cancellation.cancel();
                }
                let ids: Vec<String> = active
                    .iter()
                    .filter(|(_, run)| run.worker.is_finished())
                    .map(|(id, _)| id.clone())
                    .collect();
                ids.iter().filter_map(|id| active.remove(id)).collect()
            };
            for run in finished {
                // A worker panic was already contained and recorded by its run; nothing to add.
                let _ = run.worker.join();
            }
            if recover_lock(&self.active).is_empty() || started.elapsed() >= SHUTDOWN_JOIN_BOUND {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // A worker still running after the bound is detached with a diagnostic.
        let detached = {
            let mut active = recover_lock(&self.active);
            let count = active.len();
            active.clear();
            count
        };
        if detached > 0 {
            crate::diagnostics_log::warning(
                "agent.shutdown",
                format_args!(
                    "{detached} provider worker(s) did not stop within {} s and were detached; local data stays locked until they exit.",
                    SHUTDOWN_JOIN_BOUND.as_secs()
                ),
            );
        }
    }
}

/// One admission request for a provider turn (Ask, Parallel sessions edit, worker handoff, or a
/// queued job at dispatch).
#[derive(Clone)]
struct CapturedRequest<'a> {
    pub conversation_id: &'a str,
    pub run_id: &'a str,
    pub expected_message_version: i64,
    pub refinement_proposal_id: Option<&'a str>,
    pub action: (AgentActionIntent, &'a str),
    /// The frozen input of a queued job being dispatched; `None` freezes a new admission.
    pub queued: Option<capture::FrozenInput>,
}

/// The inputs of a new admission read without the writer: the capture context (repository walk,
/// templates) and the choice inputs (Settings defaults, cached discovery). Their errors surface
/// only if the admission needs them, so an identical retry still replays its stored run.
struct TurnPreparation {
    context: Result<capture::AdmissionContext, WorkbenchError>,
    choice: Result<choice::PreparedChoice, WorkbenchError>,
    /// Set for an automatic fix (`corrections`), applied to the frozen input at admission.
    correction: Option<corrections::Correction>,
    /// Phone-originated turns must freeze the provider approval mode as Ask, regardless of the
    /// mutable provider default or discussion override read during preparation.
    force_ask: bool,
}
impl TurnPreparation {
    fn prepare(
        core: &crate::CoreState,
        context: Result<capture::AdmissionContext, WorkbenchError>,
        explicit: Option<AgentChoice>,
    ) -> Self {
        let working_directory = context
            .as_ref()
            .ok()
            .map(|context| context.working_directory().to_owned());
        let choice = choice::PreparedChoice::prepare(core, explicit, working_directory.as_deref());
        #[cfg(test)]
        companion::tests::meanwhile();
        Self {
            context,
            choice,
            correction: None,
            force_ask: false,
        }
    }

    /// Caps a prepared turn at the existing Ask admission policy for the phone boundary.
    fn force_ask(mut self) -> Self {
        self.force_ask = true;
        self
    }
}

/// The outcome of [`Workbench::admit_captured`] inside the caller's transaction.
enum Admitted {
    /// The run identity was already admitted with the same request; nothing was written.
    Existing(Box<AgentRun>),
    /// A new run was written; start it with [`Workbench::launch`] after the commit.
    Pending(Box<PendingStart>),
}
/// A committed admission whose worker has not started yet.
struct PendingStart {
    run: AgentRun,
    frozen: capture::FrozenInput,
    lease: ownership::RunLease,
    lane: RunLane,
    /// The run answers only (an Answer action).
    answer: bool,
    /// Who owns the workspace the run holds; `None` for a project discussion's run, which has
    /// none (SPEC-016 REQ-100.8).
    workspace_owner: Option<workspace::WorkspaceOwner>,
    /// Whether the run's agent edits the specification folder in place (SPEC-035 D5); it then
    /// holds no workspace.
    in_place: bool,
    /// The workspace of the discussion's context this admission ended ([`end_unusable_context`]),
    /// whose folder goes after the commit.
    ended_context: Option<String>,
}
impl PendingStart {
    fn run(&self) -> &AgentRun {
        &self.run
    }
}

impl Workbench {
    /// Reads the saved personal selection without discovering or starting a provider process.
    pub fn agent_configuration(&self) -> Result<Option<AgentConfiguration>, WorkbenchError> {
        persistence::configuration(&self.writer()?.store)
    }

    /// Latest settled provider models; reads metadata only and starts nothing.
    pub(crate) fn discovered_models(&self) -> Vec<AgentModel> {
        self.agents.latest_discovery.models()
    }

    #[cfg(test)]
    pub(crate) fn record_test_models(&self, models: Vec<AgentModel>) {
        self.agents
            .latest_discovery
            .record_test_models(models, self.core.changes());
    }

    /// The switches a provider spawn applies now (Codex's integrations and the shared switches),
    /// which Settings shows and diagnostics report; they exist whether or not a default model was
    /// saved. Reads the settings file only.
    pub fn session_switches(&self) -> Result<SessionSwitches, WorkbenchError> {
        Ok(persistence::settings(&self.writer()?.store)?.session_switches())
    }

    /// Saves one switch in the section that holds it, keeping every other setting, and returns the
    /// switches as saved. It needs no default model and starts no discovery; newly started
    /// provider processes use it and running ones keep theirs. Publishes
    /// [`crate::ChangeKind::SettingsChanged`].
    pub fn save_session_switch(
        &self,
        switch: SessionSwitch,
        enabled: bool,
    ) -> Result<SessionSwitches, WorkbenchError> {
        let state = self.writer()?;
        let saved = persistence::save_session_switch(&state.store, switch, enabled)?;
        state.publish_settings_changed(SettingsArea::Agent)?;
        Ok(saved)
    }

    /// Explicit setup discovers supported models without starting a model turn.
    pub fn discover_agent(&self) -> Result<AgentSetup, WorkbenchError> {
        self.discover_agent_with_cancellation(&Cancellation::new())
    }

    /// [`Self::discover_agent`] with caller-owned cancellation. A cancelled discovery returns
    /// [`WorkbenchError::Cancelled`] instead of an unavailable setup. Discovery uses the saved
    /// integration switches (F-03) and its result is cached for later turns and is the latest
    /// setup windows adopt ([`Self::latest_agent_setup`]).
    ///
    /// `available` and `diagnostic` describe Codex discovery; `models` lists
    /// the models of every registered provider in one selector (D22, SCN-235); `providers`
    /// reports every provider's installation, sign-in and where its models came from (SPEC-021
    /// REQ-139, REQ-140.2). The providers are discovered at once, so the discovery takes as long
    /// as the slowest one ([`Self::discover_provider`]).
    pub fn discover_agent_with_cancellation(
        &self,
        cancellation: &Cancellation,
    ) -> Result<AgentSetup, WorkbenchError> {
        self.discover_agent_read(self.agents.latest_discovery.next_read(), cancellation)
    }

    /// Uses the order reserved by the manual refresh or scheduled launch.
    fn discover_agent_read(
        &self,
        read: u64,
        cancellation: &Cancellation,
    ) -> Result<AgentSetup, WorkbenchError> {
        cancellation.check()?;
        let _temporary_files = self.temporary_files_lease()?;
        let settings = persistence::settings_at(self.core.directory())?;
        let directory = self.agent_setup_directory()?;
        let providers = self.discover_providers(
            read,
            ProviderKind::offered(),
            &settings,
            &directory,
            cancellation,
        )?;
        cancellation.check()?;
        Ok(self.agents.latest_discovery.record(
            read,
            providers,
            settings.configuration()?,
            self.core.changes(),
        ))
    }

    /// Collects only the providers whose current facts are still needed for this snapshot.
    fn discover_providers(
        &self,
        read: u64,
        providers: impl Iterator<Item = ProviderKind>,
        settings: &persistence::ProviderSettings,
        directory: &Path,
        cancellation: &Cancellation,
    ) -> Result<Vec<(ProviderStatus, Vec<AgentModel>)>, WorkbenchError> {
        std::thread::scope(|scope| {
            let running: Vec<_> = providers
                .map(|provider| {
                    scope.spawn(move || {
                        self.discover_provider(
                            read,
                            provider,
                            settings,
                            directory,
                            Freshness::Refresh,
                            cancellation,
                        )
                    })
                })
                .collect();
            running
                .into_iter()
                .map(|thread| {
                    thread
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        })
    }

    /// Check again (SPEC-021 REQ-134.3): reads one provider's program, version, sign-in and
    /// models again and returns its status. Starts only that provider's checks (Codex's
    /// metadata app-server, Claude Code's `--version`, `auth status` and model discovery), never a
    /// turn, and nothing while it is turned off. The latest setup windows adopt gets the new facts
    /// in place of that provider's earlier ones; the other providers' are kept. Cancellable
    /// through `cancellation`.
    pub fn check_provider(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        self.read_provider_again(provider, Freshness::Refresh, cancellation)
    }

    /// The refresh a window's return to the foreground starts (SPEC-021 REQ-135.3): reads one
    /// provider's program, version and sign-in again, as [`Self::check_provider`] does, but keeps
    /// the models a discovery of the same program already listed (Claude Code's model discovery
    /// runs only when none is cached; Codex lists its models on the same process that reports its
    /// sign-in). Cancellable through `cancellation`.
    pub fn refresh_sign_in(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        self.read_provider_again(provider, Freshness::Cached, cancellation)
    }

    /// Discovers `provider` again with `freshness` and puts its facts in the latest setup in
    /// place of its earlier ones.
    fn read_provider_again(
        &self,
        provider: ProviderKind,
        freshness: Freshness,
        cancellation: &Cancellation,
    ) -> Result<ProviderStatus, WorkbenchError> {
        cancellation.check()?;
        let read = self.agents.latest_discovery.next_read();
        let _temporary_files = self.temporary_files_lease()?;
        let settings = persistence::settings_at(self.core.directory())?;
        let directory = self.agent_setup_directory()?;
        let configuration = settings.configuration()?;
        let (status, models) = self.discover_provider(
            read,
            provider,
            &settings,
            &directory,
            freshness,
            cancellation,
        )?;
        cancellation.check()?;
        let latest = &self.agents.latest_discovery;
        let (checked, needs_setup) = latest.update(
            read,
            status,
            Some((models, configuration.clone())),
            self.core.changes(),
        );
        if !needs_setup {
            return Ok(checked);
        }
        let others = ProviderKind::offered().filter(|other| *other != provider);
        let found = self.discover_providers(read, others, &settings, &directory, cancellation)?;
        cancellation.check()?;
        let setup = latest.record(read, found, configuration, self.core.changes());
        Ok(setup
            .providers
            .into_iter()
            .find(|entry| entry.provider == provider)
            .expect("the first full setup retains the checked provider"))
    }

    /// The folder discovery and status checks run in, created when missing.
    fn agent_setup_directory(&self) -> Result<std::path::PathBuf, WorkbenchError> {
        let directory = self.core.directory().join("agent-setup");
        std::fs::create_dir_all(&directory)?;
        Ok(crate::platform::canonicalize(&directory)?)
    }

    /// One provider's discovery in `directory` with the saved `settings`: its status and the
    /// models it lists. A turned-off provider is not resolved or started and lists none. The
    /// caller holds the temporary-files lease.
    ///
    /// Codex lists its models and reports its sign-in on one metadata app-server, whatever
    /// `freshness` says. Claude Code reports its version and sign-in through its program and lists
    /// the models its program discovers, from the cache when `freshness` allows it; when that
    /// fails they are its curated list (SPEC-021 D7).
    fn discover_provider(
        &self,
        read: u64,
        provider: ProviderKind,
        settings: &persistence::ProviderSettings,
        directory: &Path,
        freshness: Freshness,
        cancellation: &Cancellation,
    ) -> Result<(ProviderStatus, Vec<AgentModel>), WorkbenchError> {
        provider.require_available()?;
        match provider {
            ProviderKind::Codex => self.discover_codex(read, settings, directory, cancellation),
            ProviderKind::ClaudeCode => self.core.claude_models().for_status(
                read,
                providers::claude::executable::status(
                    &settings.claude,
                    directory,
                    cancellation,
                    self.core.claude_models(),
                )?,
                directory,
                freshness,
                cancellation,
            ),
            ProviderKind::Antigravity => providers::antigravity::discover(
                &self.core,
                &settings.antigravity,
                directory,
                cancellation,
            ),
            ProviderKind::OpenCode => providers::opencode::discover(
                &self.core,
                &settings.opencode,
                directory,
                cancellation,
            ),
            #[cfg(test)]
            ProviderKind::Fake => Ok((
                ProviderStatus::new(
                    provider,
                    true,
                    None,
                    None,
                    InstallState::Ready,
                    SignInState::NotRequired,
                ),
                providers::fake::models(),
            )),
        }
    }

    /// Codex's part of a discovery: resolves its executable, asks it for its models and its
    /// sign-in, records the models in the provider cache for the saved default configuration and
    /// reports its installation. A Codex that definitely reports no sign-in is `NotSignedIn`; an
    /// unread sign-in does not block it.
    fn discover_codex(
        &self,
        read: u64,
        settings: &persistence::ProviderSettings,
        directory: &Path,
        cancellation: &Cancellation,
    ) -> Result<(ProviderStatus, Vec<AgentModel>), WorkbenchError> {
        if !settings.codex.enabled {
            return Ok((ProviderStatus::disabled(ProviderKind::Codex), Vec::new()));
        }
        let executable = persistence::codex_executable(&settings.codex)?;
        let discovery = providers::codex::policy::discover_with_sign_in(
            &executable,
            directory,
            directory,
            &settings.session_switches(),
            &cancellation.into(),
        );
        if cancellation.is_cancelled() {
            return Err(Cancellation::cancelled());
        }
        let executable_path = executable.to_string_lossy().into_owned();
        Ok(match discovery {
            Ok((result, sign_in)) => {
                let models = if let Some(configuration) = settings.configuration()? {
                    self.core.provider_cache().record_discovery(
                        read,
                        &configuration,
                        directory,
                        result.models,
                    )?
                } else {
                    result.models
                };
                let status = ProviderStatus::answered(
                    ProviderKind::Codex,
                    executable_path,
                    result.version,
                    sign_in,
                );
                (status, models)
            }
            Err(error) => {
                let installed = executable.is_file();
                let status = ProviderStatus::new(
                    ProviderKind::Codex,
                    true,
                    installed.then_some(executable_path),
                    None,
                    if installed {
                        InstallState::Unavailable {
                            reason: error.to_string(),
                        }
                    } else {
                        InstallState::NotInstalled
                    },
                    SignInState::Unknown {
                        reason: "ChatGPT did not start, so its sign-in was not read.".into(),
                    },
                );
                (status, Vec::new())
            }
        })
    }

    /// Validates `defaults` against its provider's models before saving it as the default model
    /// (for Codex, an actual discovery with the saved executable and switches). Active runs keep
    /// their capture. This Settings command and the other Settings saves are the only writers of
    /// `settings.toml`; turns never write it (A-03). A model of a provider that is turned off is
    /// refused before that provider starts.
    pub fn configure_agent(&self, defaults: InlineChatDefaults) -> Result<(), WorkbenchError> {
        defaults.validate()?;
        defaults.model.provider.require_available()?;
        let read = self.agents.latest_discovery.next_read();
        let settings = persistence::settings_at(self.core.directory())?;
        match defaults.model.provider {
            ProviderKind::Codex => {
                providers::codex::executable::require_enabled(&settings.codex)?;
                let configuration = settings.configuration_for(&defaults)?;
                let _temporary_files = self.temporary_files_lease()?;
                let directory = self.agent_setup_directory()?;
                let discovery = providers::codex::policy::discover(
                    Path::new(&configuration.executable_path),
                    &directory,
                    &directory,
                    &configuration.switches(),
                    &(&Cancellation::new()).into(),
                )?;
                choice::validate_selection(
                    &defaults.model,
                    &defaults.reasoning_effort,
                    &discovery.models,
                )?;
                self.save_default_model(&defaults)?;
                self.core.provider_cache().record_discovery(
                    read,
                    &configuration,
                    &directory,
                    discovery.models,
                )?;
            }
            ProviderKind::ClaudeCode | ProviderKind::OpenCode | ProviderKind::Antigravity => {
                let provider = defaults.model.provider;
                if !settings.program(provider)?.enabled {
                    if provider == ProviderKind::ClaudeCode {
                        return Err(providers::claude::executable::refusal(
                            &InstallState::Disabled,
                        ));
                    }
                    return Err(unavailable(&format!(
                        "{} is turned off. Turn it on in Settings.",
                        provider.display_name()
                    )));
                }
                let known = if provider == ProviderKind::ClaudeCode {
                    self.core.claude_models().known(&settings.claude)
                } else {
                    None
                };
                let models = match known {
                    Some(known) => known.models(),
                    None => {
                        let _temporary_files = self.temporary_files_lease()?;
                        self.discover_provider(
                            read,
                            provider,
                            &settings,
                            &self.agent_setup_directory()?,
                            Freshness::Cached,
                            &Cancellation::new(),
                        )?
                        .1
                    }
                };
                choice::validate_selection(&defaults.model, &defaults.reasoning_effort, &models)?;
                self.save_default_model(&defaults)?;
            }
            #[cfg(test)]
            ProviderKind::Fake => {
                choice::validate_selection(
                    &defaults.model,
                    &defaults.reasoning_effort,
                    &providers::fake::models(),
                )?;
                self.save_default_model(&defaults)?;
            }
        }
        Ok(())
    }

    /// `provider`'s saved program settings (SPEC-021 REQ-139.2): whether it is turned on and the
    /// executable the person chose (`None` for detection). Reads the file only; nothing starts.
    pub fn provider_program(
        &self,
        provider: ProviderKind,
    ) -> Result<ProviderProgram, WorkbenchError> {
        persistence::settings_at(self.core.directory())?.program(provider)
    }

    /// Saves whether `provider` is on and its executable, keeping every other setting, and returns
    /// what was saved. A saved path must be absolute; it is checked when the provider's status is
    /// read or a turn starts. Turning a provider off does not change saved model choices that name
    /// its models: their turns are refused until it is turned on again. Publishes
    /// [`crate::ChangeKind::SettingsChanged`], and marks the provider's held account limits stale
    /// with [`crate::ChangeKind::ProviderLimitsChanged`].
    pub fn save_provider_program(
        &self,
        provider: ProviderKind,
        program: ProviderProgram,
    ) -> Result<ProviderProgram, WorkbenchError> {
        provider.require_available()?;
        if let Some(path) = &program.executable_path
            && (path.len() > 4096 || !Path::new(path).is_absolute())
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "Choose an absolute path to the {} program, or leave the path empty to find it automatically.",
                provider.id()
            )));
        }
        let state = self.writer()?;
        persistence::save_program(&state.store, provider, &program)?;
        state.publish_settings_changed(SettingsArea::Agent)?;
        drop(state);
        self.limits_settings_changed(provider);
        Ok(program)
    }

    /// Whether `provider`'s turns may use the web (SPEC-026 D6): Codex's web search, Claude Code's
    /// web search and fetch tools. On unless turned off. Reads the settings file only.
    pub fn provider_web_access(&self, provider: ProviderKind) -> Result<bool, WorkbenchError> {
        persistence::settings_at(self.core.directory())?.web_access(provider)
    }

    /// Saves whether `provider`'s turns may use the web, keeping every other setting. The next
    /// turn uses it; a running turn keeps its tools, and a context continues either way.
    /// Publishes [`crate::ChangeKind::SettingsChanged`].
    pub fn save_provider_web_access(
        &self,
        provider: ProviderKind,
        enabled: bool,
    ) -> Result<(), WorkbenchError> {
        provider.require_available()?;
        let state = self.writer()?;
        persistence::save_web_access(&state.store, provider, enabled)?;
        state.publish_settings_changed(SettingsArea::Agent)
    }

    /// `provider`'s default mode (`[provider.*] mode`, Ask until Settings chooses another) and the
    /// modes it offers, in menu order. A discussion that does not choose its own mode follows the
    /// default of its model's provider. Reads the settings file only.
    pub fn provider_mode(&self, provider: ProviderKind) -> Result<ProviderModes, WorkbenchError> {
        let mode = persistence::settings_at(self.core.directory())?.mode(provider);
        Ok(ProviderModes::new(provider, mode))
    }

    /// Saves `provider`'s default mode, keeping every other setting. The next turn of every
    /// discussion that follows the default uses it; a running turn keeps its mode. A mode the
    /// provider does not offer (auto review for OpenCode) is refused with
    /// [`WorkbenchError::InvalidInput`]. Publishes [`crate::ChangeKind::SettingsChanged`].
    pub fn save_provider_mode(
        &self,
        provider: ProviderKind,
        mode: AgentMode,
    ) -> Result<(), WorkbenchError> {
        provider.require_available()?;
        let state = self.writer()?;
        persistence::save_mode(&state.store, provider, mode)?;
        state.publish_settings_changed(SettingsArea::Agent)
    }

    /// Marks the provider's held account limits stale after its settings were saved, since they
    /// may belong to another executable or account, and lets the next opened usage view read again
    /// (SPEC-012 D4, R5.4).
    fn limits_settings_changed(&self, provider: ProviderKind) {
        if self.core.provider_limits().settings_changed(provider) {
            limits::publish(&self.core, provider);
        }
    }

    /// Writes the validated default model and announces it.
    fn save_default_model(&self, defaults: &InlineChatDefaults) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        persistence::save_default_model(&state.store, defaults)?;
        state.publish_settings_changed(SettingsArea::Agent)
    }
    /// Admits an explicit action from a posted human comment and the displayed conversation revision.
    /// Returns Preparing/Pending after freezing its input; owned source capture continues off-lock.
    /// Ordered requests coalesce a waiting session and refresh its authorized context at dispatch.
    /// Other actions freeze their posted versions; an admitted UUID retry retains its original outcome.
    ///
    /// The provider choice is the discussion's saved composer model, else the Settings defaults;
    /// see [`Self::begin_agent_action_with_choice`].
    pub fn begin_agent_action(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        trigger_message_id: &str,
        intent: AgentActionIntent,
        refinement_proposal_id: Option<&str>,
    ) -> Result<AgentRun, WorkbenchError> {
        self.begin_agent_action_with_choice(
            conversation_id,
            run_id,
            expected_message_version,
            trigger_message_id,
            intent,
            refinement_proposal_id,
            None,
        )
    }

    /// [`Self::begin_agent_action`] with an explicit per-turn [`AgentChoice`], resolved and frozen
    /// in the admission (REQ-054.2; precedence in the `choice` module). A retry of an admitted
    /// identity returns the stored run and never changes its frozen choice.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_agent_action_with_choice(
        &self,
        conversation_id: &str,
        run_id: &str,
        expected_message_version: i64,
        trigger_message_id: &str,
        intent: AgentActionIntent,
        refinement_proposal_id: Option<&str>,
        choice: Option<AgentChoice>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(trigger_message_id)?;
        if let Some(id) = refinement_proposal_id {
            crate::conversations::valid_id(id)?;
            if intent != AgentActionIntent::RequestEdit {
                return Err(WorkbenchError::InvalidInput(
                    "Only Request edit can refine a proposal.".into(),
                ));
            }
        }
        {
            let state = self.writer()?;
            if let Some(run) = persistence::load(&state.store.connection, run_id)? {
                let identity = capture::identity(&state, &run)?;
                if run.conversation_id != conversation_id
                    || run.captured_message_version != expected_message_version
                    || identity.action.intent != intent
                    || identity.action.trigger_message_id != trigger_message_id
                    || identity.selected_refinement_proposal_id.as_deref() != refinement_proposal_id
                {
                    return Err(WorkbenchError::Conflict(
                        "This identity belongs to another captured request.".into(),
                    ));
                }
                return Ok(run);
            }
        }
        // A project discussion never enters an editing queue (SPEC-014 §2); its admission
        // refuses Agent mode with the typed error.
        let in_project = {
            let reads = self.core.reads()?;
            crate::conversations::required_conversation(&reads, conversation_id)?
                .project_id
                .is_some()
        };
        let mode = if !in_project {
            Some(
                self.editing_activity_for_conversation(conversation_id)?
                    .effective_mode,
            )
        } else {
            None
        };
        // An ask is never queued: it runs now, beside the discussion's turn when one is in
        // progress or queued (`asks`).
        if intent != AgentActionIntent::Answer
            && (mode == Some(scheduling::EditingMode::SingleWorker)
                || (intent == AgentActionIntent::RequestEdit
                    && mode == Some(scheduling::EditingMode::SequentialSessions)))
        {
            return self.enqueue_editing_action_with_choice(
                conversation_id,
                run_id,
                expected_message_version,
                trigger_message_id,
                refinement_proposal_id,
                None,
                choice,
                intent,
            );
        }
        self.begin_captured_action(
            CapturedRequest {
                conversation_id,
                run_id,
                expected_message_version,
                refinement_proposal_id,
                action: (intent, trigger_message_id),
                queued: None,
            },
            choice,
        )
    }

    /// Reads explicit action attribution without starting a provider.
    pub fn agent_action(&self, run_id: &str) -> Result<AgentAction, WorkbenchError> {
        let state = self.writer()?;
        let run = persistence::load(&state.store.connection, run_id)?
            .ok_or_else(|| unavailable("Agent run is unavailable."))?;
        Ok(capture::identity(&state, &run)?.action)
    }

    /// Admits one provider turn in its own transaction and starts its worker.
    fn begin_captured_action(
        &self,
        request: CapturedRequest<'_>,
        choice: Option<AgentChoice>,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(request.run_id)?;
        if request.queued.is_some() {
            return self.begin_action_once(request, choice);
        }
        self.before_automatic_runs(|| self.begin_action_once(request.clone(), choice.clone()))
    }

    fn begin_action_once(
        &self,
        request: CapturedRequest<'_>,
        choice: Option<AgentChoice>,
    ) -> Result<AgentRun, WorkbenchError> {
        self.await_ended_turns(request.conversation_id)?;
        // Prepare without the writer: a new capture's repository walk, templates and choices.
        let preparation = request.queued.is_none().then(|| {
            TurnPreparation::prepare(
                &self.core,
                capture::AdmissionContext::prepare(&self.core, request.conversation_id),
                choice,
            )
        });
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if let Some(target) = request
            .queued
            .as_ref()
            .and_then(capture::FrozenInput::correction_target)
            && !crate::review::correction_target_is_open(&transaction, target)?
        {
            let specification_id = scheduling::withdraw_unstarted_job(
                &transaction,
                request.run_id,
                "The change this automatic fix was queued for is no longer current",
                true,
            )?;
            let run = persistence::load(&transaction, request.run_id)?.ok_or_else(|| {
                WorkbenchError::RecoveryRequired("The withdrawn automatic fix has no run.".into())
            })?;
            transaction.commit()?;
            persistence::publish_run(&state, request.run_id)?;
            scheduling::publish_editing(&state, &specification_id)?;
            return Ok(run);
        }
        match self.admit_captured(&state, &transaction, request, preparation)? {
            Admitted::Existing(run) => Ok(*run),
            Admitted::Pending(pending) => {
                transaction.commit()?;
                persistence::publish_run(&state, &pending.run.run_id)?;
                self.launch(state, *pending)
            }
        }
    }

    /// Writes one provider admission inside the caller's open `BEGIN IMMEDIATE` transaction on
    /// `state`'s writer: capacity and discussion fences, the frozen input (with the resolved
    /// per-turn choice) and the reservation. Commits nothing; the caller commits and then calls
    /// [`Self::launch`] for [`Admitted::Pending`]. `preparation` is required for a new admission
    /// and unused for a queued dispatch.
    fn admit_captured(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        request: CapturedRequest<'_>,
        preparation: Option<TurnPreparation>,
    ) -> Result<Admitted, WorkbenchError> {
        let CapturedRequest {
            conversation_id,
            run_id,
            expected_message_version,
            refinement_proposal_id,
            action: action_request,
            queued,
        } = request;
        crate::conversations::deletion::require_live(transaction, conversation_id)?;
        if let Some(run) = persistence::load(transaction, run_id)?
            && run.status != AgentRunStatus::Queued
        {
            let identity = capture::identity(state, &run)?;
            if (
                identity.action.intent,
                identity.action.trigger_message_id.as_str(),
            ) != action_request
                || run.conversation_id != conversation_id
                || run.captured_message_version != expected_message_version
                || identity.selected_refinement_proposal_id.as_deref() != refinement_proposal_id
            {
                return Err(WorkbenchError::Conflict(
                    "This agent request identity belongs to another captured submission.".into(),
                ));
            }
            return Ok(Admitted::Existing(Box::new(run)));
        }
        let (editing_worker, answers_by_itself): (bool, bool) = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE id=?1 AND mode='SingleWorker'),
                 EXISTS(SELECT 1 FROM agent_reservations r JOIN exchange_turns x ON x.run_id=r.run_id
                     WHERE r.conversation_id=?2)",
            [run_id, conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        // An automatic answer holds the discussion's turn only until the person asks for something.
        let turn_is_the_persons = if answers_by_itself {
            companion::require_none(transaction, |run| run.is_turn_of(conversation_id))
        } else {
            Ok(())
        };
        // A new ask waits for an ask already in progress (as a follow-up), and runs in its own
        // context beside the discussion's turn when that turn is in progress or queued.
        let personal_answer = action_request.0 == AgentActionIntent::Answer && !editing_worker;
        if personal_answer
            && turn_is_the_persons.is_ok()
            && asks::in_progress(transaction, conversation_id, None)?
        {
            return Err(asks::ask_in_progress());
        }
        let side_ask = personal_answer
            && queued.is_none()
            && asks::runs_beside_turn(transaction, conversation_id)?;
        let lane = if side_ask {
            RunLane::Ask
        } else if editing_worker {
            RunLane::Worker
        } else {
            RunLane::Turn
        };
        let admitted_conversation =
            crate::conversations::required_conversation(transaction, conversation_id)?;
        // A guest's owner-only discussion takes no edit (SPEC-018 REQ-116.5), before anything
        // else about the turn is judged.
        if action_request.0 == AgentActionIntent::RequestEdit {
            crate::conversations::require_edit_allowed(transaction, &admitted_conversation)?;
        }
        let admitted_owner = admitted_conversation.owner()?;
        require_startable(state, transaction, &admitted_owner)?;
        if let DiscussionOwner::Specification { specification_id } = &admitted_owner
            && action_request.0 == AgentActionIntent::RequestEdit
        {
            scheduling::generation(state, specification_id)?;
            if queued.is_none() {
                scheduling::require_editing_admission(&state.store, specification_id)?;
                let parallel: bool = transaction.query_row(
                    "SELECT effective_mode='ParallelSessions' FROM editing_specs WHERE specification_id=?1",
                    [specification_id], |row| row.get(0),
                )?;
                if !parallel {
                    return Err(WorkbenchError::Conflict("The session run mode changed before this request was admitted. Retry the retained request to use the selected mode.".into()));
                }
            }
        }
        // Nothing is stopped for a request that is refused anyway.
        if admitted_conversation.message_version == expected_message_version {
            turn_is_the_persons?;
        }
        let (admitted_specification, admitted_project) = admitted_owner.columns();
        let lease=ownership::RunLease::acquire(&state.store.directory,run_id)?.ok_or_else(|| unavailable("This run identity is currently being admitted by another owner. Retry the same request."))?;
        if !self.has_agent_capacity(transaction)? {
            return Err(capacity_reached());
        }
        // The discussion's turn, the Single worker's run and an ask beside the turn each hold
        // their own slot of the discussion; Compact now also holds the turn's (`compaction`).
        let busy = if lane == RunLane::Turn {
            match asks::discussion_busy(transaction, &self.agents.compactions, conversation_id)? {
                Some(asks::DiscussionBusy::Compacting) => return Err(compaction::compacting()),
                busy => busy.is_some(),
            }
        } else {
            transaction.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1 AND editing_worker=?2 AND ask=?3)",
                params![conversation_id, editing_worker, side_ask],
                |row| row.get(0),
            )?
        };
        if busy {
            return Err(WorkbenchError::Conflict(
                "This discussion already has an active agent turn.".into(),
            ));
        }
        {
            // Lock order: writer, then the lifecycle map. Admissions serialize on the writer, and
            // the reservation written below fences capacity once committed.
            let mut active = recover_lock(&self.agents.active);
            active.retain(|_, run| !run.worker.is_finished());
            // A worker whose run ended and that only settles its discussion's follow-ups holds
            // neither a turn nor a provider slot; its settlement may start the next turn.
            if active.values().any(|run| {
                run.phase.is_running() && run.conversation_id == conversation_id && run.lane == lane
            }) {
                return Err(WorkbenchError::Conflict("This discussion already has an agent turn in progress. Its next turn starts when this one ends.".into()));
            }
        }
        let queued_dispatch = queued.is_some();
        let mut ended_context = None;
        let frozen = match (queued, preparation) {
            (Some(mut input), _) => {
                scheduling::require_dispatch(state, run_id)?;
                if approvals::is_phone_origin_for_message(&*transaction, action_request.1)? {
                    input.force_phone_approval();
                }
                if !editing_worker {
                    input.refresh_queued_session(state)?;
                    ended_context = end_unusable_context(
                        transaction,
                        conversation_id,
                        run_id,
                        &input.configuration.model,
                    )?;
                }
                input
            }
            (
                None,
                Some(TurnPreparation {
                    context,
                    choice,
                    correction,
                    force_ask,
                }),
            ) => {
                let saved = crate::conversations::preferences::for_conversation(
                    transaction,
                    conversation_id,
                )?
                .model;
                let configuration = choice?.resolve(saved.as_ref(), None)?;
                // Before the capture, which reads what the open context was already sent. An
                // ask beside the turn leaves the discussion's context alone.
                if lane == RunLane::Turn {
                    ended_context = end_unusable_context(
                        transaction,
                        conversation_id,
                        run_id,
                        &configuration.model,
                    )?;
                }
                let mut frozen = capture::freeze_prepared(
                    state,
                    conversation_id,
                    expected_message_version,
                    &configuration,
                    refinement_proposal_id,
                    action_request,
                    context,
                    !side_ask,
                    force_ask,
                )?;
                frozen.correct(correction);
                frozen
            }
            (None, None) => {
                return Err(WorkbenchError::RecoveryRequired(
                    "A new agent admission has no prepared context.".into(),
                ));
            }
        };
        let mut frozen = frozen;
        let configuration = frozen.configuration.clone();
        configuration
            .model
            .provider
            .require_action(action_request.0, editing_worker)?;
        if queued_dispatch {
            let input = serde_json::to_string(&frozen)?;
            transaction.execute(
                "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
                params![run_id, input, crate::files::digest(input.as_bytes())],
            )?;
        }
        let context_id = if side_ask {
            // A short-lived context of its own, never resumed: the ask's new provider session
            // receives the whole discussion.
            uuid::Uuid::new_v4().to_string()
        } else if let Some(context) = scheduling::worker_context(state, run_id, &configuration)? {
            context
        } else {
            // A closed context (SPEC-016 D14) counts as absent: the turn starts a fresh one.
            transaction
                .query_row(
                    "SELECT context_id FROM agent_contexts
                     WHERE conversation_id=?1 AND closed_reason IS NULL",
                    [conversation_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
        };
        if lane == RunLane::Turn {
            // A closed context's workspace record goes with it; storage maintenance removes the
            // folder.
            if let Some(closed) = transaction
                .query_row(
                    "SELECT context_id FROM agent_contexts
                     WHERE conversation_id=?1 AND closed_reason IS NOT NULL",
                    [conversation_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            {
                workspace::forget(transaction, &closed)?;
            }
            // Keeps an open context and replaces a closed one; the closed context's continuity
            // record stays as evidence.
            transaction.execute(
                "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)
                 ON CONFLICT(conversation_id) DO UPDATE SET context_id=excluded.context_id,
                     provider_thread_id=NULL,closed_reason=NULL
                 WHERE agent_contexts.closed_reason IS NOT NULL",
                params![conversation_id, context_id],
            )?;
        }
        // A side chat's turn names its parent's workspace, and one that starts its context
        // decides how, once (SPEC-033 REQ-255). A queued input is written again with it.
        // A fork's first own turn decides the same way (`fork_start`).
        let turn = match lane {
            RunLane::Turn => side_chat_start::SideChatTurn::Discussion,
            RunLane::Worker => side_chat_start::SideChatTurn::Worker,
            RunLane::Ask | RunLane::Companion => side_chat_start::SideChatTurn::Ask,
        };
        let context_start = side_chat_start::admit(
            state,
            transaction,
            &self.agents.compactions,
            conversation_id,
            &context_id,
            turn,
            &configuration,
            self.core.provider_cache(),
            &mut frozen,
        )? || fork_start::admit(
            state,
            transaction,
            conversation_id,
            &context_id,
            turn,
            &configuration,
            self.core.provider_cache(),
            &mut frozen,
        )?;
        if queued_dispatch && context_start {
            let input = serde_json::to_string(&frozen)?;
            transaction.execute(
                "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
                params![run_id, input, crate::files::digest(input.as_bytes())],
            )?;
        }
        // Every turn of a specification's context, Ask included, works in its workspace, which
        // admission reserves for this run (SPEC-016 DD-02, REQ-100.1), unless the discussion's
        // access edits in place (SPEC-035 D5): then its turns work in the specification folder
        // itself. An editing worker always has its copy, as does a joined specification's turn.
        // An ask beside the turn has no workspace: it reads the owner's files and writes only its
        // scratch.
        let in_place = admitted_specification.is_some()
            && lane == RunLane::Turn
            && frozen.edits_in_place(transaction)?;
        let workspace_owner = admitted_specification
            .filter(|_| !side_ask && !in_place)
            .map(|specification_id| {
                if editing_worker {
                    workspace::WorkspaceOwner::Worker(specification_id.to_owned())
                } else {
                    workspace::WorkspaceOwner::Conversation(conversation_id.to_owned())
                }
            });
        let run = AgentRun {
            run_id: run_id.into(),
            conversation_id: conversation_id.into(),
            specification_id: admitted_specification.map(str::to_owned),
            project_id: admitted_project.map(str::to_owned),
            captured_message_version: expected_message_version,
            context_id,
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
            trailer_issue: None,
            context_refused: false,
            correction: frozen.correction(),
            status: AgentRunStatus::Preparing,
            requested_model: configuration.model.clone(),
            requested_reasoning_effort: configuration.reasoning_effort.clone(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            provisional_html: None,
            provisional_step: None,
            failure_kind: None,
            capacity_retry: None,
            retry_attempt: 0,
            error: None,
            question_request: None,
            capture: AgentCaptureState::Pending,
        };
        if queued_dispatch {
            // Preserve the queued run's retry origin and allowance through admission.
            persistence::save(transaction, &run)?;
        } else {
            transaction.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![run_id, conversation_id, serde_json::to_string(&run)?],
            )?;
        }
        run_summaries::turn_changed(transaction, conversation_id)?;
        // After the run row exists: the record names the run that holds it.
        if workspace_owner.is_some() {
            workspace::reserve(transaction, &run.context_id, run_id)?;
        }
        let input = serde_json::to_string(&frozen)?;
        let digest = crate::files::digest(input.as_bytes());
        if !queued_dispatch {
            transaction.execute(
                "INSERT OR IGNORE INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
                params![run_id, input, digest],
            )?;
        }
        if side_ask {
            asks::record(transaction, run_id, conversation_id)?;
        }
        transaction.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,project_id,owner_id,editing_worker,ask) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![run_id,conversation_id,admitted_specification,admitted_project,lease.token,editing_worker,side_ask])?;
        Ok(Admitted::Pending(Box::new(PendingStart {
            run,
            frozen,
            lease,
            lane,
            answer: action_request.0 == AgentActionIntent::Answer,
            workspace_owner,
            in_place,
            ended_context,
        })))
    }

    /// Whether another provider turn can be reserved under the current writer section.
    fn has_agent_capacity(&self, connection: &Connection) -> Result<bool, WorkbenchError> {
        let reserved: i64 =
            connection.query_row("SELECT COUNT(*) FROM agent_reservations", [], |row| {
                row.get(0)
            })?;
        if reserved >= AGENT_CAPACITY {
            return Ok(false);
        }
        let active = recover_lock(&self.agents.active);
        let running = active
            .values()
            .filter(|run| run.phase.is_running() && !run.worker.is_finished())
            .count() as i64;
        Ok(running < AGENT_CAPACITY)
    }

    /// Waits, at most [`ENDED_TURN_WAIT`] and without the writer, while a worker of
    /// `conversation_id` has committed its run's end (its reservation is gone) but still holds
    /// the discussion's turn: it is finishing its terminal work and about to settle. Admission
    /// would otherwise refuse a turn the person started right after the previous one ended. A
    /// worker whose run is still reserved is in progress and is not waited for; the admission
    /// then decides (queue or refuse) as before.
    pub(super) fn await_ended_turns(&self, conversation_id: &str) -> Result<(), WorkbenchError> {
        let deadline = Instant::now() + ENDED_TURN_WAIT;
        loop {
            let holding: Vec<String> = recover_lock(&self.agents.active)
                .iter()
                .filter(|(_, run)| {
                    run.conversation_id == conversation_id
                        && run.lane != RunLane::Companion
                        && run.phase.is_running()
                        && !run.worker.is_finished()
                })
                .map(|(run_id, _)| run_id.clone())
                .collect();
            if holding.is_empty() || Instant::now() >= deadline {
                return Ok(());
            }
            let reads = self.core.reads()?;
            for run_id in &holding {
                let reserved: bool = reads.query_row(
                    "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1)",
                    [run_id],
                    |row| row.get(0),
                )?;
                if reserved {
                    return Ok(());
                }
            }
            drop(reads);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Starts the worker of a committed admission. Takes the writer section of the commit so the
    /// caller publishes first; the worker thread starts without the writer or the lifecycle lock.
    fn launch(
        &self,
        state: WriterSection<'_>,
        pending: PendingStart,
    ) -> Result<AgentRun, WorkbenchError> {
        drop(state);
        let PendingStart {
            mut run,
            frozen,
            lease,
            lane,
            answer,
            workspace_owner,
            in_place,
            ended_context,
        } = pending;
        let automatic = frozen.purpose().is_automatic();
        let storage_directory = self.core.directory().to_path_buf();
        if let Some(context_id) = ended_context {
            workspace::remove_closed_files(&self.core, &context_id);
        }
        let cancellation = Cancellation::new();
        let (commands, receiver) = mpsc::sync_channel(4);
        let worker_state = self.core.clone();
        let worker_run = run.clone();
        let worker_cancel = cancellation.clone();
        let phase = Arc::new(WorkerPhase::default());
        let settlement = FollowUpSettlement {
            workbench: self.handle(),
            run_id: run.run_id.clone(),
            lane,
            cancellation: cancellation.clone(),
            phase: phase.clone(),
        };
        #[cfg(test)]
        let capture_hook = capture::AFTER_SOURCES_FROZEN.with(|hook| hook.borrow_mut().take());
        let thread = std::thread::Builder::new().name("peer-codex-turn".into());
        #[cfg(test)]
        let thread = companion::tests::thread_of_a_run(thread);
        let worker = thread.spawn(move || {
            #[cfg(test)]
            capture::AFTER_SOURCES_FROZEN.with(|hook| *hook.borrow_mut() = capture_hook);
            let own_context = matches!(lane, RunLane::Ask)
                .then(|| (worker_state.clone(), worker_run.context_id.clone()));
            let outcome = prepare_run(
                worker_state,
                worker_run,
                frozen,
                workspace_owner,
                in_place,
                storage_directory,
                lease,
                worker_cancel,
                receiver,
            );
            // Such a context ends with its run: its provider process and folder go.
            if let Some((core, context_id)) = own_context {
                workspace::remove_closed_files(&core, &context_id);
            }
            settlement.run();
            outcome
        });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                run.status = AgentRunStatus::Failed;
                run.error = Some(format!("The ChatGPT worker could not start: {error}"));
                {
                    let state = self.writer()?;
                    persistence::save(&state.store.connection, &run)?;
                    if let Some(specification_id) = &run.specification_id {
                        scheduling::settle_mode_transition(&state.store, specification_id)?;
                    }
                    persistence::publish_run(&state, &run.run_id)?;
                }
                self.settle_follow_ups(&run.run_id, false, &WorkerPhase::default());
                self.settle_exchange(&run.run_id);
                return Ok(run);
            }
        };
        let mut active = recover_lock(&self.agents.active);
        // A turn admitted just before closing began is stopped at once; the closing workbench
        // joins it with the others.
        if self.agents.is_closing() {
            cancellation.cancel();
        }
        active.insert(
            run.run_id.clone(),
            ActiveRun {
                conversation_id: run.conversation_id.clone(),
                specification_id: run.specification_id.clone(),
                project_id: run.project_id.clone(),
                lane,
                answer,
                automatic,
                cancellation,
                commands,
                worker,
                phase,
            },
        );
        drop(active);
        Ok(run)
    }

    /// Ends the pending retry countdown now. The owning worker performs that attempt;
    /// repeated clicks cannot admit another run. A late click is a conflict.
    pub fn retry_capacity_run(&self, run_id: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let state = self.writer()?;
        let changed = state.store.connection.execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.capacity_retry_requested',json('true')) WHERE id=?1 AND json_extract(snapshot,'$.status')='Running' AND json_type(snapshot,'$.capacity_retry')='object'",
            [run_id],
        )?;
        if changed == 0 {
            return Err(WorkbenchError::Conflict(
                "The retry is no longer waiting.".into(),
            ));
        }
        persistence::publish_run(&state, run_id)
    }

    /// Wakes the worker of `run_id` to claim newly committed steering. The `Queued` row is the
    /// durable request: when the bounded channel is full or the worker has ended, the worker's
    /// fallback re-check (or its terminal settlement) handles the row, so a failed send loses
    /// nothing.
    fn wake_steering(&self, run_id: &str) {
        if let Some(run) = recover_lock(&self.agents.active).get(run_id) {
            // See above: the durable row, not this wake-up, carries the request.
            let _ = run.commands.try_send(runner::Command::Steering);
        }
    }

    /// Reads optional admission state after any current admission writer finishes. Absence is valid;
    /// storage errors propagate. This does not reserve the UUID against a future submission.
    pub fn find_agent_run(&self, run_id: &str) -> Result<Option<AgentRun>, WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        let run = {
            let state = self.writer()?;
            // The writer fence covers separate Workbench instances as well as this instance's mutex.
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            persistence::load(&transaction, run_id)?
        };
        run.map(|run| self.with_preview(run)).transpose()
    }

    /// Fills `provisional_html` of an active run that streams an answer, and of a stopped run,
    /// whose transcript line keeps the partial answer: the ordinary preview text,
    /// rendered as the posted message is (D13), and as the work step it may become. Another settled run, whose answer the transcript
    /// shows as a message, and a run without text keep `None`.
    /// The HTML is rendered again only when the preview text changed since the run's last read.
    fn with_preview(&self, mut run: AgentRun) -> Result<AgentRun, WorkbenchError> {
        let text = output::preview::text(&run.provisional_text);
        let shown = run.status.is_active() || run.status == AgentRunStatus::Stopped;
        if !shown || text.trim().is_empty() {
            recover_lock(&self.agents.previews).remove(&run.run_id);
            return Ok(run);
        }
        if let Some(step) = &mut run.provisional_step {
            let text = work_steps::bounded(text, work_steps::COMMENTARY_LIMIT);
            step.html = Some(crate::reader::render_work_text(&text));
        }
        if let Some((rendered, html)) = recover_lock(&self.agents.previews).get(&run.run_id)
            && rendered == text
        {
            run.provisional_html = Some(html.clone());
            return Ok(run);
        }
        let html = self.render_message_preview(run.specification_id.as_deref(), text)?;
        let mut previews = recover_lock(&self.agents.previews);
        if previews.len() >= PREVIEW_CACHE_LIMIT && !previews.contains_key(&run.run_id) {
            previews.clear();
        }
        previews.insert(run.run_id.clone(), (text.to_owned(), html.clone()));
        run.provisional_html = Some(html);
        Ok(run)
    }

    /// The protection new agent contexts of `provider` get on this computer, for Settings
    /// (REQ-053.8, SPEC-021 REQ-142.1): for a provider whose protection is checked on request
    /// ([`ProtectionCheck::OnRequest`]), the current policy version and this OS's expected
    /// enforcement matrix, shaped as a run's [`RunContainment`], plus what the provider reports
    /// about its sandbox and integrations (Codex: `config/read` through a metadata-only spawn with
    /// the saved switches). No agent turn and no enforcement probe runs, so the matrix is what a
    /// turn will check, not a result. An unavailable provider is [`ProviderState::Unavailable`],
    /// not an error; a policy that cannot be resolved (a malformed `containment.json`) is the
    /// error that would refuse a turn. `InvalidInput` for a provider without a check on request.
    pub fn containment_status(
        &self,
        provider: ProviderKind,
        cancellation: &Cancellation,
    ) -> Result<ContainmentStatus, WorkbenchError> {
        let no_check = || {
            WorkbenchError::InvalidInput(format!(
                "{} has no protection check to run on request.",
                provider.display_name()
            ))
        };
        let ProviderProtection::Sandboxed {
            check: ProtectionCheck::OnRequest,
        } = provider.protection()
        else {
            return Err(no_check());
        };
        match provider {
            ProviderKind::Codex => self.codex_containment_status(cancellation),
            _ => Err(no_check()),
        }
    }

    /// Codex's part of [`Self::containment_status`].
    fn codex_containment_status(
        &self,
        cancellation: &Cancellation,
    ) -> Result<ContainmentStatus, WorkbenchError> {
        cancellation.check()?;
        let _temporary_files = self.temporary_files_lease()?;
        let policy = policy::ContainmentPolicy::current(self.core.directory())?;
        let settings = persistence::settings_at(self.core.directory())?;
        let mut expected = RunContainment::new(
            ProviderKind::Codex,
            &policy,
            providers::codex::policy::matrix(&policy, crate::platform::HOST_OS),
            Vec::new(),
            settings.codex_web,
        );
        let directory = self.agent_setup_directory()?;
        let read = providers::codex::executable::require_enabled(&settings.codex)
            .and_then(|()| persistence::codex_executable(&settings.codex))
            .and_then(|executable| {
                providers::codex::policy::read_provider_state(
                    &executable,
                    &directory,
                    &directory,
                    &settings.session_switches(),
                    &cancellation.into(),
                )
            });
        if cancellation.is_cancelled() {
            return Err(Cancellation::cancelled());
        }
        let provider = match read {
            Ok((sandbox, integrations)) => {
                expected.integrations = integrations;
                ProviderState::Read { sandbox }
            }
            Err(error) => ProviderState::Unavailable {
                reason: error.to_string(),
            },
        };
        Ok(ContainmentStatus { expected, provider })
    }
    pub fn agent_run(&self, run_id: &str) -> Result<AgentRun, WorkbenchError> {
        let run = {
            let state = self.writer()?;
            persistence::load(&state.store.connection, run_id)?
                .ok_or_else(|| unavailable("Agent run is unavailable."))?
        };
        self.with_preview(run)
    }
    pub fn list_agent_runs(&self, conversation_id: &str) -> Result<Vec<AgentRun>, WorkbenchError> {
        let state = self.writer()?;
        crate::conversations::required_conversation(&state.store.connection, conversation_id)?;
        let mut query=state.store.connection.prepare(&format!("SELECT snapshot FROM agent_runs r WHERE conversation_id=?1 AND NOT {} ORDER BY ordinal DESC LIMIT 100", companion::UNSEEN_RUN))?;
        query
            .query_map([conversation_id], |r| r.get::<_, String>(0))?
            .map(|item| Ok(serde_json::from_str(&item?)?))
            .collect()
    }
    /// Requests cancellation: commits the durable stop flag and cancels the local worker's token,
    /// then returns without waiting (control lane, T4.6). The returned snapshot may still be
    /// active; the worker records `Stopped` (or the outcome it reached) and publishes `RunChanged`.
    /// The request itself advances the run's version and publishes `RunChanged` too, so an
    /// interface shows the turn as stopping ([`ComposerState::stop_requested`]) until it settles.
    pub fn stop_agent(&self, run_id: &str) -> Result<AgentRun, WorkbenchError> {
        self.request_agent_stop(run_id, None, |_| Ok(()))?;
        self.agent_run(run_id)
    }

    /// Check the caller's run scope in the same writer transaction as cancellation. Hold any
    /// external admission permit only through commit, never during publication or worker wakeup.
    pub(crate) fn request_agent_stop(
        &self,
        run_id: &str,
        admission: Option<&dyn submission::SubmissionAdmission>,
        check_scope: impl FnOnce(&Connection) -> Result<(), WorkbenchError>,
    ) -> Result<(), WorkbenchError> {
        {
            let state = self.writer()?;
            persistence::recover_published(&state)?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            check_scope(&transaction)?;
            let requested = transaction.execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [run_id],
            )? != 0;
            companion::person_stopped(&transaction, run_id)?;
            let version = if requested {
                Some(transaction.query_row(
                    "UPDATE agent_runs SET version=version+1 WHERE id=?1 RETURNING version",
                    [run_id],
                    |row| row.get(0),
                ))
            } else {
                None
            };
            let guard = admission
                .map(submission::SubmissionAdmission::acquire)
                .transpose()?;
            transaction.commit()?;
            drop(guard);
            if let Some(version) = version {
                state.publish(crate::ChangeKind::committed(version, |version| {
                    crate::ChangeKind::RunChanged {
                        run_id: run_id.to_owned(),
                        version,
                    }
                }))?;
            }
        }
        if let Some(active) = recover_lock(&self.agents.active).get(run_id) {
            active.cancellation.cancel();
        }
        Ok(())
    }
    /// Stops every agent for shutdown, without waiting (control lane, T4.6): signals the queue
    /// dispatchers to stop, commits the durable stop flag on every reservation, pauses every queue
    /// that holds unsettled jobs with "Queue paused during shutdown" (paused, not cancelled; it
    /// stays paused after restart until Resume, SCN-248) and cancels every local worker's token.
    /// [`Self::wait_for_agents_to_stop`] or [`Self::close`] then joins them with a bound.
    pub fn stop_all_agents(&self) -> Result<(), WorkbenchError> {
        self.scheduling.stop();
        {
            let state = self.writer()?;
            persistence::recover_published(&state)?;
            state
                .store
                .connection
                .execute("UPDATE agent_reservations SET cancel_requested=1", [])?;
            let paused = state
                .store
                .connection
                .prepare(&format!("UPDATE editing_specs SET paused=1,reason=?1,revision=revision+1 WHERE paused=0 AND EXISTS(SELECT 1 FROM editing_jobs j WHERE j.specification_id=editing_specs.specification_id AND j.state IN{}) RETURNING specification_id", scheduling::UNSETTLED_STATES))?
                .query_map([scheduling::PAUSED_DURING_SHUTDOWN], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            for specification_id in paused {
                scheduling::publish_editing(&state, &specification_id)?;
            }
        }
        for run in recover_lock(&self.agents.active).values() {
            run.cancellation.cancel();
        }
        self.agents.compactions.cancel_all();
        Ok(())
    }

    /// Joins stopped queue dispatchers and finished provider workers until none remains and no
    /// durable reservation is left, or until `timeout` passes. Returns whether everything stopped.
    /// Never cancels anything itself; call [`Self::stop_all_agents`] (or `stop_agent`) first. Runs
    /// outside the control lane.
    pub fn wait_for_agents_to_stop(&self, timeout: Duration) -> Result<bool, WorkbenchError> {
        let deadline = Instant::now() + timeout;
        loop {
            let dispatchers_stopped = self.scheduling.join_finished()?;
            let finished: Vec<ActiveRun> = {
                let mut active = recover_lock(&self.agents.active);
                let ids: Vec<String> = active
                    .iter()
                    .filter(|(_, run)| run.worker.is_finished())
                    .map(|(id, _)| id.clone())
                    .collect();
                ids.iter().filter_map(|id| active.remove(id)).collect()
            };
            for run in finished {
                // A finished worker recorded its outcome or left its reservation for recovery.
                if run.worker.join().is_err() {
                    crate::diagnostics_log::warning(
                        "agent.worker",
                        "a provider worker stopped unexpectedly.",
                    );
                }
            }
            let workers_stopped = recover_lock(&self.agents.active).is_empty();
            if dispatchers_stopped && workers_stopped {
                let reserved: bool = self.writer()?.store.connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM agent_reservations)",
                    [],
                    |row| row.get(0),
                )?;
                if !reserved {
                    return Ok(true);
                }
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Closes this workbench deterministically (T4.6): stops every agent and queue dispatcher,
    /// joins them within a bound, then releases storage and the data-directory lock even if other
    /// references to this workbench remain. Pending change waits resolve with
    /// [`WorkbenchError::Closed`], and every later command fails with it. Call after
    /// [`Self::prepare_shutdown`] and the user's confirmation. Idempotent.
    ///
    /// Fails with [`WorkbenchError::Unavailable`] and keeps storage open while a worker is still
    /// stopping after the bound, because releasing the lock then could let a still-running writer
    /// race a new owner; the caller may close again.
    pub fn close(&self) -> Result<(), WorkbenchError> {
        self.core.collaboration.close();
        if self.core.is_closed() {
            return Ok(());
        }
        let deadline = Instant::now() + CLOSE_WAIT;
        self.agents.latest_discovery.cancel();
        // Refresh limits starts no more, and a running one ends its provider child.
        self.core.provider_limits().close_refreshes();
        // From here no follow-up is delivered and no queue dispatcher starts; waiting follow-ups
        // are held when the store opens again.
        self.agents.begin_closing(&self.core);
        self.stop_all_agents()?;
        // A dispatcher that was admitting its head when it was signalled can still start that
        // turn after the first stop; stop again once every dispatcher has exited.
        while !self.scheduling.join_finished()? && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.stop_all_agents()?;
        if !self.wait_for_agents_to_stop(deadline.saturating_duration_since(Instant::now()))? {
            return Err(WorkbenchError::Unavailable(
                "Agent turns are still stopping. Local data stays open; try closing again.".into(),
            ));
        }
        // The cancelled launch discovery ends its provider child (its transport kills the tree
        // within its teardown bound). A discovery still ending at the bound does not hold the
        // close: it writes nothing durable (only the in-memory provider cache).
        self.agents.latest_discovery.wait_until_settled(deadline);
        // Likewise a cancelled Refresh limits: it writes nothing durable (only memory).
        self.core
            .provider_limits()
            .wait_until_refreshes_end(deadline);
        // Every turn has ended, so each provider process is idle.
        self.core.close_context_processes();
        self.core.opencode_servers().close();
        self.core.close();
        Ok(())
    }

    /// Explicitly resets provider continuity while retaining the local discussion and every previous run.
    pub fn reset_agent_context(&self, conversation_id: &str) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let closed = end_discussion_context(&transaction, conversation_id)?;
        transaction.commit()?;
        drop(state);
        if let Some(context_id) = closed {
            workspace::remove_closed_files(&self.core, &context_id);
        }
        Ok(())
    }
    pub(crate) fn require_no_agent_for_specifications(
        &self,
        specification_ids: &[String],
        store: &crate::storage::Store,
    ) -> Result<(), WorkbenchError> {
        if self.agent_active_for_specifications(specification_ids, &store.connection)? {
            return Err(WorkbenchError::Conflict(
                "Stop this project's active agent turns before closing it.".into(),
            ));
        }
        Ok(())
    }

    /// Whether an agent turn is reserved or still running for one of `specification_ids`: the
    /// rule [`Self::require_no_agent_for_specifications`] refuses on, readable without the writer
    /// for a control that explains why a command would be refused. An automatic run is none: the
    /// command ends it.
    pub(crate) fn agent_active_for_specifications(
        &self,
        specification_ids: &[String],
        connection: &Connection,
    ) -> Result<bool, WorkbenchError> {
        if specification_ids.is_empty() {
            return Ok(false);
        }
        // One read of the few reserved specifications, however many are asked about.
        let reserved: Vec<Option<String>> = connection
            .prepare_cached(&format!(
                "SELECT DISTINCT specification_id FROM agent_reservations r WHERE NOT {}",
                companion::automatic_run("r.run_id")
            ))?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        if reserved
            .iter()
            .flatten()
            .any(|id| specification_ids.contains(id))
        {
            return Ok(true);
        }
        let active = recover_lock(&self.agents.active);
        Ok(active.values().any(|r| {
            r.specification_id
                .as_ref()
                .is_some_and(|id| specification_ids.contains(id))
                && !r.automatic
                && !r.worker.is_finished()
        }))
    }
}

/// Ends the discussion's agent context in `transaction`: explicitly
/// ([`Workbench::reset_agent_context`]) or for a turn with another provider (SPEC-026 D14). Its
/// workspace record (REQ-102.11) and its context row are removed, so the next turn opens a new
/// context that receives the whole discussion; its continuity record stays as evidence under its
/// own identity, and runs, messages and proposals stay. Returns the ended context, whose folder
/// the caller removes after commit with [`workspace::remove_closed_files`].
///
/// Errors: `Conflict` while the discussion's own turn is reserved, which still works in that
/// context.
fn end_discussion_context(
    transaction: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    if asks::turn_reserved(transaction, conversation_id)? {
        return Err(WorkbenchError::Conflict(
            "Stop the active turn before starting a new agent context.".into(),
        ));
    }
    let closed = workspace::forget_conversation_context(transaction, conversation_id)?;
    transaction.execute(
        "DELETE FROM agent_contexts WHERE conversation_id=?1",
        [conversation_id],
    )?;
    Ok(closed)
}

/// Ends the discussion's open agent context when it cannot take the turn of `run_id`, so the
/// turn opens a new one instead of being refused: its latest run used another provider than
/// `model`'s (SPEC-026 D14; a context is bound to one provider), or it cannot continue
/// ([`continuity::unusable`]: fenced by a turn that ended, or refused by its provider). Nothing
/// is a failure. Returns the ended context's workspace, whose folder goes after the commit
/// ([`end_discussion_context`]).
fn end_unusable_context(
    transaction: &Connection,
    conversation_id: &str,
    run_id: &str,
    model: &ModelRef,
) -> Result<Option<String>, WorkbenchError> {
    let Some(open) = transaction
        .query_row(
            "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
            [conversation_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let other_provider = continuity::last_used_model(transaction, conversation_id)?
        .is_some_and(|last| last.provider != model.provider);
    if !other_provider
        && !continuity::unusable(
            transaction,
            continuity::Owner::Discussion(conversation_id),
            &open,
            Some(run_id),
        )?
    {
        return Ok(None);
    }
    end_discussion_context(transaction, conversation_id)
}

/// Refuses a run for `owner` before any process while a Git checkout is changing the
/// specification's folder, or while the project is not trusted (D39, SCN-273).
fn require_startable(
    state: &WriterSection<'_>,
    transaction: &Connection,
    owner: &DiscussionOwner,
) -> Result<(), WorkbenchError> {
    match owner {
        DiscussionOwner::Specification { specification_id } => {
            let path: String = transaction.query_row(
                "SELECT path FROM specifications WHERE id=?1",
                [specification_id],
                |row| row.get(0),
            )?;
            state
                .checkouts
                .require_unreserved(std::path::Path::new(&path))?;
            crate::projects::require_trusted_specification(transaction, specification_id)
        }
        DiscussionOwner::Project { project_id } => {
            crate::projects::require_trusted_project(transaction, project_id)
        }
    }
}

/// The typed refusal when every provider turn is in use; queue dispatchers retry it by variant.
fn capacity_reached() -> WorkbenchError {
    WorkbenchError::AgentCapacity(format!(
        "{AGENT_CAPACITY} agent turns are already active. Finish or stop a turn first."
    ))
}

/// A handle on a workbench for a thread it started (a run's worker): the
/// same core, runtime and editing queues, without owning them. The runtime is held weakly, so a
/// running thread never keeps it (and with it the other workers) alive after the workbench was
/// dropped.
pub(crate) struct WorkbenchHandle {
    core: Arc<crate::CoreState>,
    agents: std::sync::Weak<AgentRuntime>,
    scheduling: scheduling::SchedulingRuntime,
    data_directory: std::path::PathBuf,
}
impl WorkbenchHandle {
    /// The workbench, or `None` once its runtime is gone. The returned value is a handle: its
    /// drop stops and joins nothing.
    pub(crate) fn workbench(&self) -> Option<Workbench> {
        Some(Workbench {
            core: self.core.clone(),
            agents: self.agents.upgrade()?,
            scheduling: self.scheduling.shared(),
            data_directory: self.data_directory.clone(),
        })
    }
}
impl Workbench {
    /// A [`WorkbenchHandle`] on this workbench.
    pub(crate) fn handle(&self) -> WorkbenchHandle {
        WorkbenchHandle {
            core: self.core.clone(),
            agents: Arc::downgrade(&self.agents),
            scheduling: self.scheduling.shared(),
            data_directory: self.data_directory.clone(),
        }
    }
}

/// What a run's worker needs after its run ended: the settlement of its discussion's follow-ups,
/// on the workbench that launched it.
struct FollowUpSettlement {
    workbench: WorkbenchHandle,
    run_id: String,
    lane: RunLane,
    cancellation: Cancellation,
    phase: Arc<WorkerPhase>,
}
impl FollowUpSettlement {
    /// Runs on the worker thread once `prepare_run` returned.
    fn run(self) {
        let Self {
            workbench,
            run_id,
            lane,
            cancellation,
            phase,
        } = self;
        phase.settling();
        match workbench.workbench() {
            Some(workbench) => {
                // Nothing of the discussion waits for the companion.
                if lane == RunLane::Companion {
                    phase.settled();
                } else {
                    workbench.settle_follow_ups(&run_id, cancellation.is_cancelled(), &phase);
                }
                workbench.settle_exchange(&run_id);
            }
            // The workbench is gone; waiting follow-ups are held when the store opens again.
            None => phase.settled(),
        }
    }
}

/// Owns the OS lease from durable admission through preparation and the provider's terminal result.
///
/// A run whose context has a workspace (`workspace_owner`) first synchronizes it without the
/// writer (SPEC-016 DD-02); the capture-publication transaction records the prepared workspace
/// with the capture, and the copy's trash is removed after that commit. The provider then works
/// in the workspace.
///
/// An in-place run (`in_place`, SPEC-035 D5) instead snapshots the specification folder and works
/// in it, at the same time as the specification's other in-place turns; it waits only for an Undo
/// and for an ended turn whose change is still being recorded. Once its turn ended, whatever the
/// outcome, its own turn change is recorded, and only then is the turn released. A run that only
/// reads takes no hold and records no change.
#[allow(clippy::too_many_arguments)]
fn prepare_run(
    state: std::sync::Arc<crate::CoreState>,
    mut run: AgentRun,
    frozen: capture::FrozenInput,
    workspace_owner: Option<workspace::WorkspaceOwner>,
    in_place: bool,
    directory: std::path::PathBuf,
    lease: ownership::RunLease,
    cancellation: Cancellation,
    commands: mpsc::Receiver<runner::Command>,
) -> Result<(), WorkbenchError> {
    let configuration = frozen.configuration.clone();
    // One checkpoint for the capture phase: the token every call, the durable flag at most once
    // per interval through the read pool.
    let stop = stop::StopCheckpoint::for_run(state.clone(), &run.run_id, &cancellation);
    let checkpoint = || stop.check();
    // The in-place turn's hold of its specification, until its turn change is recorded, with its
    // baseline.
    let mut in_place_turn: Option<(
        in_place::InPlaceHold<'_>,
        std::sync::Arc<in_place::TurnBaseline>,
    )> = None;
    let design_viewport = frozen.design_viewport();
    let prepared = (|| {
        capture::discard_pending(&directory, &run.run_id)?;
        let pending_creation = frozen
            .project_pending_creation()
            .map(|pending| pending.cloned());
        let in_place_start = if in_place && frozen.reads_only() {
            let root = frozen.specification_root(run.require_specification()?);
            Some(capture::InPlaceTurnStart {
                path: crate::platform::canonicalize(&root.path)?,
                snapshot: in_place::take_snapshot(&root, state.objects(), &cancellation)?,
            })
        } else if in_place {
            let root = frozen.specification_root(run.require_specification()?);
            let hold = state.in_place_turns().acquire(
                in_place::TurnClaim {
                    specification_id: &root.specification_id,
                    run_id: &run.run_id,
                    edits: frozen.requests_edit(),
                },
                &checkpoint,
                &|run_id| persistence::provider_ended(&*state.reads()?, run_id),
            )?;
            let path = crate::platform::canonicalize(&root.path)?;
            let outside = in_place::Outside::before_turn(
                frozen
                    .repository_root()
                    .and_then(|repository| in_place::OutsideScope::of(repository, &path)),
                state.directory(),
                &cancellation,
            )?;
            let (baseline, snapshot) =
                hold.snapshot_and_track(root, outside, state.objects(), &cancellation)?;
            in_place_turn = Some((hold, baseline));
            Some(capture::InPlaceTurnStart { path, snapshot })
        } else {
            None
        };
        let preparation = match &workspace_owner {
            Some(owner) => Some(workspace::prepare_turn(
                &state,
                &run,
                owner,
                &frozen.specification_root(run.require_specification()?),
                frozen.refinement_entries().as_ref(),
                &cancellation,
            )?),
            None => None,
        };
        let capture = capture::build(
            &directory,
            &run.run_id,
            frozen,
            preparation
                .as_ref()
                .map(|preparation| capture::WorkspaceContext {
                    path: preparation.working_directory.clone(),
                    notes: preparation.notes.clone(),
                    base: preparation.record.base.clone(),
                }),
            in_place_start,
            &cancellation,
            &checkpoint,
        )?;
        let mut capture = capture;
        // The turn's provider session gets the extensions active now (SPEC-031 §5) and, in a
        // specification discussion, PeerSpec's own tools (SPEC-035 D7).
        // The second agent gets no extensions.
        if !capture.purpose.is_companion() {
            capture.extensions = capture.read_extensions(&state)?;
        }
        capture.peer_spec_tools = Some(state.peer_spec_tools().offer(&state, &run.context_id)?);
        // A project discussion's folder starts every turn from its Pending creation (D2).
        capture.new_specification = pending_creation
            .map(|pending| {
                new_specification::restore(&directory, &run.context_id, pending.as_ref())
            })
            .transpose()?;
        stop.check_now()?;
        let state = state.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        persistence::require_reservation(&transaction, &run.run_id, &lease.token)?;
        let saved = persistence::load(&transaction, &run.run_id)?
            .ok_or_else(|| unavailable("Admitted run is unavailable."))?;
        if saved.status != AgentRunStatus::Preparing || saved.capture != AgentCaptureState::Pending
        {
            return Err(WorkbenchError::Conflict(
                "The run is no longer awaiting capture publication.".into(),
            ));
        }
        transaction.execute(
            "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
            params![run.run_id, capture.manifest, capture.digest],
        )?;
        let mut ready = run.clone();
        ready.capture = AgentCaptureState::Ready {
            digest: capture.digest.clone(),
        };
        if let Some(preparation) = &preparation {
            workspace::record_preparation(&transaction, &run.run_id, preparation)?;
            // What happened since the context's previous turn is shown with this turn's result.
            ready.discarded_files = preparation
                .notes
                .iter()
                .flat_map(|note| match note {
                    workspace::WorkspaceNote::Discarded { paths } => paths.clone(),
                    _ => Vec::new(),
                })
                .collect();
            ready.workspace_notes = preparation.notes.clone();
        }
        persistence::save(&transaction, &ready)?;
        transaction.commit()?;
        persistence::publish_run(&state, &ready.run_id)?;
        drop(state);
        if let Some(preparation) = &preparation
            && let Err(error) = workspace::finish_preparation(preparation)
        {
            // The next preparation of the context removes the leftover trash first.
            crate::diagnostics_log::warning(
                "agent workspace",
                format_args!("A synchronization folder is kept for now: {error}"),
            );
        }
        Ok((ready, capture))
    })();
    match prepared {
        Ok((ready, capture)) => {
            // While the provider runs, the tool calls of the context's token act for this turn.
            let _tools = match &capture.peer_spec_tools {
                Some(_) => Some(state.peer_spec_tools().hold(
                    &run.context_id,
                    tools::LiveTurn {
                        run_id: run.run_id.clone(),
                        specification_id: run.specification_id.clone(),
                        folder: capture.working_directory().to_owned(),
                        viewport: design_viewport,
                        plugin_sessions: capture.extensions.session_ids().to_vec(),
                        purpose: capture.purpose,
                        cancellation: cancellation.clone(),
                    },
                )),
                _ => None,
            };
            let executed = runner::execute(
                state.clone(),
                ready,
                configuration,
                capture,
                cancellation.clone(),
                commands,
            );
            // The turn ended (completed, stopped or failed): what it changed in place is recorded
            // before the turn releases its specification.
            if let Some((_, baseline)) = &in_place_turn {
                in_place::record_or_flag(&state, &run.run_id, baseline);
            }
            executed?
        }
        Err(error) => {
            // If the outcome cannot be stored, retain the reservation for lease-based recovery.
            // Re-read before cleanup: a commit with an uncertain result may already be Ready.
            let cleanup = {
                let state = state.writer()?;
                run = persistence::load(&state.store.connection, &run.run_id)?
                    .ok_or_else(|| unavailable("Admitted run is unavailable."))?;
                drop(state);
                if run.capture == AgentCaptureState::Pending {
                    capture::discard_pending(&directory, &run.run_id).err()
                } else {
                    None
                }
            };
            let state = state.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            run = persistence::load(&transaction, &run.run_id)?
                .ok_or_else(|| unavailable("Admitted run is unavailable."))?;
            run.status = if cancellation.check().is_err()
                || persistence::cancellation_requested(&transaction, &run.run_id)?
            {
                AgentRunStatus::Stopped
            } else {
                AgentRunStatus::Failed
            };
            // A stop is a regular outcome and records no error; a failed cleanup still does.
            run.error = match cleanup {
                Some(cleanup) => Some(format!(
                    "{error}. Incomplete capture cleanup failed: {cleanup}"
                )),
                None if run.status == AgentRunStatus::Stopped => None,
                None => Some(format!("Agent preparation did not complete: {error}")),
            };
            persistence::save(&transaction, &run)?;
            transaction.commit()?;
            if let Some(specification_id) = &run.specification_id {
                scheduling::settle_mode_transition(&state.store, specification_id)?;
            }
            persistence::publish_run(&state, &run.run_id)?;
        }
    }
    drop(lease);
    Ok(())
}

#[cfg(test)]
#[path = "agent/turn_tests.rs"]
mod turn_tests;

#[cfg(test)]
#[path = "agent/project_run_tests.rs"]
mod project_run_tests;

#[cfg(test)]
#[path = "agent/provider_settings_tests.rs"]
mod provider_settings_tests;

//! Compact now: a person compacts their own agent's context of a discussion at once, outside a
//! turn (the composer's `/compact`, as in OpenCode's TUI). Nothing is posted to the discussion.
//!
//! What `/compact` does in a discussion now is decided here once ([`plan`]) and read twice: by the
//! composer ([`ComposerState::compact_command`](super::ComposerState::compact_command)), which
//! offers or greys out the command with its [`CompactCommand`], and by
//! [`Workbench::compact_agent_context`], which acts on it under the writer:
//!
//! - In One session the specification's worker holds the discussion's context, so `/compact`
//!   sets its "Compact before next request" ([`scheduling::choose_next_context`]).
//! - Otherwise it reserves the discussion in memory ([`Compactions`]): admission refuses the
//!   discussion's turn while it runs, and it is refused while that turn is reserved
//!   ([`asks::discussion_busy`]). It then opens the context's provider session as the next turn
//!   would and lets the provider compact it:
//!   - Codex: `thread/compact/start` on the resumed thread (`providers::codex::compaction`);
//!   - Claude Code: the `/compact` command as the user message of the resumed session, confirmed
//!     by its `compact_boundary` (`providers::claude::compaction`);
//!   - OpenCode 2.x: its server's `session.compact` route, confirmed by
//!     `session.compaction.ended` (`providers::opencode`). OpenCode 1.x over ACP cannot
//!     ([`ProviderKind::compact_now`]).
//!
//! The provider's compaction clears what the context is on record as having received
//! ([`mark_compacted`]), so its next turn states everything again (SPEC-026 D7). The reservation
//! is in memory only: a compaction never outlives the process, and an interrupted one has already
//! cleared that record. Beginning and ending it announce the discussion (`ConversationChanged`),
//! so its other composers learn what Send and `/compact` do now.
//!
//! Dependency direction: uses `asks`, `continuity`, `scheduling`, `workspace`,
//! `new_specification`, the repository context and the provider modules; the interface calls it
//! as a cancellable long operation, and the composer reads [`command`].
use super::{
    ModelRef, ProviderKind, UsageActionSupport,
    asks::{self, DiscussionBusy},
    capture::{self, SessionPlace},
    continuity, new_specification, providers,
    repository::RepositoryContext,
    scheduling,
    stop::StopCheckpoint,
    unavailable, workspace,
};
use crate::conversations::DiscussionOwner;
use crate::execution::recover_lock;
use crate::{Cancellation, CoreState, Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// The temporary folder of running compactions (a capture and a scratch each), removed when the
/// compaction ends and by storage cleanup.
pub(crate) const DIRECTORY: &str = "agent-compactions";

/// How long a provider's compaction may take before its outcome counts as uncertain.
pub(super) const COMPACTION_LIMIT: Duration = Duration::from_secs(120);

/// What Compact now did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CompactionOutcome {
    /// The provider compacted the context; its next turn states everything again.
    Compacted,
    /// The provider found nothing to compact (Claude Code: not enough messages yet) and left the
    /// context as it was.
    NothingToCompact,
    /// The specification works in One session: its next request compacts the shared session
    /// first ("Compact before next request").
    ScheduledBeforeNextRequest,
}

/// What `/compact` does in a discussion now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CompactCommand {
    /// It compacts the discussion's agent context at once.
    CompactsNow,
    /// The specification works in One session: it sets "Compact before next request" of the
    /// shared session.
    CompactsBeforeNextRequest,
    /// It cannot be sent now.
    Unavailable { reason: CompactUnavailableReason },
}

/// Why `/compact` cannot be sent now. Interfaces map each reason to text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CompactUnavailableReason {
    /// The discussion has no agent context bound to a provider session yet (also an unposted
    /// discussion).
    NoContext,
    /// The discussion's own turn is reserved.
    TurnRunning,
    /// The discussion's context is compacting already.
    Compacting,
    /// The provider of the context (in One session: of the worker) cannot compact it.
    ProviderCannotCompact { provider: ProviderKind },
    /// The context cannot continue ([`continuity::unusable`]): its next turn starts a new one.
    ContextCannotContinue,
}

impl CompactUnavailableReason {
    /// The refusal of [`Workbench::compact_agent_context`] for this reason.
    fn refusal(self) -> WorkbenchError {
        match self {
            Self::NoContext => WorkbenchError::Conflict(
                "Your agent has no context to compact in this discussion yet.".into(),
            ),
            Self::TurnRunning => WorkbenchError::Conflict(
                "Wait for the agent's turn to finish before compacting its context.".into(),
            ),
            Self::Compacting => {
                WorkbenchError::Conflict("Your agent is already compacting its context.".into())
            }
            Self::ProviderCannotCompact { provider } => unavailable(&format!(
                "{} cannot compact its context in PeerSpec.",
                provider.display_name()
            )),
            Self::ContextCannotContinue => unavailable(
                "Your agent's context cannot continue, so there is nothing to compact. Your next message starts a new one.",
            ),
        }
    }
}

/// The discussion context Compact now works on, read under the writer.
pub(super) struct CompactionTarget {
    pub context_id: String,
    /// The provider's session or thread the context is bound to.
    pub thread_id: String,
    /// The model and level of the context's latest turn.
    pub model: ModelRef,
    pub reasoning_effort: String,
    /// The provider's boundary record of the context, which the session must keep.
    pub boundary: Value,
    /// The containment policy version the context runs under.
    pub policy_version: i64,
}

/// The discussions whose agent context is compacting now, each with its compaction's
/// cancellation. Owned by the agent runtime; entries are added by
/// [`Workbench::begin_compaction`] and removed by their guards.
#[derive(Default)]
pub(crate) struct Compactions(Mutex<HashMap<String, Cancellation>>);

/// A discussion's entry in [`Compactions`]. Its drop removes the entry and announces the change
/// ([`announce`]); it must not be dropped while its thread holds the writer.
struct CompactionGuard<'a> {
    workbench: &'a Workbench,
    conversation_id: String,
}

impl Compactions {
    /// Whether the agent context of `conversation_id` is compacting
    /// ([`asks::discussion_busy`]).
    pub(super) fn contains(&self, conversation_id: &str) -> bool {
        recover_lock(&self.0).contains_key(conversation_id)
    }

    /// Cancels every running compaction (stopping all agents, closing).
    pub(super) fn cancel_all(&self) {
        for cancellation in recover_lock(&self.0).values() {
            cancellation.cancel();
        }
    }
}

impl Workbench {
    /// Reserves `conversation_id` for a compaction under the writer `state`, after [`plan`] found
    /// it free, and announces it. Errors: the announcement's write, which leaves it unreserved.
    fn begin_compaction(
        &self,
        state: &WriterSection<'_>,
        conversation_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CompactionGuard<'_>, WorkbenchError> {
        let compactions = &self.agents.compactions.0;
        recover_lock(compactions).insert(conversation_id.to_owned(), cancellation.clone());
        if let Err(error) = announce(state, conversation_id) {
            // No guard exists yet: its drop would wait for the writer `state` holds.
            recover_lock(compactions).remove(conversation_id);
            return Err(error);
        }
        Ok(CompactionGuard {
            workbench: self,
            conversation_id: conversation_id.to_owned(),
        })
    }
}

impl Drop for CompactionGuard<'_> {
    fn drop(&mut self) {
        recover_lock(&self.workbench.agents.compactions.0).remove(&self.conversation_id);
        // A queue head of the discussion may have waited for the compaction to end.
        self.workbench.core.queue_wakeups().raise_all();
        let announced = self
            .workbench
            .writer()
            .and_then(|state| announce(&state, &self.conversation_id));
        if let Err(error) = announced {
            crate::diagnostics_log::warning(
                "agent.compaction",
                format_args!(
                    "the end of a compaction was not announced ({})",
                    error.code()
                ),
            );
        }
    }
}

/// Announces that `conversation_id` began or ended compacting, which changes what Send and
/// `/compact` do there: a new change version of the discussion makes its `ConversationChanged`
/// newer, so every composer of the discussion re-reads its state. Call under the writer, outside
/// a transaction.
fn announce(state: &WriterSection<'_>, conversation_id: &str) -> Result<(), WorkbenchError> {
    state.store.connection.execute(
        "UPDATE conversations SET version=version+1 WHERE id=?1",
        [conversation_id],
    )?;
    crate::conversations::publish_changed(state, conversation_id)
}

/// The refusal of the discussion's turn while its context compacts.
pub(super) fn compacting() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Your agent is compacting its context. Send again when it is done.".into(),
    )
}

/// The refusal when a provider did not finish compacting within [`COMPACTION_LIMIT`]. What the
/// context received was already recorded as unknown ([`mark_compacted`]).
pub(super) fn timed_out(provider: ProviderKind) -> WorkbenchError {
    unavailable(&format!(
        "{} did not finish compacting within {} seconds. The next turn states everything again.",
        provider.display_name(),
        COMPACTION_LIMIT.as_secs()
    ))
}

/// Records that the provider may now compact `target`'s context, before its request is sent, so
/// even an uncertain outcome makes the next turn state everything again
/// ([`continuity::compacted`]).
pub(super) fn mark_compacted(
    state: &CoreState,
    target: &CompactionTarget,
) -> Result<(), WorkbenchError> {
    continuity::compacted(&state.writer()?.store.connection, &target.context_id)
}

/// What `/compact` does in a discussion now, as [`plan`] decides it.
enum Plan {
    Now {
        target: CompactionTarget,
        provider: ProviderKind,
    },
    BeforeNextRequest {
        specification_id: String,
    },
    Unavailable(CompactUnavailableReason),
}

impl Plan {
    fn command(&self) -> CompactCommand {
        match self {
            Self::Now { .. } => CompactCommand::CompactsNow,
            Self::BeforeNextRequest { .. } => CompactCommand::CompactsBeforeNextRequest,
            Self::Unavailable(reason) => CompactCommand::Unavailable { reason: *reason },
        }
    }
}

/// What `/compact` does in discussion `conversation_id` of `owner` now: in One session it
/// schedules the worker's compaction (when the worker's provider can compact); otherwise it
/// compacts the discussion's own context unless that is busy ([`asks::discussion_busy`]) or
/// [`target`] finds nothing it can compact. `directory` holds the saved Settings.
fn plan(
    connection: &Connection,
    directory: &Path,
    compactions: &Compactions,
    owner: &DiscussionOwner,
    conversation_id: &str,
) -> Result<Plan, WorkbenchError> {
    if let DiscussionOwner::Specification { specification_id } = owner {
        let one_session: bool = connection.query_row(
            "SELECT effective_mode='SingleWorker' FROM editing_specs WHERE specification_id=?1",
            [specification_id],
            |row| row.get(0),
        )?;
        if one_session {
            return Ok(
                match scheduling::worker_cannot_compact(connection, directory, specification_id)? {
                    Some(provider) => {
                        Plan::Unavailable(CompactUnavailableReason::ProviderCannotCompact {
                            provider,
                        })
                    }
                    None => Plan::BeforeNextRequest {
                        specification_id: specification_id.clone(),
                    },
                },
            );
        }
    }
    match asks::discussion_busy(connection, compactions, conversation_id)? {
        Some(DiscussionBusy::Turn) => {
            return Ok(Plan::Unavailable(CompactUnavailableReason::TurnRunning));
        }
        Some(DiscussionBusy::Compacting) => {
            return Ok(Plan::Unavailable(CompactUnavailableReason::Compacting));
        }
        None => {}
    }
    Ok(match target(connection, conversation_id)? {
        Ok((target, provider)) => Plan::Now { target, provider },
        Err(reason) => Plan::Unavailable(reason),
    })
}

/// What `/compact` does in posted discussion `conversation_id` of `owner` now, for the composer
/// ([`plan`]). Reads only; `directory` holds the saved Settings.
pub(super) fn command(
    connection: &Connection,
    directory: &Path,
    compactions: &Compactions,
    owner: &DiscussionOwner,
    conversation_id: &str,
) -> Result<CompactCommand, WorkbenchError> {
    Ok(plan(connection, directory, compactions, owner, conversation_id)?.command())
}

/// The open agent context of `conversation_id` that Compact now may compact, with the provider it
/// is bound to (its continuity record), or why there is none: no open context bound to a provider
/// session with a turn in it; a context that cannot continue ([`continuity::unusable`], or one
/// whose latest turn used another provider, which the next admission ends); a provider that
/// cannot compact it ([`ProviderKind::compact_now`]).
fn target(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Result<(CompactionTarget, ProviderKind), CompactUnavailableReason>, WorkbenchError> {
    use CompactUnavailableReason::{ContextCannotContinue, NoContext, ProviderCannotCompact};
    let Some(context_id) = connection
        .query_row(
            "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
            [conversation_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(Err(NoContext));
    };
    // The context's own binding: its thread, provider and boundary are written together.
    let bound = connection
        .query_row(
            "SELECT provider_thread_id,provider,boundary,policy_version
             FROM agent_continuity WHERE context_id=?1",
            [&context_id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((Some(thread_id), Some(provider), Some(boundary), policy_version)) = bound else {
        return Ok(Err(NoContext));
    };
    // Only the model (with its provider) and level of the latest turn, not its whole snapshot:
    // the composer reads this on every refresh.
    let latest = connection
        .query_row(
            "SELECT json_extract(snapshot,'$.requested_model'),
                    json_extract(snapshot,'$.requested_reasoning_effort')
             FROM agent_runs WHERE conversation_id=?1
                 AND json_extract(snapshot,'$.context_id')=?2 ORDER BY ordinal DESC LIMIT 1",
            [conversation_id, &context_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((model, reasoning_effort)) = latest else {
        return Ok(Err(NoContext));
    };
    let model: ModelRef = serde_json::from_str(&model)?;
    // A context whose latest turn used another provider is ended by its next admission.
    if ProviderKind::from_id(&provider) != Some(model.provider)
        || continuity::unusable(
            connection,
            continuity::Owner::Discussion(conversation_id),
            &context_id,
            None,
        )?
    {
        return Ok(Err(ContextCannotContinue));
    }
    let provider = model.provider;
    let boundary: Value = serde_json::from_str(&boundary)?;
    if provider.compact_now(Some(&boundary)) != UsageActionSupport::Available {
        return Ok(Err(ProviderCannotCompact { provider }));
    }
    Ok(Ok((
        CompactionTarget {
            context_id,
            thread_id,
            model,
            reasoning_effort,
            boundary,
            policy_version,
        },
        provider,
    )))
}

impl Workbench {
    /// Does what `/compact` does in the discussion now (see the module documentation), and posts
    /// nothing. In One session it sets the worker's "Compact before next request" and returns
    /// [`CompactionOutcome::ScheduledBeforeNextRequest`]. Otherwise the provider compacts the
    /// discussion's context where its turns run; `cancellation` stops it (also
    /// [`Self::stop_all_agents`]). On success the next turn states everything again.
    ///
    /// Errors: the refusal of each [`CompactUnavailableReason`] (`Conflict` for no context, a
    /// reserved turn or another compaction; `Unavailable` for a provider that cannot compact or a
    /// context that cannot continue) and a stale One session queue; `Unavailable` for a failed or
    /// uncertain compaction; `ContextRefused` when the provider cannot resume the context;
    /// `ProjectNotTrusted`; `Cancelled`.
    pub fn compact_agent_context(
        &self,
        conversation_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CompactionOutcome, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let _temporary_files = self.temporary_files_lease()?;
        let (target, provider, owner, _reservation) = {
            let state = self.writer()?;
            let connection = &state.store.connection;
            crate::conversations::deletion::require_live(connection, conversation_id)?;
            let owner = crate::conversations::required_conversation(connection, conversation_id)?
                .owner()?;
            crate::projects::require_trusted_owner(connection, &owner)?;
            match plan(
                connection,
                &state.store.directory,
                &self.agents.compactions,
                &owner,
                conversation_id,
            )? {
                Plan::Now { target, provider } => {
                    let reservation =
                        self.begin_compaction(&state, conversation_id, cancellation)?;
                    (target, provider, owner, reservation)
                }
                Plan::BeforeNextRequest { specification_id } => {
                    let revision: i64 = connection.query_row(
                        "SELECT revision FROM editing_specs WHERE specification_id=?1",
                        [&specification_id],
                        |row| row.get(0),
                    )?;
                    scheduling::choose_next_context(&state, &specification_id, revision, true)?;
                    return Ok(CompactionOutcome::ScheduledBeforeNextRequest);
                }
                Plan::Unavailable(reason) => return Err(reason.refusal()),
            }
        };
        cancellation.check()?;
        let stop = StopCheckpoint::from(cancellation);
        let repository = RepositoryContext::resolve_owner(&self.core, &owner)?;
        let data = self.core.directory();
        // A context bound to write its folder directly: a project's, or a specification's whose
        // turns edit in place (SPEC-035 D5).
        let direct_project = target.boundary["project_write_directory"].is_string()
            || target.boundary["requested"]["project_write_directory"].is_string();
        let workspace = match &owner {
            DiscussionOwner::Specification { .. } if direct_project => None,
            DiscussionOwner::Specification { .. } => {
                let path = workspace::working_directory(data, &target.context_id)?;
                if !path.is_dir() {
                    return Err(unavailable(
                        "The agent context's private copy is gone, so its session cannot be resumed. Your next message starts a new one.",
                    ));
                }
                // The spelling the context's turns recorded (`Preparation::working_directory`).
                Some(workspace::session_working_directory(
                    data,
                    &target.context_id,
                )?)
            }
            DiscussionOwner::Project { .. } => None,
        };
        let project_directory = match &owner {
            DiscussionOwner::Specification { specification_id } if direct_project => {
                let path = crate::specification(&self.core.catalog(), specification_id)?.path;
                Some(crate::platform::canonicalize(std::path::Path::new(&path))?)
            }
            DiscussionOwner::Project { project_id } if direct_project => {
                let (path, identity): (String, String) = self.core.reads()?.query_row(
                    "SELECT path,identity FROM projects WHERE id=?1 AND opened=1",
                    [project_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                crate::files::open_root(std::path::Path::new(&path), Some(&identity))?;
                Some(crate::platform::canonicalize(std::path::Path::new(&path))?)
            }
            _ => None,
        };
        // A historical creation revision keeps its staging boundary even during compaction.
        // A later ordinary project turn must still negotiate a new direct-write context.
        let new_specification =
            if matches!(&owner, DiscussionOwner::Project { .. }) && !direct_project {
                let path = new_specification::path(data, &target.context_id)?;
                std::fs::create_dir_all(&path)?;
                Some(crate::platform::canonicalize(&path)?)
            } else {
                None
            };
        let directory = data.join(DIRECTORY).join(uuid::Uuid::new_v4().to_string());
        let (capture, scratch) = capture::session_folders(&directory)?;
        // Compact resumes only compatible tools. A changed set needs a normal turn first,
        // which can restart the provider and replay the captured discussion.
        let extensions = capture::extensions_for_conversation(&self.core, conversation_id)?;
        // A specification discussion's context has PeerSpec's own tools in every session, so
        // its compaction keeps the same servers (and Claude Code keeps its process).
        let peer_spec_tools = match &owner {
            DiscussionOwner::Specification { .. } => Some(
                self.core
                    .peer_spec_tools()
                    .offer(&self.core, &target.context_id)?,
            ),
            DiscussionOwner::Project { .. } => None,
        };
        let place = SessionPlace {
            repository: &repository,
            capture: &capture,
            scratch: &scratch,
            workspace: workspace.as_deref(),
            new_specification: new_specification.as_deref(),
            project_directory: project_directory.as_deref(),
            extensions: &extensions,
            parent_workspace: None,
            access: super::continuity::bound_access(&target.boundary),
            peer_spec_tools: peer_spec_tools.as_ref(),
        };
        let outcome = match provider {
            ProviderKind::Codex => {
                providers::codex::compaction::compact_context(&self.core, &target, &place, &stop)
            }
            ProviderKind::ClaudeCode => {
                providers::claude::compaction::compact_context(&self.core, &target, &place, &stop)
            }
            ProviderKind::OpenCode => {
                providers::opencode::compact_context(&self.core, &target, &place, &stop)
            }
            ProviderKind::Antigravity => {
                Err(CompactUnavailableReason::ProviderCannotCompact { provider }.refusal())
            }
            // `target` offers no context of a provider that cannot compact.
            #[cfg(test)]
            ProviderKind::Fake => {
                Err(CompactUnavailableReason::ProviderCannotCompact { provider }.refusal())
            }
        };
        // The provider's outcome stands whether or not its temporary folder goes: a folder left
        // behind is handed to storage cleanup, which clears `agent-compactions`
        // (`storage_maintenance`), and the failure is logged by its kind only.
        if let Err(error) = std::fs::remove_dir_all(&directory) {
            crate::diagnostics_log::warning(
                "agent.compaction",
                format_args!(
                    "a compaction's temporary folder was left for storage cleanup ({:?})",
                    error.kind()
                ),
            );
        }
        outcome
    }
}

#[cfg(test)]
#[path = "compaction_tests.rs"]
mod tests;

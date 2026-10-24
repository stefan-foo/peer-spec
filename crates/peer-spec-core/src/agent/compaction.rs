//! Compact now: a person compacts their own agent's context of a discussion at once, outside a
//! turn (the composer's `/compact`, as in OpenCode's TUI). Nothing is posted to the discussion.
//!
//! [`Workbench::compact_agent_context`] reserves the discussion in memory under the writer
//! ([`Compactions`]): admission refuses the discussion's turn while it runs, and it is refused
//! while that turn is reserved. It then opens the context's provider session as the next turn
//! would and lets the provider compact it:
//!
//! - Codex: `thread/compact/start` on the resumed thread (`providers::codex::compaction`);
//! - Claude Code: the `/compact` command as the user message of the resumed session, confirmed by
//!   its `compact_boundary` (`providers::claude::compaction`);
//! - OpenCode 2.x: its server's `session.compact` route, confirmed by `session.compaction.ended`
//!   (`providers::opencode`). OpenCode 1.x over ACP cannot ([`support`]).
//!
//! The provider's compaction clears what the context is on record as having received
//! ([`super::continuity::compacted`]), so its next turn states everything again (SPEC-026 D7). The
//! reservation is in memory only: a compaction never outlives the process, and an interrupted one
//! has already cleared that record.
//!
//! Dependency direction: uses `continuity`, `workspace`, `new_specification`, the repository
//! context and the provider modules; the interface calls it as a cancellable long operation.
use super::{
    ModelRef, ProviderKind, UsageActionSupport, capture::SessionPlace,
    new_specification, providers, repository::RepositoryContext, stop::StopCheckpoint,
    unavailable, workspace,
};
use crate::conversations::DiscussionOwner;
use crate::execution::recover_lock;
use crate::{Cancellation, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// The temporary folder of running compactions (a capture and a scratch each), removed when the
/// compaction ends and by storage cleanup.
pub(crate) const DIRECTORY: &str = "agent-compactions";

/// What Compact now did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CompactionOutcome {
    /// The provider compacted the context; its next turn states everything again.
    Compacted,
    /// The provider found nothing to compact (Claude Code: not enough messages yet) and left the
    /// context as it was.
    NothingToCompact,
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
/// cancellation. Owned by the agent runtime; entries are removed by their guards.
#[derive(Default)]
pub(crate) struct Compactions(Mutex<HashMap<String, Cancellation>>);

/// A discussion's entry in [`Compactions`]; removed on drop.
struct CompactionGuard<'a> {
    compactions: &'a Compactions,
    conversation_id: String,
}

impl Compactions {
    /// Reserves `conversation_id`. Call under the writer, after the turn reservation check.
    fn begin(
        &self,
        conversation_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CompactionGuard<'_>, WorkbenchError> {
        let mut running = recover_lock(&self.0);
        if running.contains_key(conversation_id) {
            return Err(WorkbenchError::Conflict(
                "Your agent is already compacting its context.".into(),
            ));
        }
        running.insert(conversation_id.to_owned(), cancellation.clone());
        Ok(CompactionGuard {
            compactions: self,
            conversation_id: conversation_id.to_owned(),
        })
    }

    /// Whether the agent context of `conversation_id` is compacting; admission refuses its turn.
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

impl Drop for CompactionGuard<'_> {
    fn drop(&mut self) {
        recover_lock(&self.compactions.0).remove(&self.conversation_id);
    }
}

/// The refusal of a discussion whose turn is reserved.
pub(super) fn compacting() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Your agent is compacting its context. Send again when it is done.".into(),
    )
}

/// Whether Compact now is offered for a context of `provider` bound with `boundary`: as the
/// provider's usage table says ([`ProviderKind::usage`]), except an OpenCode context, which can
/// compact on the 2.x server (contract 2 of its boundary) and not over ACP (OpenCode 1.x).
pub(super) fn support(provider: ProviderKind, boundary: Option<&Value>) -> UsageActionSupport {
    match provider {
        ProviderKind::OpenCode if boundary.is_some_and(|boundary| boundary["contract"] == 2) => {
            UsageActionSupport::Available
        }
        _ => provider.usage().compact_now,
    }
}

impl Workbench {
    /// Compacts the discussion's agent context now, outside a turn, and posts nothing (Compact
    /// now, see the module documentation). The provider runs where the context's turns run;
    /// `cancellation` stops it (also [`Self::stop_all_agents`]). On success the next turn
    /// states everything again.
    ///
    /// Errors: `Conflict` while the discussion's turn is reserved or another compaction of it
    /// runs, and when it has no agent context to compact yet; `Unavailable` when the context's
    /// provider cannot compact now or the context cannot continue, and for a failed or
    /// uncertain compaction; `ContextRefused` when the provider cannot resume the context;
    /// `ProjectNotTrusted`; `Cancelled`.
    pub fn compact_agent_context(
        &self,
        conversation_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CompactionOutcome, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let _temporary_files = self.temporary_files_lease()?;
        let (target, owner, provider, _reservation) = {
            let state = self.writer()?;
            let connection = &state.store.connection;
            crate::conversations::deletion::require_live(connection, conversation_id)?;
            let owner =
                crate::conversations::required_conversation(connection, conversation_id)?
                    .owner()?;
            match &owner {
                DiscussionOwner::Specification { specification_id } => {
                    crate::projects::require_trusted_specification(connection, specification_id)?;
                }
                DiscussionOwner::Project { project_id } => {
                    crate::projects::require_trusted_project(connection, project_id)?;
                }
            }
            let reserved: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE conversation_id=?1 AND editing_worker=0 AND ask=0)",
                [conversation_id],
                |row| row.get(0),
            )?;
            if reserved {
                return Err(WorkbenchError::Conflict(
                    "Wait for the agent's turn to finish before compacting its context.".into(),
                ));
            }
            let (target, provider) = target(connection, conversation_id)?;
            let reservation = self.agents.compactions.begin(conversation_id, cancellation)?;
            (target, owner, provider, reservation)
        };
        cancellation.check()?;
        let stop = StopCheckpoint::from(cancellation);
        let repository = RepositoryContext::resolve_owner(&self.core, &owner)?;
        let data = self.core.directory();
        let workspace = match owner {
            DiscussionOwner::Specification { .. } => {
                let path = workspace::working_directory(data, &target.context_id)?;
                if !path.is_dir() {
                    return Err(unavailable(
                        "The agent context's private copy is gone, so its session cannot be resumed. Your next message starts a new one.",
                    ));
                }
                Some(path)
            }
            DiscussionOwner::Project { .. } => None,
        };
        let new_specification = match workspace {
            Some(_) => None,
            None => {
                let path = new_specification::path(data, &target.context_id)?;
                std::fs::create_dir_all(&path)?;
                Some(crate::platform::canonicalize(&path)?)
            }
        };
        let directory = data
            .join(DIRECTORY)
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(directory.join("capture"))?;
        std::fs::create_dir(directory.join("scratch"))?;
        let directory_path = crate::platform::canonicalize(&directory)?;
        let (capture, scratch) = (directory_path.join("capture"), directory_path.join("scratch"));
        let place = SessionPlace {
            repository: &repository,
            capture: &capture,
            scratch: &scratch,
            workspace: workspace.as_deref(),
            new_specification: new_specification.as_deref(),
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
            #[cfg(test)]
            ProviderKind::Fake => Err(cannot_compact(provider)),
        };
        let cleanup = std::fs::remove_dir_all(&directory);
        let outcome = outcome?;
        cleanup?;
        Ok(outcome)
    }
}

/// The refusal when `provider` cannot compact the context now.
fn cannot_compact(provider: ProviderKind) -> WorkbenchError {
    unavailable(&format!(
        "{} cannot compact its context in Peer Spec.",
        provider.display_name()
    ))
}

/// The refusal when the discussion has no agent context to compact.
fn nothing_to_compact() -> WorkbenchError {
    WorkbenchError::Conflict("Your agent has no context to compact in this discussion yet.".into())
}

/// The open agent context of `conversation_id` that Compact now may compact, with its provider.
///
/// Errors: no open context bound to a provider session, or no turn in it (`Conflict`); a context
/// that cannot continue (a fenced delivery or a refusal: its next turn starts a new one) or whose
/// provider cannot compact (`Unavailable`).
fn target(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(CompactionTarget, ProviderKind), WorkbenchError> {
    let Some((context_id, thread_id)) = connection
        .query_row(
            "SELECT context_id,provider_thread_id FROM agent_contexts
             WHERE conversation_id=?1 AND closed_reason IS NULL",
            [conversation_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )
        .optional()?
    else {
        return Err(nothing_to_compact());
    };
    let Some(thread_id) = thread_id else {
        return Err(nothing_to_compact());
    };
    let latest: Option<String> = connection
        .query_row(
            "SELECT snapshot FROM agent_runs WHERE conversation_id=?1
                 AND json_extract(snapshot,'$.context_id')=?2 ORDER BY ordinal DESC LIMIT 1",
            [conversation_id, &context_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(latest) = latest else {
        return Err(nothing_to_compact());
    };
    let latest: super::AgentRun = serde_json::from_str(&latest)?;
    let continuity = connection
        .query_row(
            "SELECT provider_thread_id,provider,boundary,pending_run_id,policy_version
             FROM agent_continuity WHERE context_id=?1",
            [&context_id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()?;
    let provider = latest.requested_model.provider;
    let Some((Some(bound_thread), Some(bound_provider), Some(boundary), None, policy_version)) =
        continuity
    else {
        return Err(cannot_continue());
    };
    if bound_thread != thread_id || bound_provider != provider.id() || latest.context_refused {
        return Err(cannot_continue());
    }
    let boundary: Value = serde_json::from_str(&boundary)?;
    if support(provider, Some(&boundary)) != UsageActionSupport::Available {
        return Err(cannot_compact(provider));
    }
    Ok((
        CompactionTarget {
            context_id,
            thread_id,
            model: latest.requested_model,
            reasoning_effort: latest.requested_reasoning_effort,
            boundary,
            policy_version,
        },
        provider,
    ))
}

/// The refusal of a context whose next turn starts a new one anyway.
fn cannot_continue() -> WorkbenchError {
    unavailable("Your agent's context cannot continue, so there is nothing to compact. Your next message starts a new one.")
}

#[cfg(test)]
#[path = "compaction_tests.rs"]
mod tests;

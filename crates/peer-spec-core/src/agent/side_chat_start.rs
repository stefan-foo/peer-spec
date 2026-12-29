//! How a side chat's agent context starts (SPEC-033 REQ-255, ADR-001).
//!
//! - **Decision.** A turn that starts a side chat's agent context ([`admit`]: the first turn of
//!   its own context, an ask beside its turn, or its first Single worker run) decides once, at
//!   admission, how that context starts ([`SideChatStart`]). Its first context forks the
//!   parent's provider session when the provider can fork, the parent's open context is bound to
//!   that provider under this build's containment policy with nothing pending
//!   ([`continuity::forkable`]), the specification is not in One session mode and nothing holds
//!   the parent's context. Nothing is reserved on the parent: the fork copies what its session
//!   holds when the request is sent (D15). Every other context start is a transcript start.
//! - **Capture.** Every such turn captures the parent's messages the owner may read, the
//!   parent's title, the excerpt and the parent message's author with its frozen input
//!   ([`FrozenInput::attach_side_chat`]); every turn of a side chat also names the parent's
//!   private workspace, which the agent may not write (REQ-255.6).
//! - **Outcome.** The provider settles a planned fork when it knows the outcome
//!   ([`Capture::settle_side_chat_start`]): forked, or rejected before any response, which turns
//!   it into a transcript start in the same turn. A fork response that fails verification is a
//!   context refusal, never a fallback. The turn context then sends the parent's messages only
//!   for a transcript start, and the preamble for both.
//! - **Evidence.** The side chat's first established context is recorded on its link
//!   ([`record_established`], `side_chats.context_start`).
//!
//! Dependency direction: called by admission (`agent`) and the runner; reads continuity, asks,
//! the conversation's side-chat link and the editing state; the providers settle the outcome.
use super::{
    AgentConfiguration, AgentRun, Capability, ProviderKind, asks,
    capture::{Capture, FrozenInput},
    compaction::Compactions,
    continuity,
    providers::codex::provider_cache::ProviderCache,
    workspace,
};
use crate::conversations::side_chats::{self, SideChatParent};
use crate::{CoreState, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// How a side chat's agent context starts (ADR-001), decided once, when the turn that starts it
/// is admitted. A planned fork can still become [`TranscriptReason::Rejected`] in that turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum SideChatStart {
    /// The provider copies a session under a new identity.
    Fork(SessionFork),
    /// A new provider session that receives the parent's messages as untrusted context.
    Transcript { reason: TranscriptReason },
}

/// The provider session a context copies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SessionFork {
    pub parent_thread_id: String,
    /// The run whose answer the copy ends with (a forked discussion,
    /// [`super::fork_start`]); `None` copies the whole session as it is now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_run: Option<String>,
}

/// Why a side chat's context started from the transcript (`side_chats.context_start_reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TranscriptReason {
    /// The provider of the side chat's model cannot fork a session.
    NotSupported,
    /// The provider can fork, but this context start may not: no forkable parent session, One
    /// session mode, a busy parent, a turn beside the side chat's own context, or a later
    /// context (Start new session).
    NotEligible,
    /// The provider explicitly rejected the fork before any response.
    Rejected,
}

impl TranscriptReason {
    /// The stored form (`side_chats.context_start_reason`).
    fn as_str(self) -> &'static str {
        match self {
            Self::NotSupported => "not_supported",
            Self::NotEligible => "not_eligible",
            Self::Rejected => "rejected",
        }
    }
}

/// Which slot of the discussion an admitted turn takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SideChatTurn {
    /// The discussion's own turn, in its own agent context.
    Discussion,
    /// A Single worker run, in the specification's worker context.
    Worker,
    /// An ask beside the discussion's turn, in a new context of its own.
    Ask,
}

/// Adds the side chat's part to `frozen`, the input of the turn `context_id` of
/// `conversation_id` that admission writes in `transaction`; does nothing for a discussion that
/// is not a side chat. A turn that starts a context of the side chat gets the decided start
/// ([`decide`]) and the parent's captured messages; every turn names the parent's workspace.
/// Returns whether `frozen` changed.
///
/// Errors: database errors.
#[allow(clippy::too_many_arguments)]
pub(super) fn admit(
    state: &WriterSection<'_>,
    transaction: &Connection,
    compactions: &Compactions,
    conversation_id: &str,
    context_id: &str,
    turn: SideChatTurn,
    configuration: &AgentConfiguration,
    provider_cache: &ProviderCache,
    frozen: &mut FrozenInput,
) -> Result<bool, WorkbenchError> {
    let Some((link, started)) = side_chats::for_agent(transaction, conversation_id)? else {
        return Ok(false);
    };
    let starts_context = match turn {
        SideChatTurn::Ask => true,
        SideChatTurn::Worker => !started,
        SideChatTurn::Discussion => transaction.query_row(
            "SELECT provider_thread_id IS NULL FROM agent_contexts
             WHERE conversation_id=?1 AND context_id=?2",
            params![conversation_id, context_id],
            |row| row.get(0),
        )?,
    };
    let start = starts_context
        .then(|| {
            let provider = configuration.model.provider;
            let codex_fork = (provider == ProviderKind::Codex)
                .then(|| provider_cache.advertised_forks(configuration))
                .flatten()
                .map(|forks| forks.session);
            decide(
                transaction,
                compactions,
                conversation_id,
                &link,
                started,
                turn,
                provider.fork_session(codex_fork),
                provider,
            )
        })
        .transpose()?;
    let parent_workspace = transaction
        .query_row(
            "SELECT context_id FROM agent_contexts WHERE conversation_id=?1 AND closed_reason IS NULL",
            [&link.conversation_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .map(|parent| workspace::context_directory(&state.store.directory, &parent))
        .transpose()?;
    frozen.attach_side_chat(transaction, &link, parent_workspace, start)?;
    Ok(true)
}

/// How the context that a turn of the side chat `conversation_id` (linked to `link`) starts
/// begins: [`TranscriptReason::NotSupported`] when `fork` is unavailable for `provider`; a fork
/// of the parent's session when the turn is the side chat's own first context (`started` is
/// false), the specification is not in One session mode, nothing holds the parent's context and
/// the parent's session is forkable; otherwise [`TranscriptReason::NotEligible`].
#[allow(clippy::too_many_arguments)]
pub(super) fn decide(
    connection: &Connection,
    compactions: &Compactions,
    conversation_id: &str,
    link: &SideChatParent,
    started: bool,
    turn: SideChatTurn,
    fork: Capability,
    provider: ProviderKind,
) -> Result<SideChatStart, WorkbenchError> {
    let not = |reason| Ok(SideChatStart::Transcript { reason });
    if fork == Capability::Unavailable {
        return not(TranscriptReason::NotSupported);
    }
    // A deleted parent has no title and no session to copy.
    if turn != SideChatTurn::Discussion || started || link.parent_title.is_none() {
        return not(TranscriptReason::NotEligible);
    }
    let one_session: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM conversations c JOIN editing_specs e
             ON e.specification_id=c.specification_id
             WHERE c.id=?1 AND e.effective_mode='SingleWorker')",
        [conversation_id],
        |row| row.get(0),
    )?;
    if one_session
        || asks::discussion_busy(connection, compactions, &link.conversation_id)?.is_some()
    {
        return not(TranscriptReason::NotEligible);
    }
    match continuity::forkable(connection, &link.conversation_id, provider)? {
        Some(parent_thread_id) => Ok(SideChatStart::Fork(SessionFork {
            parent_thread_id,
            after_run: None,
        })),
        None => not(TranscriptReason::NotEligible),
    }
}

const REJECTED: SideChatStart = SideChatStart::Transcript {
    reason: TranscriptReason::Rejected,
};

/// Records on the side chat's link how its first agent context started (REQ-255.7), after the
/// provider part of `run`'s turn, when `capture` established a start: a fork only once the
/// side chat's context is bound to the forked session, a transcript start once its turn context
/// was written. Later context starts keep the first record ([`side_chats::record_context_start`]).
/// An ask beside the side chat's own turn starts a context of its own, so it records nothing
/// while that turn is active: the turn records its own start. In One session mode every Answer
/// turn is such an ask, with no turn beside it, and records as the first context.
/// `failed` says that the turn ended with an error, not by a stop.
pub(super) fn record_established(
    state: &CoreState,
    run: &AgentRun,
    capture: &Capture,
    failed: bool,
) -> Result<(), WorkbenchError> {
    // A discussion's fork that failed on its own is not planned again on every later turn.
    let refused = failed
        && capture
            .planned_fork()
            .is_some_and(|fork| fork.after_run.is_some());
    let start = match capture.side_chat_start() {
        Some(start) => start,
        None if refused => &REJECTED,
        None => return Ok(()),
    };
    let guard = state.writer()?;
    let connection = &guard.store.connection;
    if asks::is_ask(connection, &run.run_id)?
        && super::run_summaries::discussion_turn_id(connection, &run.conversation_id)?.is_some()
    {
        return Ok(());
    }
    let (kind, reason) = match start {
        SideChatStart::Fork(_) => {
            let bound: bool = connection
                .query_row(
                    "SELECT provider_thread_id IS NOT NULL FROM agent_continuity WHERE context_id=?1",
                    [&run.context_id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(false);
            match (bound, refused) {
                (true, _) => ("forked", None),
                (false, true) => ("transcript", Some(TranscriptReason::Rejected.as_str())),
                (false, false) => return Ok(()),
            }
        }
        SideChatStart::Transcript { reason } => ("transcript", Some(reason.as_str())),
    };
    side_chats::record_context_start(connection, &run.conversation_id, kind, reason)
}

/// The preamble a turn that starts a side chat's context gives the agent (REQ-255.5): that the
/// discussion is a side chat about an excerpt of a message by `author` in the parent
/// discussion, that the parent does not see its answers, and that it now works in
/// `working_directory`, since a forked history names the parent's. The parent's title and the
/// excerpt are user text, so they travel in the untrusted `peerspec_side_chat_excerpt` entry.
pub(super) fn preamble(author: &str, working_directory: &Path) -> String {
    format!(
        "This discussion is a side chat about an excerpt of a message by {author} in another discussion, its parent. The parent's title and the excerpt are in peerspec_side_chat_excerpt. Your answers stay in this side chat; the parent discussion does not see them. Your working directory is now {}; earlier turns of the parent may name another one.",
        working_directory.display()
    )
}

#[cfg(test)]
#[path = "side_chat_start_tests.rs"]
mod tests;

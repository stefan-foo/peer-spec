//! How a forked discussion's agent context starts ([`crate::conversations::forks`]).
//!
//! The first own turn of a fork continues a copy of the provider session that wrote the answer the
//! fork starts at, cut right after that answer, so the agent knows what it knew then and the
//! provider can reuse its cache. Where that is not possible (the provider or the installed version
//! cannot cut a session, another provider was chosen, the session is gone) the turn starts a new
//! session, which receives the copied messages like the history of any discussion.
//!
//! The mechanism is the side chats' ([`super::side_chat_start`]): admission plans, the provider
//! settles the plan before anything is sent, and the outcome is recorded once. Unlike a side
//! chat's, the source may be working meanwhile: what it adds lies after the cut.
use super::{
    AgentConfiguration, AgentRun, Capability,
    capture::{Capture, FrozenInput},
    continuity, policy,
    providers::codex::provider_cache::ProviderCache,
    side_chat_start::{SessionFork, SideChatStart, SideChatTurn, TranscriptReason},
    workspace,
};
use crate::conversations::forks::{self, ForkPoint};
use crate::{WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;
use std::path::Path;

/// The agent context that wrote the answer a fork starts at.
struct Source {
    context_id: String,
    thread_id: String,
    /// The posted versions its session received, as `[id, version]`.
    received: Vec<(String, i64)>,
}

/// Adds the fork's part to `frozen`, the input of the turn `context_id` of `conversation_id` that
/// admission writes in `transaction`, when that turn starts the fork's own agent context. Returns
/// whether `frozen` changed.
///
/// Errors: database errors.
pub(super) fn admit(
    state: &WriterSection<'_>,
    transaction: &Connection,
    conversation_id: &str,
    context_id: &str,
    turn: SideChatTurn,
    configuration: &AgentConfiguration,
    provider_cache: &ProviderCache,
    frozen: &mut FrozenInput,
) -> Result<bool, WorkbenchError> {
    // A retried or queued input can carry the plan of an earlier turn.
    let replaced = frozen.detach_fork();
    if turn != SideChatTurn::Discussion {
        return Ok(replaced);
    }
    let Some(point) = forks::point(transaction, conversation_id)? else {
        return Ok(replaced);
    };
    let unbound: bool = transaction.query_row(
        "SELECT provider_thread_id IS NULL FROM agent_contexts
         WHERE conversation_id=?1 AND context_id=?2",
        params![conversation_id, context_id],
        |row| row.get(0),
    )?;
    if point.started || !unbound {
        return Ok(replaced);
    }
    let provider = configuration.model.provider;
    let source = source(transaction, &point, provider.id())?;
    let start = if provider.fork_at_answer(provider_cache.advertised_forks(configuration))
        == Capability::Unavailable
    {
        SideChatStart::Transcript {
            reason: TranscriptReason::NotSupported,
        }
    } else if let Some(source) = &source {
        SideChatStart::Fork(SessionFork {
            parent_thread_id: source.thread_id.clone(),
            after_run: Some(point.run_id.clone()),
        })
    } else {
        SideChatStart::Transcript {
            reason: TranscriptReason::NotEligible,
        }
    };
    let (held, missing) = match (&start, &source) {
        (SideChatStart::Fork(_), Some(source)) => {
            held(transaction, conversation_id, &point.run_id, source)?
        }
        _ => Default::default(),
    };
    let source_workspace = source
        .map(|source| workspace::context_directory(&state.store.directory, &source.context_id))
        .transpose()?;
    frozen.attach_fork(start, held, &missing, source_workspace);
    Ok(true)
}

/// The context whose session wrote the answer at `point`, when `provider` still has it under this
/// build's containment policy. A One session worker's context is shared with other discussions, so
/// it is never copied.
fn source(
    connection: &Connection,
    point: &ForkPoint,
    provider: &str,
) -> Result<Option<Source>, WorkbenchError> {
    let found: Option<(String, String, String)> = connection
        .query_row(
            "SELECT c.context_id,c.provider_thread_id,c.sent_messages FROM agent_runs r
             JOIN agent_continuity c ON c.context_id=json_extract(r.snapshot,'$.context_id')
             WHERE r.id=?1 AND json_extract(r.snapshot,'$.status')='Completed'
               AND c.provider_thread_id IS NOT NULL AND c.provider=?2 AND c.policy_version=?3
               AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=r.id AND j.mode='SingleWorker')",
            params![point.run_id, provider, policy::CONTAINMENT_POLICY_VERSION],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    found
        .map(|(context_id, thread_id, received)| {
            Ok(Source {
                context_id,
                thread_id,
                received: serde_json::from_str(&received)?,
            })
        })
        .transpose()
}

/// The fork's copies that the session of `source` holds at the cut (first), and the others. It holds
/// its own answers, and what it received up to the message the last answer replies to or while it
/// wrote that answer (a steered message, an answer to its question). A message that was only
/// posted meanwhile reached the session later, so it is sent again.
fn held(
    connection: &Connection,
    conversation_id: &str,
    run_id: &str,
    source: &Source,
) -> Result<(HashSet<String>, HashSet<String>), WorkbenchError> {
    let ids = |sql: &str, id: &str| -> Result<HashSet<String>, WorkbenchError> {
        Ok(connection
            .prepare(sql)?
            .query_map([id], |row| row.get(0))?
            .collect::<Result<_, _>>()?)
    };
    let own = ids(
        "SELECT id FROM agent_runs WHERE json_extract(snapshot,'$.context_id')=?1",
        &source.context_id,
    )?;
    let during = ids(
        "SELECT message_id FROM agent_steering WHERE run_id=?1 AND status='Delivered'
         UNION SELECT message_id FROM agent_answers WHERE run_id=?1 AND message_id IS NOT NULL",
        run_id,
    )?;
    let mut copies = connection.prepare(
        "SELECT k.message_id,k.sources,m.ordinal<=(
             SELECT asked.ordinal FROM messages asked JOIN messages answer ON answer.replies_to=asked.id
             JOIN forked_messages copied ON copied.message_id=answer.id
             WHERE answer.conversation_id=?1 AND answer.companion_id IS NULL ORDER BY answer.ordinal DESC LIMIT 1)
         FROM forked_messages k JOIN messages m ON m.id=k.message_id WHERE m.conversation_id=?1",
    )?;
    let copies = copies.query_map([conversation_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<bool>>(2)?.unwrap_or(false),
        ))
    })?;
    let (mut held, mut missing) = (HashSet::new(), HashSet::new());
    for copy in copies {
        let (copy, sources, before) = copy?;
        let sources: Vec<(String, i64)> = serde_json::from_str(&sources)?;
        let holds = sources.iter().any(|source_version| {
            own.contains(&source_version.0)
                || ((before || during.contains(&source_version.0))
                    && source.received.contains(source_version))
        });
        if holds { &mut held } else { &mut missing }.insert(copy);
    }
    Ok((held, missing))
}

/// Records, right after `run`'s context was bound to the session `capture` forked, that the session
/// holds those copies: a turn that ends before its prompt then leaves nothing to send again.
pub(super) fn bound(
    connection: &Connection,
    run: &AgentRun,
    capture: &Capture,
) -> Result<(), WorkbenchError> {
    continuity::record_sent(connection, &run.context_id, capture.held_by_fork())
}

/// The runs that worked in the context of `run_id` after it: where a provider's copy of the session
/// must stop. Read after the provider's own history, so a run started meanwhile is known.
pub(super) fn later_runs(
    connection: &Connection,
    run_id: &str,
) -> Result<HashSet<String>, WorkbenchError> {
    Ok(connection
        .prepare(
            "SELECT later.id FROM agent_runs point JOIN agent_runs later
                 ON json_extract(later.snapshot,'$.context_id')=json_extract(point.snapshot,'$.context_id')
                AND later.ordinal>point.ordinal
             WHERE point.id=?1",
        )?
        .query_map([run_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

/// What the first turn of a fork tells an agent that continues a copied session: which discussion
/// this is now, and that it works in `working_directory`, since the copied turns name another one.
pub(super) fn preamble(working_directory: &Path) -> String {
    format!(
        "This discussion was forked from another one after your last answer. You remember that discussion up to there; it continues without you and does not see your answers here. Your working directory is now {}; earlier turns may name another one, and files may have changed since.",
        working_directory.display()
    )
}

#[cfg(test)]
#[path = "fork_start_tests.rs"]
mod tests;

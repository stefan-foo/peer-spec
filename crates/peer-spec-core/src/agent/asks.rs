//! Asks beside the discussion's turn: an answer-only request (`/ask`) that runs at once while the
//! discussion's own work turn is cooking, stopping or queued, in every editing mode.
//!
//! Such an ask is its own short-lived run in an *ask context*: a fresh agent context that is not
//! the discussion's open one (`agent_contexts`). It never touches that context's continuity
//! fence, never reserves the discussion's agent workspace and never derives a proposal: it works
//! in the owner's working directory with no writable folder but its scratch, as an answer. It
//! starts a new provider session that receives the whole discussion as Peer Spec records it
//! (the capture's messages), the same for every provider, and its context ends with the run.
//!
//! Persistence (schema 39): `agent_asks` names the runs that are asks beside the turn and the
//! provider thread each bound; a reservation of such a run has `ask=1`, so the discussion's
//! personal reservation does not refuse it, and at most one ask of a discussion is reserved at a
//! time. An ask counts toward the running-agent capacity like any run.
//!
//! An ask of a discussion with no turn in progress or queued is the discussion's own turn as
//! before (it continues the discussion's context). Either way, an ask waits for an ask already in
//! progress in the discussion as a follow-up of mode Ask (`follow_ups`), which that ask's end
//! delivers.
//!
//! Dependency direction: used by admission, continuity, follow-ups and the composer state;
//! depends on the run summaries' SQL conditions and the scheduling state.
use super::{ACTIVE_RUN, DISCUSSION_TURN};
use crate::WorkbenchError;
use rusqlite::{Connection, OptionalExtension, params};

/// Schema 38 → 39: the asks beside the discussion's turn. `agent_asks` is a new table; the run
/// reservations get `ask` (every existing reservation is not one), the personal reservation index
/// leaves asks out and `agent_ask_reservation` keeps at most one ask reserved per discussion. No
/// table is rebuilt. A schema 38 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_39(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE agent_asks (
             run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),
             conversation_id TEXT NOT NULL REFERENCES conversations(id),
             provider_thread_id TEXT);
         CREATE INDEX agent_asks_conversation ON agent_asks(conversation_id);
         ALTER TABLE agent_reservations ADD COLUMN ask INTEGER NOT NULL DEFAULT 0
             CHECK(ask IN (0,1));
         DROP INDEX agent_personal_reservation;
         CREATE UNIQUE INDEX agent_personal_reservation ON agent_reservations(conversation_id)
             WHERE editing_worker=0 AND ask=0;
         CREATE UNIQUE INDEX agent_ask_reservation ON agent_reservations(conversation_id)
             WHERE ask=1;",
    )?;
    Ok(())
}

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is an ask beside the
/// discussion's turn.
pub(crate) const ASK_RUN: &str = "EXISTS(SELECT 1 FROM agent_asks k WHERE k.run_id=r.id)";

/// SQL condition, for an `agent_runs` row aliased `r`, that the run answers only: its captured
/// action (or, before its capture is published, its admitted one) is an Answer.
const ANSWER_INTENT: &str = "COALESCE(
    (SELECT json_extract(c.manifest,'$.action.intent') FROM agent_captures c WHERE c.run_id=r.id),
    (SELECT json_extract(a.input,'$.manifest.action.intent') FROM agent_admissions a WHERE a.run_id=r.id))='Answer'";

/// Records the admitted run `run_id` as an ask beside the turn of `conversation_id`, in the
/// admission transaction.
pub(super) fn record(
    connection: &Connection,
    run_id: &str,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO agent_asks(run_id,conversation_id) VALUES(?1,?2)",
        params![run_id, conversation_id],
    )?;
    Ok(())
}

/// Whether `run_id` is an ask beside the discussion's turn, whatever its status.
pub(super) fn is_ask(connection: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_asks WHERE run_id=?1)",
        [run_id],
        |row| row.get(0),
    )?)
}

/// The provider thread an ask's context is bound to: `Some(None)` before it bound one, `None`
/// when `run_id` is no ask.
pub(super) fn provider_thread(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<Option<String>>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT provider_thread_id FROM agent_asks WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Binds ask `run_id`'s context to provider thread `thread_id`; returns the rows changed.
pub(super) fn bind(
    connection: &Connection,
    run_id: &str,
    thread_id: &str,
) -> Result<usize, WorkbenchError> {
    Ok(connection.execute(
        "UPDATE agent_asks SET provider_thread_id=?2 WHERE run_id=?1",
        params![run_id, thread_id],
    )?)
}

/// Whether an ask of `conversation_id` other than `except` is in progress: an ask beside the
/// turn, or the discussion's own turn when it answers only. Reads committed run states.
pub(super) fn in_progress(
    connection: &Connection,
    conversation_id: &str,
    except: Option<&str>,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM agent_runs r WHERE r.conversation_id=?1 AND r.id IS NOT ?2
                 AND {ACTIVE_RUN} AND ({ASK_RUN} OR ({DISCUSSION_TURN} AND {ANSWER_INTENT})))"
        ),
        params![conversation_id, except],
        |row| row.get(0),
    )?)
}

/// The discussion's ask beside its turn that is in progress, newest first; `None` when none is.
fn active_ask_id(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT r.id FROM agent_runs r WHERE r.conversation_id=?1 AND {ACTIVE_RUN} AND {ASK_RUN}
                 ORDER BY r.ordinal DESC LIMIT 1"
            ),
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// Whether the discussion's own turn is an ask: its turn in progress answers only.
pub(super) fn turn_answers_only(
    connection: &Connection,
    turn_run_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!("SELECT {ANSWER_INTENT} FROM agent_runs r WHERE r.id=?1"),
            [turn_run_id],
            |row| row.get::<_, Option<bool>>(0),
        )
        .optional()?
        .flatten()
        .unwrap_or(false))
}

/// Whether the run `run_id` was an ask: an ask beside the turn, or a turn that answered only.
pub(super) fn was_ask(connection: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(is_ask(connection, run_id)? || turn_answers_only(connection, run_id)?)
}

/// Whether the discussion's own turn is reserved: admitted and not yet settled, also while it
/// stops. The Single worker's run and an ask beside the turn hold slots of their own.
pub(super) fn turn_reserved(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_reservations
             WHERE conversation_id=?1 AND editing_worker=0 AND ask=0)",
        [conversation_id],
        |row| row.get(0),
    )?)
}

/// What holds the discussion's own agent context now: its reserved turn, or Compact now
/// (`compaction`, in memory only). Each keeps the other, and a new turn of the discussion, out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DiscussionBusy {
    Turn,
    Compacting,
}

/// What holds the discussion's own agent context now ([`DiscussionBusy`]), or `None`. Read under
/// the writer by admission and Compact now, so the two exclude each other.
pub(super) fn discussion_busy(
    connection: &Connection,
    compactions: &super::compaction::Compactions,
    conversation_id: &str,
) -> Result<Option<DiscussionBusy>, WorkbenchError> {
    if turn_reserved(connection, conversation_id)? {
        return Ok(Some(DiscussionBusy::Turn));
    }
    Ok(compactions
        .contains(conversation_id)
        .then_some(DiscussionBusy::Compacting))
}

/// Whether a new ask of `conversation_id` runs beside the discussion's turn rather than as that
/// turn: the discussion's own turn is in progress or reserved (also while it stops), a
/// look-again check holds its context (SPEC-024 §10), it has
/// editing work waiting or unsettled in an ordered queue, or its specification works in One
/// session, whose worker context no ask joins.
pub(super) fn runs_beside_turn(
    connection: &Connection,
    conversation_id: &str,
) -> Result<bool, WorkbenchError> {
    if super::discussion_turn_id(connection, conversation_id)?.is_some()
        || turn_reserved(connection, conversation_id)?
        || crate::design::look_again::pending_in_conversation(connection, conversation_id)?
    {
        return Ok(true);
    }
    Ok(connection.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE conversation_id=?1
                     AND mode!='ParallelSessions'
                     AND (state IN{} OR session_stop_until IS NOT NULL))
                 OR EXISTS(SELECT 1 FROM conversations c JOIN editing_specs e
                     ON e.specification_id=c.specification_id
                     WHERE c.id=?1 AND e.effective_mode='SingleWorker')",
            super::scheduling::UNSETTLED_STATES
        ),
        [conversation_id],
        |row| row.get(0),
    )?)
}

/// The refusal of an ask admitted while another ask of the discussion is in progress; a follow-up
/// of mode Ask waits for it instead.
pub(super) fn ask_in_progress() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Your agent is already answering a question in this discussion. Ask again when it has answered."
            .into(),
    )
}

/// The ask beside the discussion's turn in progress, for the composer's stop control.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AskInProgress {
    pub run_id: String,
    /// The person's question, the ask's triggering message as posted.
    pub question: String,
    /// A stop was requested and the ask has not settled yet.
    pub stop_requested: bool,
}

/// The discussion's ask beside its turn in progress, with its question; `None` when none runs.
pub(super) fn in_progress_detail(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<AskInProgress>, WorkbenchError> {
    let Some(run_id) = active_ask_id(connection, conversation_id)? else {
        return Ok(None);
    };
    // Admission writes the ask's input with the run, and its question is a posted message.
    let question: String = connection.query_row(
        "SELECT v.body FROM agent_admissions a
         JOIN messages m ON m.id=json_extract(a.input,'$.manifest.action.trigger_message_id')
         JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
         WHERE a.run_id=?1",
        [&run_id],
        |row| row.get(0),
    )?;
    Ok(Some(AskInProgress {
        stop_requested: super::persistence::cancellation_requested(connection, &run_id)?,
        question,
        run_id,
    }))
}

#[cfg(test)]
#[path = "asks_tests.rs"]
mod tests;

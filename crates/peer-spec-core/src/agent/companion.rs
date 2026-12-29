//! The second agent of a discussion ("companion" in code): opt-in, at most one per discussion, with a
//! provider, model and session of its own. It follows the discussion like an observer: it reads the
//! main agent's finished answers, usually says nothing, joins in when something matters, and answers
//! the messages the person addresses to it.
//!
//! Five concerns, each in one module; the rest of the core uses only what this one exports:
//!
//! - [`participant`]: who it is, its model and its provider session;
//! - [`attention`]: what it does about what happens in the discussion;
//! - [`speaking`]: what it is told, its tool `contribute`, and what is worth posting;
//! - [`exchange`]: whose turn it is between the two agents, the rounds, the pause and the ends;
//! - [`running`]: the lane of its runs, their admission, and publication.
//!
//! Rules that hold across them:
//!
//! - Its runs are read only, one at a time, in a lane ([`super::RunLane::Companion`]) and a context
//!   (`continuity`) of their own. They hold neither the discussion's turn nor its context, and
//!   nothing waits for them.
//! - The main agent answers its message by itself, it reads that answer, and so on, for at most
//!   [`EXCHANGE_ROUNDS`] rounds without the person. Every automatic step carries the `exchange`
//!   token it was decided under; the person's message, Stop, Remove, a change of model and Continue
//!   replace the token in the transaction that records them, so a step already on its way starts and
//!   posts nothing.
//! - Records refer to it by its id: `companion_runs` holds what each of its runs is for and has
//!   staged, `messages.companion_id` marks the messages it wrote or was sent. That a discussion has
//!   one is a unique index of `discussion_companions` alone. `exchange_turns` holds the main agent's
//!   automatic answers. Removing it deletes its own row only.
use crate::WorkbenchError;
use crate::conversations::Actor;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

mod attention;
mod changes;
mod exchange;
mod participant;
mod running;
mod speaking;
use changes::of_run as changes_of_run;
pub(super) use exchange::person_stopped;
pub(crate) use exchange::{
    PersonAct, automatic_run, pause_after_restart, person_acts, require_none,
};
pub(super) use participant::{Companion, bind, is_with_main_agent, provider_thread, taking_part};
pub use participant::{CompanionFailure, CompanionState};
pub(crate) use participant::{forget, keeps_context, state};
pub(super) use running::{answered_turn, commit_reading, left_unposted, posted};
pub(super) use speaking::*;

/// How many messages the companion writes before the exchange waits for the person.
pub(super) const EXCHANGE_ROUNDS: i64 = 5;

/// Schema 55 → 56: the second agent's records and its part in a message. Existing messages have
/// none, no existing reservation is its, and the discussion's personal reservation leaves it out.
/// No table is rebuilt.
pub(crate) fn upgrade_to_56(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE discussion_companions (
             id TEXT PRIMARY KEY,
             conversation_id TEXT NOT NULL REFERENCES conversations(id),
             model TEXT NOT NULL CHECK(json_valid(model)),
             reasoning_effort TEXT NOT NULL,
             context_id TEXT NOT NULL,
             provider_thread_id TEXT,
             -- The token every automatic step carries.
             exchange TEXT NOT NULL,
             -- 'going' from the second agent's message until silence or the person's message ends
             -- the exchange ('idle'), or it can only go on when the person says so ('paused').
             exchange_state TEXT NOT NULL DEFAULT 'idle'
                 CHECK(exchange_state IN ('idle','going','paused')),
             -- The second agent's messages since the person last wrote or continued.
             rounds INTEGER NOT NULL DEFAULT 0,
             -- The run the person stopped last, which may have ended already.
             stopped_run_id TEXT);
         -- The only place that allows a discussion one second agent.
         CREATE UNIQUE INDEX discussion_companion ON discussion_companions(conversation_id);
         CREATE TABLE companion_runs (
             run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),
             companion_id TEXT NOT NULL,
             kind TEXT NOT NULL CHECK(kind IN ('reading','reply')),
             message_id TEXT NOT NULL,
             message_version INTEGER NOT NULL,
             exchange TEXT NOT NULL,
             contribution TEXT);
         CREATE INDEX companion_runs_companion ON companion_runs(companion_id);
         CREATE UNIQUE INDEX companion_readings ON companion_runs(companion_id,message_id,exchange)
             WHERE kind='reading';
         CREATE TABLE exchange_turns (
             run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),
             message_id TEXT NOT NULL,
             exchange TEXT NOT NULL,
             UNIQUE(message_id,exchange));
         ALTER TABLE messages ADD COLUMN companion_id TEXT;
         ALTER TABLE agent_reservations ADD COLUMN companion_id TEXT;
         DROP INDEX agent_personal_reservation;
         CREATE UNIQUE INDEX agent_personal_reservation ON agent_reservations(conversation_id)
             WHERE editing_worker=0 AND ask=0 AND companion_id IS NULL;
         CREATE UNIQUE INDEX agent_companion_reservation ON agent_reservations(companion_id)
             WHERE companion_id IS NOT NULL;",
    )?;
    Ok(())
}

/// Schema 56 → 57: whether discussions may have a second agent, which they may at first.
pub(crate) fn upgrade_to_57(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE second_agent_settings (
             id INTEGER PRIMARY KEY CHECK(id=1),
             enabled INTEGER NOT NULL CHECK(enabled IN (0,1)));
         INSERT INTO second_agent_settings(id,enabled) VALUES(1,1);",
    )?;
    Ok(())
}

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is the companion's.
pub(crate) const COMPANION_RUN: &str = "EXISTS(SELECT 1 FROM companion_runs q WHERE q.run_id=r.id)";

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is an automatic one (a reading,
/// or the main agent's answer to the companion) that ended without a message: nobody asked for it,
/// so nothing shows it. Only why the main agent's answer failed is shown, until the person dismisses
/// it or the discussion goes on.
pub(crate) const UNSEEN_RUN: &str = "((EXISTS(SELECT 1 FROM companion_runs q WHERE q.run_id=r.id AND q.kind='reading')
        OR EXISTS(SELECT 1 FROM exchange_turns q WHERE q.run_id=r.id)
            AND NOT (json_extract(r.snapshot,'$.status') IN ('Failed','Interrupted')
                AND NOT EXISTS(SELECT 1 FROM agent_run_dismissals d WHERE d.run_id=r.id)
                AND NOT EXISTS(SELECT 1 FROM agent_runs n
                    WHERE n.conversation_id=r.conversation_id AND n.ordinal>r.ordinal)))
    AND json_extract(r.snapshot,'$.status') NOT IN ('Preparing','Running','WaitingForAnswers','Applying')
    AND NOT EXISTS(SELECT 1 FROM messages m WHERE m.id=r.id))";

/// What an agent turn of a discussion is for, where the companion comes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    /// The person's own turn with the main agent, as in a discussion with one agent.
    #[default]
    Ordinary,
    /// The main agent answers a message of the companion by itself.
    Exchange,
    /// The companion reads the main agent's finished answer and may contribute.
    Reading,
    /// The companion answers a message the person addressed to it.
    Reply,
}

impl Purpose {
    pub(super) fn is_ordinary(&self) -> bool {
        *self == Self::Ordinary
    }

    /// A run nobody asked for.
    pub(super) fn is_automatic(self) -> bool {
        matches!(self, Self::Exchange | Self::Reading)
    }

    /// The companion's own run, in its lane and in the context it keeps.
    pub(super) fn is_companion(self) -> bool {
        matches!(self, Self::Reading | Self::Reply)
    }
}

/// What the run `run_id` is for.
pub(super) fn purpose(connection: &Connection, run_id: &str) -> Result<Purpose, WorkbenchError> {
    let kind: Option<String> = connection
        .query_row(
            "SELECT kind FROM companion_runs WHERE run_id=?1
             UNION ALL SELECT 'exchange' FROM exchange_turns WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match kind.as_deref() {
        None => Purpose::Ordinary,
        Some("reading") => Purpose::Reading,
        Some("reply") => Purpose::Reply,
        Some(_) => Purpose::Exchange,
    })
}

/// Whether the second agent wrote the message of `actor` that `companion_id` marks, rather than
/// being sent it.
pub(super) fn wrote(companion_id: Option<&str>, actor: &str) -> bool {
    companion_id.is_some() && !is_sent_to(companion_id, actor)
}

/// Whether the person addressed the message of `actor` that `companion_id` marks to the second
/// agent.
pub(super) fn is_sent_to(companion_id: Option<&str>, actor: &str) -> bool {
    companion_id.is_some() && actor == Actor::LocalHuman.to_stored()
}

#[cfg(test)]
#[path = "companion_tests.rs"]
pub(super) mod tests;

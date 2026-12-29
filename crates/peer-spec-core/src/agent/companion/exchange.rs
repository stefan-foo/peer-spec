//! The exchange of a discussion's two agents: whose turn it is, how long it goes on without the
//! person, and what ends it.
//!
//! [`person_acts`] is the only place where what the person does meets the exchange. What the person
//! asks for is admitted as if no automatic run went on: where one is in the way, the admission
//! refuses with [`WorkbenchError::AutomaticRuns`] after all its own checks, and
//! [`Workbench::before_automatic_runs`] ends that run and admits once more.
use super::attention::{Attention, Happened, Situation, attention};
use super::participant::{Companion, chosen, taking_part};
use super::{EXCHANGE_ROUNDS, Purpose, purpose};
use crate::agent::{
    AGENT_CAPACITY, AgentRun, AgentRunStatus, DISCUSSION_TURN, RunLane, asks, continuity,
    follow_ups, persistence, run_summaries,
};
use crate::execution::recover_lock;
use crate::{Workbench, WorkbenchError};
use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, params};
use std::time::{Duration, Instant};

/// Run slots an automatic run leaves free, so it never makes the person wait for one.
const SLOTS_LEFT_FREE: i64 = 3;
/// How long the person's act waits for an automatic run it stopped: longer than a provider takes to
/// end an interrupted turn and then its process.
const STOP_WAIT: Duration = Duration::from_secs(20);

/// A run that nobody has to start: what it is for, whose exchange it belongs to and the message it
/// acts on.
pub(super) struct Step {
    pub purpose: Purpose,
    pub conversation_id: String,
    pub companion_id: String,
    pub message_id: String,
    /// The token it was decided under; `None` when the person continues the exchange with it, which
    /// gives it a new one.
    pub exchange: Option<String>,
    /// The failed answer to the person that a [`Purpose::Reply`] repeats.
    pub failed_run_id: Option<String>,
}

/// Where the exchange of the discussion's two agents stands (`exchange_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum ExchangeState {
    Idle,
    Going,
    Paused,
}

impl FromSql for ExchangeState {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "idle" => Ok(Self::Idle),
            "going" => Ok(Self::Going),
            "paused" => Ok(Self::Paused),
            other => Err(FromSqlError::Other(
                format!("Unrecognized exchange state {other:?}.").into(),
            )),
        }
    }
}

impl Workbench {
    /// Takes the discussion's exchange a step further after `run_id` ended and its discussion's
    /// follow-ups were settled: a finished answer is read, a message of the second agent is
    /// answered. Where a going exchange gets no next step, it waits for the person. A failure is
    /// logged with its code only.
    pub(in crate::agent) fn settle_exchange(&self, run_id: &str) {
        let warn = |error: WorkbenchError| {
            crate::diagnostics_log::warning(
                "agent.companion",
                format_args!("nothing followed run {run_id} ({})", error.code()),
            );
        };
        let goes_on = self.follow_run(run_id).unwrap_or_else(|error| {
            warn(error);
            false
        });
        if !goes_on && let Err(error) = self.pause_after(run_id) {
            warn(error);
        }
    }

    /// Starts what follows `run_id`. `false` when an exchange may be left without a next step.
    fn follow_run(&self, run_id: &str) -> Result<bool, WorkbenchError> {
        let step = {
            let reads = self.core.reads()?;
            // Most discussions have no second agent, so nothing more is read.
            let conversation_id: Option<String> = reads
                .query_row(
                    "SELECT r.conversation_id FROM agent_runs r
                     JOIN discussion_companions d ON d.conversation_id=r.conversation_id
                     WHERE r.id=?1",
                    [run_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(conversation_id) = conversation_id else {
                return Ok(true);
            };
            let (Some(run), Some(companion)) = (
                persistence::load(&reads, run_id)?,
                chosen(&reads, &conversation_id)?,
            ) else {
                return Ok(false);
            };
            if run.status == AgentRunStatus::Completed {
                step_after(&reads, run_id, companion)?
            } else {
                question_again(&reads, &run, companion)?
            }
        };
        let Some(step) = step else {
            return Ok(false);
        };
        let started = self.start_step(&step);
        if started.is_err() && step.purpose == Purpose::Reading {
            self.pause_unread(&step)?;
        }
        started
    }

    /// An answer whose reading could not start waits for the person, who learns the reason when the
    /// two are let continue. Not after a newer message, nor where that reading started before.
    fn pause_unread(&self, step: &Step) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let paused = state.store.connection.execute(
            "UPDATE discussion_companions SET exchange_state='paused'
             WHERE conversation_id=?1 AND exchange=?2
               AND ?3=(SELECT id FROM messages WHERE conversation_id=?1 ORDER BY ordinal DESC LIMIT 1)
               AND NOT EXISTS(SELECT 1 FROM companion_runs q WHERE q.kind='reading'
                   AND q.companion_id=discussion_companions.id AND q.message_id=?3 AND q.exchange=?2)",
            params![step.conversation_id, step.exchange, step.message_id],
        )?;
        if paused != 0 {
            run_summaries::turn_changed(&state.store.connection, &step.conversation_id)?;
            crate::conversations::publish_changed(&state, &step.conversation_id)?;
        }
        Ok(())
    }

    /// A going exchange whose run `run_id` ended without a next step waits for the person.
    fn pause_after(&self, run_id: &str) -> Result<(), WorkbenchError> {
        // Usually nothing waits, so no writer is waited for.
        let conversation_id: Option<String> = self
            .core
            .reads()?
            .query_row(
                &format!(
                    "SELECT r.conversation_id FROM agent_runs r
                     JOIN discussion_companions d ON d.conversation_id=r.conversation_id
                     WHERE r.id=?1 AND d.exchange_state='going' AND ({DISCUSSION_TURN}
                         OR EXISTS(SELECT 1 FROM companion_runs q
                             WHERE q.run_id=r.id AND q.kind='reading'))"
                ),
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(conversation_id) = conversation_id else {
            return Ok(());
        };
        let state = self.writer()?;
        let paused = state.store.connection.execute(
            "UPDATE discussion_companions SET exchange_state='paused'
             WHERE conversation_id=?1 AND exchange_state='going'
               AND NOT EXISTS(SELECT 1 FROM agent_reservations r WHERE r.conversation_id=?1
                   AND r.run_id IN (SELECT run_id FROM companion_runs WHERE kind='reading'
                       UNION ALL SELECT run_id FROM exchange_turns))",
            [&conversation_id],
        )?;
        if paused != 0 {
            run_summaries::turn_changed(&state.store.connection, &conversation_id)?;
            crate::conversations::publish_changed(&state, &conversation_id)?;
        }
        Ok(())
    }

    /// Lets the discussion's two agents go on after their exchange stopped or paused, for another
    /// [`EXCHANGE_ROUNDS`] rounds, from the latest message.
    ///
    /// Errors: `Conflict` when the exchange does not wait for the person or cannot go on now; it
    /// then waits as before.
    pub fn continue_exchange(&self, conversation_id: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let refused =
            || WorkbenchError::Conflict("The two agents cannot continue here now.".into());
        let step = {
            let reads = self.core.reads()?;
            let companion = taking_part(&reads, conversation_id)?.ok_or_else(refused)?;
            let (message_id, of_second): (String, bool) = reads.query_row(
                "SELECT id,companion_id IS NOT NULL FROM messages WHERE conversation_id=?1
                 ORDER BY ordinal DESC LIMIT 1",
                [conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Step {
                purpose: if of_second {
                    Purpose::Exchange
                } else {
                    Purpose::Reading
                },
                conversation_id: companion.conversation_id,
                companion_id: companion.id,
                message_id,
                exchange: None,
                failed_run_id: None,
            }
        };
        if self.start_step(&step)? {
            Ok(())
        } else {
            Err(refused())
        }
    }

    /// Whether `step` is what the discussion needs now, in the transaction that admits it. A step
    /// the person continues with first renews the exchange of `companion`.
    pub(super) fn is_due(
        &self,
        connection: &Connection,
        step: &Step,
        companion: &mut Companion,
    ) -> Result<bool, WorkbenchError> {
        let conversation_id = step.conversation_id.as_str();
        if companion.id != step.companion_id {
            return Ok(false);
        }
        match &step.exchange {
            Some(token) if companion.exchange != *token => return Ok(false),
            Some(_) => {}
            None if companion.state != ExchangeState::Paused => return Ok(false),
            None => {
                person_acts(connection, conversation_id, PersonAct::Continued)?;
                let Some(renewed) = chosen(connection, conversation_id)? else {
                    return Ok(false);
                };
                *companion = renewed;
            }
        }
        if let Some(failed_run_id) = &step.failed_run_id {
            let now = self.situation(connection, companion, &step.message_id)?;
            return Ok(is_newest_reply(connection, conversation_id, failed_run_id)?
                && attention(Happened::Addressed, &now) == Attention::Answer);
        }
        if step.purpose == Purpose::Reading {
            let now = self.situation(connection, companion, &step.message_id)?;
            let happened = answered(connection, &step.message_id)?;
            return Ok(attention(happened, &now) == Attention::Read);
        }
        Ok(
            awaits_main_agent(connection, conversation_id, &step.message_id)?
                && !is_working(connection, &companion.id)?
                && self.is_undisturbed(connection, conversation_id)?,
        )
    }

    /// The discussion as the second agent's [`attention`] judges it, about the message
    /// `message_id`.
    pub(super) fn situation(
        &self,
        connection: &Connection,
        companion: &Companion,
        message_id: &str,
    ) -> Result<Situation, WorkbenchError> {
        let conversation_id = companion.conversation_id.as_str();
        Ok(Situation {
            working: is_working(connection, &companion.id)?,
            answer_stands: companion.stopped_run_id.as_deref() != Some(message_id)
                && newest_main_message(connection, conversation_id)?.as_deref() == Some(message_id),
            undisturbed: self.is_undisturbed(connection, conversation_id)?,
            rounds_left: companion.has_rounds_left(),
        })
    }

    /// Whether the person waits for nothing in the discussion and asked for nothing else, and
    /// enough run slots stay free.
    fn is_undisturbed(
        &self,
        connection: &Connection,
        conversation_id: &str,
    ) -> Result<bool, WorkbenchError> {
        let reserved: i64 =
            connection.query_row("SELECT COUNT(*) FROM agent_reservations", [], |row| {
                row.get(0)
            })?;
        Ok(reserved < AGENT_CAPACITY - SLOTS_LEFT_FREE
            && asks::discussion_busy(connection, &self.agents.compactions, conversation_id)?
                .is_none()
            && !self.has_turn(connection, conversation_id, None)?
            && !follow_ups::any_waiting(connection, conversation_id)?)
    }

    /// Runs `admit`, which records what the person asks for. Where only automatic runs are in its
    /// way ([`require_none`]), they end first and it runs once more.
    pub(crate) fn before_automatic_runs<T>(
        &self,
        mut admit: impl FnMut() -> Result<T, WorkbenchError>,
    ) -> Result<T, WorkbenchError> {
        match admit() {
            Err(WorkbenchError::AutomaticRuns(run_ids)) => {
                self.end_automatic_runs(&run_ids)?;
                admit()
            }
            result => result,
        }
    }

    /// Refuses what the person asks for as [`require_none`] does, also while the worker of an
    /// automatic run that is `in_the_way` has still to finish after the run ended. The worker that
    /// asks is not in its own way.
    ///
    /// Errors: `AutomaticRuns`.
    pub(crate) fn require_no_automatic_run(
        &self,
        connection: &Connection,
        in_the_way: impl Fn(&AutomaticRun) -> bool,
    ) -> Result<(), WorkbenchError> {
        let mut runs = reserved(connection)?;
        let this_worker = std::thread::current().id();
        let ending: Vec<AutomaticRun> = recover_lock(&self.agents.active)
            .iter()
            .filter(|(id, run)| {
                run.automatic
                    && !run.worker.is_finished()
                    && run.worker.thread().id() != this_worker
                    && !runs.iter().any(|reserved| reserved.run_id == **id)
            })
            .map(|(id, run)| AutomaticRun {
                run_id: id.clone(),
                conversation_id: run.conversation_id.clone(),
                specification_id: run.specification_id.clone(),
                project_id: run.project_id.clone(),
                is_reading: run.lane == RunLane::Companion,
                has_settled: !run.phase.awaits_settlement(),
            })
            .collect();
        runs.extend(ending);
        refuse(runs, in_the_way)
    }

    /// Ends the automatic runs `run_ids` with the exchanges they belong to, which then wait for the
    /// person, and waits until nothing is left of them and of whatever these exchanges had gone on
    /// to.
    ///
    /// Errors: `AutomaticRuns` when one is still ending after [`STOP_WAIT`].
    pub(in crate::agent) fn end_automatic_runs(
        &self,
        run_ids: &[String],
    ) -> Result<(), WorkbenchError> {
        let mut ending = run_ids.to_vec();
        {
            let state = self.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let mut discussions = Vec::new();
            for run_id in run_ids {
                let conversation_id: String = transaction.query_row(
                    "SELECT conversation_id FROM agent_runs WHERE id=?1",
                    [run_id],
                    |row| row.get(0),
                )?;
                ending.extend(person_acts(
                    &transaction,
                    &conversation_id,
                    PersonAct::Interrupted,
                )?);
                run_summaries::turn_changed(&transaction, &conversation_id)?;
                discussions.push(conversation_id);
            }
            transaction.commit()?;
            for conversation_id in &discussions {
                crate::conversations::publish_changed(&state, conversation_id)?;
            }
        }
        for run_id in &ending {
            if let Some(run) = recover_lock(&self.agents.active).get(run_id) {
                run.cancellation.cancel();
            }
        }
        let deadline = Instant::now() + STOP_WAIT;
        while self.any_ending(&ending)? {
            if Instant::now() >= deadline {
                return Err(WorkbenchError::AutomaticRuns(ending));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    /// Whether one of `run_ids` is still reserved or its worker still at work.
    fn any_ending(&self, run_ids: &[String]) -> Result<bool, WorkbenchError> {
        let working = {
            let active = recover_lock(&self.agents.active);
            run_ids
                .iter()
                .filter_map(|id| active.get(id))
                .any(|run| !run.worker.is_finished())
        };
        if working {
            return Ok(true);
        }
        let reads = self.core.reads()?;
        for run_id in run_ids {
            if !persistence::provider_ended(&reads, run_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What the person does to a discussion, as its two agents' exchange sees it.
#[derive(Clone, Copy)]
pub(crate) enum PersonAct<'a> {
    /// Posted a message, to whomever: the exchange is over.
    Wrote,
    /// Stopped this run, which may have ended already: only the person continues.
    Stopped(&'a str),
    /// Did something that no automatic run may go on beside, such as removing the second agent.
    Interrupted,
    /// Lets the exchange go on for another [`EXCHANGE_ROUNDS`] rounds.
    Continued,
}

/// Records in the transaction of `act` what it does to the exchange of `conversation_id`: every
/// step already on its way starts and posts nothing, and the reading and the main agent's automatic
/// answer in progress are told to stop. Returns these runs. Nothing in a discussion with one agent.
pub(crate) fn person_acts(
    connection: &Connection,
    conversation_id: &str,
    act: PersonAct<'_>,
) -> Result<Vec<String>, WorkbenchError> {
    // Without a new state, a going exchange waits for the person.
    let (state, stopped) = match act {
        PersonAct::Wrote => (Some("idle"), None),
        PersonAct::Continued => (Some("going"), None),
        PersonAct::Stopped(run_id) => (None, Some(run_id)),
        PersonAct::Interrupted => (None, None),
    };
    let has_companion = connection.execute(
        "UPDATE discussion_companions SET exchange=?2,
             exchange_state=COALESCE(?3,
                 CASE exchange_state WHEN 'going' THEN 'paused' ELSE exchange_state END),
             rounds=CASE WHEN ?3 IS NULL THEN rounds ELSE 0 END,
             stopped_run_id=CASE WHEN ?3='going' THEN NULL ELSE COALESCE(?4,stopped_run_id) END
         WHERE conversation_id=?1",
        params![
            conversation_id,
            uuid::Uuid::new_v4().to_string(),
            state,
            stopped
        ],
    )? != 0;
    if !has_companion {
        return Ok(Vec::new());
    }
    Ok(connection
        .prepare(&format!(
            "UPDATE agent_reservations SET cancel_requested=1 WHERE conversation_id=?1 AND {}
             RETURNING run_id",
            automatic_run("agent_reservations.run_id")
        ))?
        .query_map([conversation_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

/// The person stopped the run `run_id`: a turn of the discussion or a reading takes the exchange
/// with it. In the stop's transaction.
pub(in crate::agent) fn person_stopped(
    connection: &Connection,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    let conversation_id: Option<String> = connection
        .query_row(
            &format!(
                "SELECT r.conversation_id FROM agent_runs r
                 JOIN discussion_companions d ON d.conversation_id=r.conversation_id
                 WHERE r.id=?1 AND ({DISCUSSION_TURN} OR EXISTS(SELECT 1 FROM companion_runs q
                     WHERE q.run_id=r.id AND q.kind='reading'))"
            ),
            [run_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(conversation_id) = conversation_id {
        person_acts(connection, &conversation_id, PersonAct::Stopped(run_id))?;
    }
    Ok(())
}

/// SQL condition that nobody asked for the run that the column `id` names: a reading, or the main
/// agent's automatic answer.
pub(crate) fn automatic_run(id: &str) -> String {
    format!(
        "(EXISTS(SELECT 1 FROM exchange_turns x WHERE x.run_id={id})
          OR EXISTS(SELECT 1 FROM companion_runs q WHERE q.run_id={id} AND q.kind='reading'))"
    )
}

/// An automatic run in progress.
pub(crate) struct AutomaticRun {
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    /// The second agent reads; otherwise the main agent answers.
    pub is_reading: bool,
    /// The run ended and settled what its end releases, so it holds no turn any more.
    has_settled: bool,
}

impl AutomaticRun {
    /// Whether the run holds the turn of `conversation_id`, which a message of the person needs.
    pub fn is_turn_of(&self, conversation_id: &str) -> bool {
        !self.is_reading && !self.has_settled && self.conversation_id == conversation_id
    }

    /// Whether the run belongs to a discussion of one of `specification_ids` or of the projects
    /// `project_ids`, in whose folders it works.
    pub fn works_for(&self, specification_ids: &[String], project_ids: &[impl AsRef<str>]) -> bool {
        let is_in = |id: &str| project_ids.iter().any(|project| project.as_ref() == id);
        self.specification_id
            .as_ref()
            .is_some_and(|id| specification_ids.contains(id))
            || self.project_id.as_deref().is_some_and(is_in)
    }
}

/// Refuses what the person asks for while an automatic run that is `in_the_way` goes on. The caller
/// made every other check first and runs in [`Workbench::before_automatic_runs`].
///
/// Errors: `AutomaticRuns`.
pub(crate) fn require_none(
    connection: &Connection,
    in_the_way: impl Fn(&AutomaticRun) -> bool,
) -> Result<(), WorkbenchError> {
    refuse(reserved(connection)?, in_the_way)
}

/// The automatic runs in progress.
fn reserved(connection: &Connection) -> Result<Vec<AutomaticRun>, WorkbenchError> {
    Ok(connection
        .prepare_cached(&format!(
            "SELECT run_id,conversation_id,specification_id,project_id,companion_id IS NOT NULL
             FROM agent_reservations r WHERE {}",
            automatic_run("r.run_id")
        ))?
        .query_map([], |row| {
            Ok(AutomaticRun {
                run_id: row.get(0)?,
                conversation_id: row.get(1)?,
                specification_id: row.get(2)?,
                project_id: row.get(3)?,
                is_reading: row.get(4)?,
                has_settled: false,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn refuse(
    runs: Vec<AutomaticRun>,
    in_the_way: impl Fn(&AutomaticRun) -> bool,
) -> Result<(), WorkbenchError> {
    let run_ids: Vec<String> = runs
        .into_iter()
        .filter(in_the_way)
        .map(|run| run.run_id)
        .collect();
    if run_ids.is_empty() {
        Ok(())
    } else {
        Err(WorkbenchError::AutomaticRuns(run_ids))
    }
}

/// Whether `run_id` is the latest answer to the person that the second agent now in
/// `conversation_id` gave or tried to give.
pub(super) fn is_newest_reply(
    connection: &Connection,
    conversation_id: &str,
    run_id: &str,
) -> Result<bool, WorkbenchError> {
    let newest: Option<String> = connection
        .query_row(
            "SELECT r.id FROM companion_runs q JOIN agent_runs r ON r.id=q.run_id
             JOIN discussion_companions d ON d.id=q.companion_id
             WHERE d.conversation_id=?1 AND q.kind='reply' ORDER BY r.ordinal DESC LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(newest.as_deref() == Some(run_id))
}

/// Whether the second agent `companion_id` has a run in progress.
fn is_working(connection: &Connection, companion_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE companion_id=?1)",
        [companion_id],
        |row| row.get(0),
    )?)
}

/// The person's question once more, in a new session, after its failed `run` could not continue the
/// one that earlier runs of `companion` used. Nothing after any other failure or run.
fn question_again(
    connection: &Connection,
    run: &AgentRun,
    companion: Companion,
) -> Result<Option<Step>, WorkbenchError> {
    if run.status != AgentRunStatus::Failed
        || purpose(connection, &run.run_id)? != Purpose::Reply
        || run.context_id != companion.context_id
    {
        return Ok(None);
    }
    let continued: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM companion_runs q JOIN agent_runs r ON r.id=q.run_id
             WHERE q.companion_id=?1 AND r.id<>?2
               AND json_extract(r.snapshot,'$.context_id')=?3)",
        [&companion.id, &run.run_id, &run.context_id],
        |row| row.get(0),
    )?;
    let discussion = continuity::Owner::Discussion(&companion.conversation_id);
    if !continued || !continuity::unusable(connection, discussion, &run.context_id, None)? {
        return Ok(None);
    }
    let message_id = connection.query_row(
        "SELECT message_id FROM companion_runs WHERE run_id=?1",
        [&run.run_id],
        |row| row.get(0),
    )?;
    Ok(Some(Step {
        purpose: Purpose::Reply,
        conversation_id: companion.conversation_id,
        companion_id: companion.id,
        message_id,
        exchange: Some(companion.exchange),
        failed_run_id: Some(run.run_id.clone()),
    }))
}

/// No exchange goes on by itself after a restart, before any interface or worker runs.
pub(crate) fn pause_after_restart(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE discussion_companions SET exchange_state='paused' WHERE exchange_state='going'",
        [],
    )?;
    Ok(())
}

/// The automatic run that would follow the completed run `run_id`: the answer to a message the
/// second agent posted, or the reading of the main agent's answer.
fn step_after(
    connection: &Connection,
    run_id: &str,
    companion: Companion,
) -> Result<Option<Step>, WorkbenchError> {
    let answers: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)",
        [run_id],
        |row| row.get(0),
    )?;
    if !answers {
        return Ok(None);
    }
    let of_run = |sql: &str| connection.query_row(sql, [run_id], |row| row.get::<_, String>(0));
    let (purpose, exchange) = match purpose(connection, run_id)? {
        Purpose::Reading => (
            Purpose::Exchange,
            of_run("SELECT exchange FROM companion_runs WHERE run_id=?1")?,
        ),
        Purpose::Exchange => (
            Purpose::Reading,
            of_run("SELECT exchange FROM exchange_turns WHERE run_id=?1")?,
        ),
        Purpose::Ordinary if run_summaries::is_discussion_turn(connection, run_id)? => {
            (Purpose::Reading, companion.exchange)
        }
        Purpose::Reply | Purpose::Ordinary => return Ok(None),
    };
    Ok(Some(Step {
        purpose,
        conversation_id: companion.conversation_id,
        companion_id: companion.id,
        message_id: run_id.to_owned(),
        exchange: Some(exchange),
        failed_run_id: None,
    }))
}

/// What the main agent's finished answer `message_id` is to the second agent.
fn answered(connection: &Connection, message_id: &str) -> Result<Happened, WorkbenchError> {
    Ok(match purpose(connection, message_id)? {
        Purpose::Exchange => Happened::Answered,
        _ => Happened::AnswerSettled,
    })
}

/// Whether the message `message_id` of the second agent is the latest of the discussion, so the
/// main agent answers it.
fn awaits_main_agent(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE id=?2 AND companion_id IS NOT NULL
             AND actor<>'local-human'
             AND ordinal=(SELECT MAX(ordinal) FROM messages WHERE conversation_id=?1))",
        [conversation_id, message_id],
        |row| row.get(0),
    )?)
}

/// The newest message between the person and the main agent.
pub(super) fn newest_main_message(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    Ok(connection
        .query_row(
            "SELECT id FROM messages WHERE conversation_id=?1 AND companion_id IS NULL
             ORDER BY ordinal DESC LIMIT 1",
            [conversation_id],
            |row| row.get(0),
        )
        .optional()?)
}

impl Companion {
    /// Whether the two agents may go on without the person.
    fn has_rounds_left(&self) -> bool {
        self.rounds < EXCHANGE_ROUNDS
    }

    /// Counts a message the second agent posted, which the main agent answers next, or ends the
    /// exchange with its silence.
    pub(super) fn spoke(
        connection: &Connection,
        id: &str,
        posted: bool,
    ) -> Result<(), WorkbenchError> {
        connection.execute(
            "UPDATE discussion_companions SET rounds=rounds+?2,
                 exchange_state=CASE ?2 WHEN 1 THEN 'going' ELSE 'idle' END WHERE id=?1",
            params![id, posted],
        )?;
        Ok(())
    }
}

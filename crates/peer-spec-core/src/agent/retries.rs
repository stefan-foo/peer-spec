//! Running the action of a failed run again, owned by the core: the person's Retry
//! ([`Workbench::retry_failed_run`]) and the automatic retry of a turn that failed for a passing
//! reason before any output ([`Workbench::start_automatic_retry`]).
//!
//! - **Turn.** A retry is a new run of the failed run's action (its triggering message and
//!   intent) with the failed run's model, admitted through [`Workbench::admit_turn`] at the
//!   discussion's current revision. Its capture repeats the request
//!   ([`capture::AdmissionContext::repeating`]): the agent gets the person's words and the message
//!   among the turn's messages, also when the context already received it. A failed turn that left
//!   its delivery unconfirmed fences its context, so the retry opens a new one with the whole
//!   discussion.
//! - **Superseded.** A retry is refused once any newer run of the discussion exists: the
//!   discussion went on, and the failed action is no longer the one to act on. Nothing waits in
//!   an interface to be admitted later.
//! - **Automatic.** The worker of a failed run starts it while it settles its discussion, after
//!   automatic fixes and before follow-ups (`follow_ups`), when the failure kind retries
//!   ([`RunFailureKind::retries_automatically`]; a refused context is retried at once, in a new
//!   context, without the countdown), the run was not stopped, produced no text, no
//!   work steps and no questions, is neither an ask beside the turn nor a queued editing job, no
//!   follow-up or queued job of the person waits (it is delivered instead, its turn carrying the
//!   unanswered message, or held when the failed run already followed a failure), and no newer run
//!   exists. The retry run records `automatic_retry_of` in its snapshot (run evidence) and counts
//!   down before its turn (`runner`).
//! - **How often.** A passing failure is retried until it passes, the failure changes or the person
//!   stops it, each attempt after a longer [`delay`]; a follow-up sent meanwhile waits for the
//!   retries instead of ending them. A turn without an answer and a refused context use the
//!   action's one retry (`capacity_retry_used`). Codex repeats a passing failure it confirmed
//!   inside the run (`providers::codex::session`), on the same schedule and count.
//!
//! Depends on `capture` for the repeated request, `submission` for admission and `follow_ups` for
//! the waiting person's messages.
use super::companion::{self, COMPANION_RUN};
use super::{
    AgentChoice, AgentIntegrations, AgentRun, AgentRunStatus, RunFailureKind, TurnPreparation,
    capture, persistence,
    submission::{Effect, started_or_queued},
};
use crate::{Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension, params};
use std::time::Duration;

/// The snapshot key naming the failed run whose action a run retries on its own; kept by every
/// snapshot save (`persistence::RECORDED_KEYS`).
pub(super) const AUTOMATIC_RETRY_KEY: &str = "$.automatic_retry_of";

/// How long the first automatic retry waits, unless the person chooses Retry now.
const FIRST_DELAY: Duration = Duration::from_secs(5);
/// The longest an automatic retry waits.
const LONGEST_DELAY: Duration = Duration::from_secs(120);

/// How long automatic retry `attempt` (from 1) waits: twice as long as the one before it, up to
/// [`LONGEST_DELAY`].
pub(super) fn delay(attempt: u32) -> Duration {
    let doublings = attempt.saturating_sub(1).min(u32::BITS - 1);
    FIRST_DELAY
        .saturating_mul(1 << doublings)
        .min(LONGEST_DELAY)
}

/// What a retry acts on, read from the failed run's admission.
struct Origin {
    run: AgentRun,
    trigger_message_id: String,
    intent: super::AgentActionIntent,
    choice: AgentChoice,
}

impl Workbench {
    /// Retry on the discussion's failed run `failed_run_id`: its action runs again as the new run
    /// `run_id`, with the person's words resent (see the module documentation). An identity that
    /// was already admitted returns its run. The second agent's failed answer to the person is
    /// answered again by that agent.
    ///
    /// Errors: `Conflict` when the run did not fail, is a queued editing request (its queue runs
    /// it again on Dismiss), nobody asked for it, its second agent is gone, or a newer run of the
    /// discussion (of the second agent, for its own) exists; every refusal of an admission.
    pub fn retry_failed_run(
        &self,
        failed_run_id: &str,
        run_id: &str,
    ) -> Result<AgentRun, WorkbenchError> {
        crate::conversations::valid_id(failed_run_id)?;
        crate::conversations::valid_id(run_id)?;
        let addressee = {
            let failed = persistence::load(&*self.core.reads()?, failed_run_id)?;
            failed.map_or(Ok(None), |run| self.addressee(&run.conversation_id))?
        };
        self.before_automatic_runs(|| {
            self.retry_failed_run_once(addressee.as_ref(), failed_run_id, run_id)
        })
    }

    fn retry_failed_run_once(
        &self,
        addressee: Option<&companion::Companion>,
        failed_run_id: &str,
        run_id: &str,
    ) -> Result<AgentRun, WorkbenchError> {
        let (origin, purpose) = {
            let state = self.writer()?;
            if let Some(admitted) = persistence::load(&state.store.connection, run_id)? {
                let failed = persistence::load(&state.store.connection, failed_run_id)?;
                if failed.is_none_or(|failed| failed.conversation_id != admitted.conversation_id) {
                    return Err(WorkbenchError::Conflict(
                        "This identity belongs to another agent request.".into(),
                    ));
                }
                return Ok(admitted);
            }
            let origin = origin(&state, failed_run_id)?;
            if origin.run.status != AgentRunStatus::Failed {
                return Err(WorkbenchError::Conflict(
                    "Only a failed agent turn can be retried.".into(),
                ));
            }
            if editing_job(&state.store.connection, failed_run_id)? {
                return Err(WorkbenchError::Conflict(
                    "A queued request runs again when you dismiss its failure.".into(),
                ));
            }
            let purpose = companion::purpose(&state.store.connection, failed_run_id)?;
            if purpose.is_automatic() {
                return Err(WorkbenchError::Conflict(
                    "The agents' own exchange is continued, not retried.".into(),
                ));
            }
            if purpose.is_ordinary() {
                require_latest(&state.store.connection, &origin.run)?;
            }
            (origin, purpose)
        };
        if purpose.is_companion() {
            return self.retry_reply(&origin.run, addressee, &origin.trigger_message_id, run_id);
        }
        self.await_ended_turns(&origin.run.conversation_id)?;
        let turn = self.prepare_retry(&origin);
        let state = self.writer()?;
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        require_latest(&transaction, &origin.run)?;
        let effect = self.admit_retry(&state, &transaction, &origin, run_id, turn)?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, &origin.run.conversation_id)?;
        self.apply_effect(state, effect)?;
        persistence::load(&self.writer()?.store.connection, run_id)?
            .ok_or_else(|| WorkbenchError::Storage("The retried run was not retained.".into()))
    }

    /// Starts the automatic retry of the failed run `run_id` when it qualifies (see the module
    /// documentation); called by its worker while it settles the discussion, before follow-ups.
    /// Returns whether a retry was admitted; a refusal is the caller's to log, and the failure
    /// then stays for the person.
    pub(super) fn start_automatic_retry(
        &self,
        run_id: &str,
        stopped: bool,
    ) -> Result<bool, WorkbenchError> {
        if stopped {
            return Ok(false);
        }
        let origin = {
            let state = self.writer()?;
            if self.agents.is_closing() || !retries_automatically(&state, run_id)? {
                return Ok(false);
            }
            origin(&state, run_id)?
        };
        let turn = self.prepare_retry(&origin);
        let state = self.writer()?;
        if self.agents.is_closing() {
            return Ok(false);
        }
        persistence::recover_published(&state)?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        // A follow-up or another turn may have come while the retry was prepared.
        if !retries_automatically(&state, run_id)? {
            return Ok(false);
        }
        let retry_id = uuid::Uuid::new_v4().to_string();
        let effect = self.admit_retry(&state, &transaction, &origin, &retry_id, turn)?;
        record_automatic_retry(&transaction, &retry_id, run_id)?;
        transaction.commit()?;
        // The discussion's newest run changed: its readers re-read which failure is the newest.
        crate::conversations::publish_changed(&state, &origin.run.conversation_id)?;
        self.apply_effect(state, effect)?;
        Ok(true)
    }

    /// The turn of a retry, prepared without the writer: the failed run's choice, repeating its
    /// request.
    fn prepare_retry(&self, origin: &Origin) -> TurnPreparation {
        TurnPreparation::prepare(
            &self.core,
            capture::AdmissionContext::prepare(&self.core, &origin.run.conversation_id)
                .map(capture::AdmissionContext::repeating),
            Some(origin.choice.clone()),
        )
    }

    /// Admits the retry `run_id` of `origin` inside the caller's transaction and moves the
    /// discussion's version. Commits nothing.
    fn admit_retry(
        &self,
        state: &WriterSection<'_>,
        transaction: &Connection,
        origin: &Origin,
        run_id: &str,
        turn: TurnPreparation,
    ) -> Result<Effect, WorkbenchError> {
        let conversation_id = origin.run.conversation_id.as_str();
        let message_version =
            crate::conversations::required_conversation(transaction, conversation_id)?
                .message_version;
        let acted = self.admit_turn(
            state,
            transaction,
            run_id,
            (conversation_id, &origin.trigger_message_id, message_version),
            origin.intent,
            None,
            Some(turn),
        )?;
        Ok(started_or_queued(acted, None).1)
    }
}

/// The failed run `run_id` with the action and choice it was admitted for.
fn origin(state: &WriterSection<'_>, run_id: &str) -> Result<Origin, WorkbenchError> {
    let connection = &state.store.connection;
    let run = persistence::load(connection, run_id)?
        .ok_or_else(|| WorkbenchError::NotFound("This agent turn no longer exists.".into()))?;
    let action = capture::identity(state, &run)?.action;
    Ok(Origin {
        trigger_message_id: action.trigger_message_id,
        intent: action.intent,
        choice: choice_of(connection, run_id)?,
        run,
    })
}

/// The choice that the run `run_id` was admitted with.
pub(super) fn choice_of(
    connection: &Connection,
    run_id: &str,
) -> Result<AgentChoice, WorkbenchError> {
    let configuration = persistence::admission(connection, run_id)?.configuration;
    Ok(AgentChoice {
        model: configuration.model,
        reasoning_effort: configuration.reasoning_effort,
        integrations: Some(AgentIntegrations {
            mcp_servers_enabled: configuration.mcp_servers_enabled,
            plugins_enabled: configuration.plugins_enabled,
            skills_enabled: configuration.skills_enabled,
        }),
    })
}

/// Refuses a retry of `run` once a newer run of its discussion exists.
fn require_latest(connection: &Connection, run: &AgentRun) -> Result<(), WorkbenchError> {
    let newer: bool = connection.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM agent_runs r JOIN agent_runs failed ON failed.id=?2
             WHERE r.conversation_id=?1 AND r.ordinal>failed.ordinal AND NOT {COMPANION_RUN})"
        ),
        params![run.conversation_id, run.run_id],
        |row| row.get(0),
    )?;
    if newer {
        return Err(WorkbenchError::Conflict(
            "The discussion went on after this turn failed, so it is not retried.".into(),
        ));
    }
    Ok(())
}

/// Whether `run_id` is a queued editing request (its queue, not a retry, runs it again).
fn editing_job(connection: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE id=?1)",
        [run_id],
        |row| row.get(0),
    )?)
}

/// Records the origin in the admission transaction, and that the action's single retry is used
/// when the failure gets only one.
pub(super) fn record_automatic_retry(
    connection: &Connection,
    retry_id: &str,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    let once = !persistence::load(connection, run_id)?
        .and_then(|failed| failed.failure_kind)
        .is_some_and(RunFailureKind::retries_until_it_passes);
    connection.execute(
        &format!(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'{AUTOMATIC_RETRY_KEY}',?2,'$.capacity_retry_used',json(?3)) WHERE id=?1"
        ),
        params![retry_id, run_id, if once { "true" } else { "false" }],
    )?;
    Ok(())
}

/// Whether the failed run `run_id` gets its automatic retry now (see the module documentation);
/// read on the writer's connection, inside the caller's transaction when it has one.
fn retries_automatically(state: &WriterSection<'_>, run_id: &str) -> Result<bool, WorkbenchError> {
    let connection = &state.store.connection;
    let Some(run) = persistence::load(connection, run_id)? else {
        return Ok(false);
    };
    if !run.failure_kind.is_some_and(RunFailureKind::retries_automatically)
        || editing_job(connection, run_id)?
    {
        return Ok(false);
    }
    can_repeat_action(connection, &run)
}

/// Shared by direct turns and the queue. Never replay a superseded action, an action that produced
/// output, or one that has already used its single retry. Once retries of a passing failure began,
/// a follow-up waits for them like for any turn.
pub(super) fn can_repeat_action(
    connection: &Connection,
    run: &AgentRun,
) -> Result<bool, WorkbenchError> {
    let run_id = &run.run_id;
    if run.status != AgentRunStatus::Failed
        || !run.provisional_text.trim().is_empty()
        || super::asks::is_ask(connection, run_id)?
        || !companion::purpose(connection, run_id)?.is_ordinary()
    {
        return Ok(false);
    }
    let until_it_passes = run
        .failure_kind
        .is_some_and(RunFailureKind::retries_until_it_passes);
    let quiet: bool = connection.query_row(
        &format!(
            "SELECT COALESCE(json_array_length(json_extract(r.snapshot,'$.work_steps')),0)=0
                 AND NOT EXISTS(SELECT 1 FROM agent_question_drafts q WHERE q.run_id=r.id)
                 AND (?2 OR NOT EXISTS(SELECT 1 FROM agent_runs used
                     JOIN agent_admissions a ON a.run_id=used.id
                     JOIN agent_admissions current ON current.run_id=r.id
                     WHERE used.conversation_id=r.conversation_id
                       AND json_extract(used.snapshot,'$.capacity_retry_used')=1
                       AND json_extract(a.input,'$.manifest.action.trigger_message_id')=json_extract(current.input,'$.manifest.action.trigger_message_id')
                       AND json_extract(a.input,'$.manifest.action.intent')=json_extract(current.input,'$.manifest.action.intent')))
                 AND (?3 OR NOT EXISTS(SELECT 1 FROM discussion_follow_ups f WHERE f.conversation_id=r.conversation_id AND {waiting}))
                 AND NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.conversation_id=r.conversation_id AND j.state IN('Queued','NeedsResubmission'))
                 AND NOT EXISTS(SELECT 1 FROM agent_runs newer WHERE newer.conversation_id=r.conversation_id AND newer.ordinal>r.ordinal
                     AND NOT EXISTS(SELECT 1 FROM companion_runs q WHERE q.run_id=newer.id))
             FROM agent_runs r WHERE r.id=?1",
            waiting = super::follow_ups::WAITING_FOLLOW_UP
        ),
        params![
            run_id,
            until_it_passes,
            until_it_passes && run.retry_attempt > 0
        ],
        |row| row.get(0),
    )?;
    Ok(quiet)
}

/// The error of the failed run that `run_id` retries on its own, which its countdown shows, and
/// how many retries the action had before; `None` for a run that is no automatic retry, and for the retry of a refused context, which
/// starts at once in its new context: nothing passes by waiting.
pub(super) fn automatic_retry_reason(
    connection: &Connection,
    run_id: &str,
) -> Result<Option<(String, u32)>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT COALESCE(json_extract(origin.snapshot,'$.error'),'The previous attempt failed.'),
                     COALESCE(json_extract(origin.snapshot,'$.retry_attempt'),0)
                 FROM agent_runs r JOIN agent_runs origin ON origin.id=json_extract(r.snapshot,'{AUTOMATIC_RETRY_KEY}')
                 WHERE r.id=?1 AND NOT COALESCE(json_extract(origin.snapshot,'$.context_refused'),0)"
            ),
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// The automatic retry of `failed_run_id`, started at once instead of after its countdown and
/// awaited until it ended (tests of providers whose failed turn is retried on its own).
#[cfg(test)]
pub(in crate::agent) fn await_automatic_retry(app: &Workbench, failed_run_id: &str) -> AgentRun {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let retry: Option<String> = app
            .core
            .reads()
            .unwrap()
            .query_row(
                &format!("SELECT id FROM agent_runs WHERE json_extract(snapshot,'{AUTOMATIC_RETRY_KEY}')=?1"),
                [failed_run_id],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        if let Some(retry) = retry {
            let run = app.agent_run(&retry).unwrap();
            if !run.status.is_active() {
                return run;
            }
            if run.capacity_retry.is_some() {
                // A countdown that already ended refuses; the retry then runs on its own.
                let _ = app.retry_capacity_run(&retry);
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no automatic retry of {failed_run_id} ended"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
#[path = "retries_tests.rs"]
mod tests;

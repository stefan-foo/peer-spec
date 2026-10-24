//! Which runs a discussion shows as its own (REQ-047.1; design §6, "Worker-run filtering").
//!
//! A discussion's composer follows its *personal* runs: Ask turns, Parallel sessions edits and
//! queued Sequential edits it started. Runs the specification's Single worker executes for the
//! discussion's queued requests belong to the worker session and are shown by the editing
//! activity instead. The native app decided this with `AgentRunPresentation.isWorkerRun` over the
//! editing job list; the core now marks each run summary and names the discussion's active and
//! latest personal runs in its conversation snapshot, so no interface filters runs itself.
//!
//! The newest personal run that failed needs the person until a newer run supersedes it or the
//! person dismisses it; a dismissal is its own row and never changes the run's evidence.
use super::{AgentRun, asks::ASK_RUN};
use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension};

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is executed by a
/// specification's Single worker: it is the job's own run or the reconciliation run of a Single
/// worker job.
pub(crate) const WORKER_RUN: &str = "EXISTS(SELECT 1 FROM editing_jobs j WHERE j.mode='SingleWorker' AND (j.id=r.id OR j.reconciliation_run_id=r.id))";

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is its discussion's own turn
/// for queued messages (SPEC-016 D22): a personal run, or the Single worker's run of a job that
/// came from the run's discussion (a worker job's run carries its discussion). A worker's
/// reconciliation run is not one, nor an ask beside the turn (`agent::asks`).
pub(crate) const DISCUSSION_TURN: &str = "((NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.mode='SingleWorker' AND (j.id=r.id OR j.reconciliation_run_id=r.id)) OR EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=r.id AND j.mode='SingleWorker' AND j.conversation_id=r.conversation_id)) AND NOT EXISTS(SELECT 1 FROM agent_asks k WHERE k.run_id=r.id))";

/// SQL condition, for an `agent_runs` row aliased `r`, that a provider turn is in progress
/// ([`AgentRunStatus::is_active`](super::AgentRunStatus::is_active)); a queued run is not.
pub(crate) const ACTIVE_RUN: &str =
    "json_extract(r.snapshot,'$.status') IN ('Preparing','Running','WaitingForAnswers','Applying')";

/// The SQL list of [`AgentRunStatus::ended_without_result`](super::AgentRunStatus::ended_without_result)
/// statuses, for `json_extract(r.snapshot,'$.status') IN ...`; the two change together.
pub(crate) const ENDED_WITHOUT_RESULT: &str = "('Failed','Interrupted')";

/// SQL condition, for a `conversations` row aliased `c`, that the discussion's newest personal run
/// (the run [`personal_run_ids`] names as latest) ended without a result
/// ([`ENDED_WITHOUT_RESULT`]) and the person has not dismissed that failure
/// ([`Workbench::dismiss_run_failure`]). A newer run supersedes an older failure, dismissed or
/// not; false without a personal run.
pub(crate) fn latest_personal_run_failed() -> String {
    format!(
        "COALESCE((SELECT json_extract(r.snapshot,'$.status') IN {ENDED_WITHOUT_RESULT}
                     AND NOT EXISTS(SELECT 1 FROM agent_run_dismissals d WHERE d.run_id=r.id)
          FROM agent_runs r WHERE r.conversation_id=c.id AND NOT {WORKER_RUN} AND NOT {ASK_RUN}
          ORDER BY r.ordinal DESC LIMIT 1),0)"
    )
}

/// Schema 33 → 34: the failures of personal runs the person dismissed (`agent_run_dismissals`),
/// so a failed or interrupted run stops counting as needing them while it stays in the history
/// unchanged. A new table only; existing rows are kept. A schema 33 build refuses the upgraded
/// store as newer.
pub(crate) fn upgrade_to_34(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE agent_run_dismissals (
            run_id TEXT PRIMARY KEY REFERENCES agent_runs(id),
            dismissed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         );",
    )?;
    Ok(())
}

/// Whether the person dismissed the failure of `run_id` ([`Workbench::dismiss_run_failure`]).
pub(crate) fn failure_dismissed(
    connection: &Connection,
    run_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_run_dismissals WHERE run_id=?1)",
        [run_id],
        |row| row.get(0),
    )?)
}

/// A run snapshot with the classification the interface needs.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentRunSummary {
    pub run: AgentRun,
    /// A specification's Single worker executes this run; it is not one of the discussion's own.
    pub is_worker_run: bool,
    /// Edit evidence committed with the answer, absent for creation or answer-only results.
    pub proposal_id: Option<String>,
    /// Creation evidence committed with a project RequestEdit answer.
    pub creation_proposal_id: Option<String>,
}

/// The newest personal run of the conversation that satisfies `extra`, a condition on `r`.
fn newest_personal_run(
    connection: &Connection,
    conversation_id: &str,
    extra: &str,
) -> Result<Option<String>, WorkbenchError> {
    let sql = format!(
        "SELECT r.id FROM agent_runs r WHERE r.conversation_id=?1 AND {extra} AND NOT {WORKER_RUN}
             AND NOT {ASK_RUN}
         ORDER BY r.ordinal DESC LIMIT 1"
    );
    match connection.query_row(&sql, [conversation_id], |row| row.get(0)) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The conversation's newest personal run in progress, and its newest personal run of any status.
/// An ask beside the discussion's turn (`agent::asks`) is neither: it has its own context.
pub(crate) fn personal_run_ids(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(Option<String>, Option<String>), WorkbenchError> {
    Ok((
        newest_personal_run(connection, conversation_id, ACTIVE_RUN)?,
        newest_personal_run(connection, conversation_id, "1=1")?,
    ))
}

/// The discussion's turn in progress that its queued messages wait for and Steer now reaches
/// ([`DISCUSSION_TURN`]); `None` when none runs.
pub(crate) fn discussion_turn_id(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let sql = format!(
        "SELECT r.id FROM agent_runs r WHERE r.conversation_id=?1 AND {ACTIVE_RUN} AND {DISCUSSION_TURN}
         ORDER BY r.ordinal DESC LIMIT 1"
    );
    match connection.query_row(&sql, [conversation_id], |row| row.get(0)) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Whether `run_id` is its discussion's own turn ([`DISCUSSION_TURN`]), whatever its status.
pub(crate) fn is_discussion_turn(
    connection: &Connection,
    run_id: &str,
) -> Result<bool, WorkbenchError> {
    let sql = format!("SELECT {DISCUSSION_TURN} FROM agent_runs r WHERE r.id=?1");
    match connection.query_row(&sql, [run_id], |row| row.get(0)) {
        Ok(turn) => Ok(turn),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

impl Workbench {
    /// Dismisses the failure of the person's own run `run_id` (Dismiss on a failed run): the
    /// discussion no longer needs the person for it ([`DiscussionAttention::RunFailed`] and the
    /// "needs you" group derive from [`latest_personal_run_failed`]). The run and its evidence are
    /// unchanged and stay in the history. Repeating it changes nothing and announces nothing.
    /// Otherwise commits on the writer and publishes `ConversationChanged` and the discussion's
    /// group change.
    ///
    /// The failed run of a queued request, in every ordered mode and also the Single worker's,
    /// restarts instead: the request runs again as Retry runs it and its paused queue resumes
    /// ([`Workbench::retry_failed_request`]), so the failure never keeps the queue paused.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::NotFound`] for an unknown run; [`WorkbenchError::Conflict`] for a run
    /// that did not end without a result (failed or interrupted), or a Single worker run that is
    /// no retryable request; those of the retry.
    ///
    /// [`DiscussionAttention::RunFailed`]: crate::conversations::DiscussionAttention::RunFailed
    pub fn dismiss_run_failure(&self, run_id: &str) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(run_id)?;
        // A repeated Dismiss: the first one recorded the dismissal (and retried a queued
        // request, which is then no longer retryable).
        let dismissed: bool = self.core.reads()?.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_run_dismissals WHERE run_id=?1)",
            [run_id],
            |row| row.get(0),
        )?;
        if dismissed {
            return Ok(());
        }
        let retried = self.retry_failed_request(run_id)?;
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let (conversation_id, ended, worker): (String, bool, bool) = transaction
            .query_row(
                &format!(
                    "SELECT r.conversation_id,json_extract(r.snapshot,'$.status') IN {ENDED_WITHOUT_RESULT},{WORKER_RUN}
                     FROM agent_runs r WHERE r.id=?1"
                ),
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| WorkbenchError::NotFound("The agent run does not exist.".into()))?;
        if (worker && !retried) || !ended {
            return Err(WorkbenchError::Conflict(
                "Only a failed or interrupted run of your own agent can be dismissed.".into(),
            ));
        }
        let inserted = transaction.execute(
            "INSERT INTO agent_run_dismissals(run_id) VALUES(?1) ON CONFLICT(run_id) DO NOTHING",
            [run_id],
        )?;
        if inserted == 0 {
            return Ok(());
        }
        // The discussion snapshot names whether its newest run's failure was dismissed.
        transaction.execute(
            "UPDATE conversations SET version=version+1 WHERE id=?1",
            [&conversation_id],
        )?;
        transaction.commit()?;
        crate::conversations::publish_changed(&state, &conversation_id)
    }

    /// The conversation's runs, newest first and at most 100, each with whether the Single worker
    /// executes it. Reads the read pool; changes nothing.
    pub fn list_agent_run_summaries(
        &self,
        conversation_id: &str,
    ) -> Result<Vec<AgentRunSummary>, WorkbenchError> {
        let reads = self.core.reads()?;
        crate::conversations::required_conversation(&reads, conversation_id)?;
        let mut query = reads.prepare(&format!(
            "SELECT r.snapshot,{WORKER_RUN},a.proposal_id,a.creation_proposal_id FROM agent_runs r LEFT JOIN agent_result_receipts a ON a.run_id=r.id WHERE r.conversation_id=?1
             ORDER BY r.ordinal DESC LIMIT 100"
        ))?;
        query
            .query_map([conversation_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .map(|item| {
                let (snapshot, is_worker_run, proposal_id, creation_proposal_id) = item?;
                Ok(AgentRunSummary {
                    run: serde_json::from_str(&snapshot)?,
                    is_worker_run,
                    proposal_id,
                    creation_proposal_id,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;

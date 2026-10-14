//! Which runs a discussion shows as its own (REQ-047.1; design §6, "Worker-run filtering").
//!
//! A discussion's composer follows its *personal* runs: Ask turns, Parallel sessions edits and
//! queued Sequential edits it started. Runs the specification's Single worker executes for the
//! discussion's queued requests belong to the worker session and are shown by the editing
//! activity instead. The native app decided this with `AgentRunPresentation.isWorkerRun` over the
//! editing job list; the core now marks each run summary and names the discussion's active and
//! latest personal runs in its conversation snapshot, so no interface filters runs itself.
use super::AgentRun;
use crate::{Workbench, WorkbenchError};
use rusqlite::Connection;

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is executed by a
/// specification's Single worker: it is the job's own run or the reconciliation run of a Single
/// worker job.
pub(crate) const WORKER_RUN: &str = "EXISTS(SELECT 1 FROM editing_jobs j WHERE j.mode='SingleWorker' AND (j.id=r.id OR j.reconciliation_run_id=r.id))";

/// SQL condition, for an `agent_runs` row aliased `r`, that the run is its discussion's own turn
/// for queued messages (SPEC-016 D22): a personal run, or the Single worker's run of a job that
/// came from the run's discussion (a worker job's run carries its discussion). A worker's
/// reconciliation run is not one.
pub(crate) const DISCUSSION_TURN: &str = "(NOT EXISTS(SELECT 1 FROM editing_jobs j WHERE j.mode='SingleWorker' AND (j.id=r.id OR j.reconciliation_run_id=r.id)) OR EXISTS(SELECT 1 FROM editing_jobs j WHERE j.id=r.id AND j.mode='SingleWorker' AND j.conversation_id=r.conversation_id))";

/// SQL condition, for an `agent_runs` row aliased `r`, that a provider turn is in progress
/// ([`AgentRunStatus::is_active`](super::AgentRunStatus::is_active)); a queued run is not.
pub(crate) const ACTIVE_RUN: &str =
    "json_extract(r.snapshot,'$.status') IN ('Preparing','Running','WaitingForAnswers','Applying')";

/// The SQL list of [`AgentRunStatus::ended_without_result`](super::AgentRunStatus::ended_without_result)
/// statuses, for `json_extract(r.snapshot,'$.status') IN ...`; the two change together.
pub(crate) const ENDED_WITHOUT_RESULT: &str = "('Failed','Interrupted')";

/// SQL expression, for a `conversations` row aliased `c`, of the status of the discussion's newest
/// personal run (the run [`personal_run_ids`] names as latest); NULL without one.
pub(crate) fn latest_personal_run_status() -> String {
    format!(
        "(SELECT json_extract(r.snapshot,'$.status') FROM agent_runs r
          WHERE r.conversation_id=c.id AND NOT {WORKER_RUN} ORDER BY r.ordinal DESC LIMIT 1)"
    )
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
         ORDER BY r.ordinal DESC LIMIT 1"
    );
    match connection.query_row(&sql, [conversation_id], |row| row.get(0)) {
        Ok(id) => Ok(Some(id)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The conversation's newest personal run in progress, and its newest personal run of any status.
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

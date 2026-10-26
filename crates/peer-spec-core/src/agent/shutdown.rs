//! Shutdown preparation: what quitting would interrupt (REQ-054.5, SCN-183, SCN-248, design §5.3).
//!
//! `prepare_shutdown` only reads. The interface asks the user before `stop_all_agents` when the
//! report holds running turns or editing work, then calls `close`, which pauses (never cancels)
//! queues with unsettled jobs, joins workers within a bound and releases the data directory.
use super::AgentRunStatus;
use crate::{Lane, Workbench, WorkbenchError};
use std::collections::BTreeMap;

/// A provider turn that holds a reservation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownRun {
    pub run_id: String,
    pub conversation_id: String,
    /// The run's owner columns: exactly one is set (a project discussion's run has a project).
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub status: AgentRunStatus,
    /// The turn belongs to a specification's Single worker context.
    pub editing_worker: bool,
    /// A stop was already requested; the worker is settling.
    pub stop_requested: bool,
}

/// One specification's editing queue with work that quitting would pause.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownQueue {
    pub specification_id: String,
    /// Jobs whose provider turn or source settlement is running, in queue order.
    pub running_job_ids: Vec<String>,
    /// Jobs waiting for dispatch (`Queued` or `NeedsResubmission`), in queue order.
    pub queued_job_ids: Vec<String>,
    pub paused: bool,
}

/// A source operation (proposal application) holding its specification's reservation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownSourceOperation {
    pub specification_id: String,
    pub operation_id: String,
}

/// A live composer with unsaved text, which closing would lose. A composer with no content yet
/// (including an inline composer holding only its captured selection) is not listed: quitting
/// loses nothing the user typed.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownDraft {
    pub draft_id: String,
    /// The composer's owner columns: exactly one is set.
    pub specification_id: Option<String>,
    pub project_id: Option<String>,
    pub conversation_id: Option<String>,
}

/// A long operation (scan, Git command, discovery, maintenance) running under an operation ID.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownOperation {
    pub operation_id: String,
    pub lane: Lane,
}

/// Everything in flight that quitting would stop or interrupt.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShutdownPreparation {
    pub running_turns: Vec<ShutdownRun>,
    pub editing_queues: Vec<ShutdownQueue>,
    /// Checkout roots reserved by a running Git branch switch or worktree change.
    pub git_checkouts: Vec<String>,
    pub source_operations: Vec<ShutdownSourceOperation>,
    pub unsaved_drafts: Vec<ShutdownDraft>,
    pub operations: Vec<ShutdownOperation>,
    /// Submissions (`submit_and_act`) that have not returned yet.
    pub submissions_in_flight: Vec<String>,
    pub refinements_in_flight: u64,
}

impl ShutdownPreparation {
    /// Whether quitting needs the user's confirmation to stop agents (running turns or editing
    /// jobs that would be paused).
    pub fn requires_agent_stop(&self) -> bool {
        !self.running_turns.is_empty()
            || self
                .editing_queues
                .iter()
                .any(|queue| !queue.running_job_ids.is_empty() || !queue.queued_job_ids.is_empty())
    }

    /// Whether nothing at all is in flight.
    pub fn is_idle(&self) -> bool {
        !self.requires_agent_stop()
            && self.git_checkouts.is_empty()
            && self.source_operations.is_empty()
            && self.unsaved_drafts.is_empty()
            && self.operations.is_empty()
            && self.submissions_in_flight.is_empty()
            && self.refinements_in_flight == 0
    }
}

impl Workbench {
    /// Lists what quitting would stop or interrupt, from one consistent writer section, without
    /// changing anything (control lane). See [`ShutdownPreparation`].
    pub fn prepare_shutdown(&self) -> Result<ShutdownPreparation, WorkbenchError> {
        let (submissions_in_flight, refinements) = self.agents.in_flight();
        let operations = self
            .active_operations()
            .into_iter()
            .map(|(operation_id, lane)| ShutdownOperation {
                operation_id: operation_id.as_str().to_owned(),
                lane,
            })
            .collect();
        let state = self.writer()?;
        let connection = &state.store.connection;
        let running_turns = connection
            .prepare(
                "SELECT r.run_id,r.conversation_id,r.specification_id,r.project_id,json_extract(a.snapshot,'$.status'),r.editing_worker,r.cancel_requested
                 FROM agent_reservations r JOIN agent_runs a ON a.id=r.run_id ORDER BY a.ordinal",
            )?
            .query_map([], |row| {
                Ok((
                    (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                    (
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ),
                    row.get::<_, String>(4)?,
                    row.get::<_, bool>(5)?,
                    row.get::<_, bool>(6)?,
                ))
            })?
            .map(|row| {
                let (
                    (run_id, conversation_id),
                    (specification_id, project_id),
                    status,
                    editing_worker,
                    stop,
                ) = row?;
                Ok(ShutdownRun {
                    run_id,
                    conversation_id,
                    specification_id,
                    project_id,
                    status: serde_json::from_value(serde_json::Value::String(status))?,
                    editing_worker,
                    stop_requested: stop,
                })
            })
            .collect::<Result<Vec<_>, WorkbenchError>>()?;
        let mut queues: BTreeMap<String, ShutdownQueue> = BTreeMap::new();
        let jobs = connection
            .prepare(
                "SELECT j.specification_id,j.id,j.state,e.paused FROM editing_jobs j JOIN editing_specs e ON e.specification_id=j.specification_id
                 WHERE j.state IN('Running','Queued','NeedsResubmission') ORDER BY j.specification_id,j.ordinal",
            )?
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (specification_id, job_id, job_state, paused) in jobs {
            let queue = queues
                .entry(specification_id.clone())
                .or_insert_with(|| ShutdownQueue {
                    specification_id,
                    running_job_ids: Vec::new(),
                    queued_job_ids: Vec::new(),
                    paused,
                });
            if job_state == "Running" {
                queue.running_job_ids.push(job_id);
            } else {
                queue.queued_job_ids.push(job_id);
            }
        }
        let source_operations = connection
            .prepare(
                "SELECT specification_id,COALESCE(operation_id,own_change_operation_id)
                 FROM source_reservations ORDER BY specification_id",
            )?
            .query_map([], |row| {
                Ok(ShutdownSourceOperation {
                    specification_id: row.get(0)?,
                    operation_id: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let git_checkouts = state
            .checkouts
            .reserved_roots()
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        let mut unsaved_drafts: Vec<ShutdownDraft> = state
            .transient_drafts
            .values()
            .filter(|transient| !transient.draft.body.trim().is_empty())
            .map(|transient| ShutdownDraft {
                draft_id: transient.draft.id.clone(),
                specification_id: transient.draft.specification_id.clone(),
                project_id: transient.draft.project_id.clone(),
                conversation_id: transient.draft.conversation_id.clone(),
            })
            .collect();
        unsaved_drafts.sort_by(|a, b| a.draft_id.cmp(&b.draft_id));
        Ok(ShutdownPreparation {
            running_turns,
            editing_queues: queues.into_values().collect(),
            git_checkouts,
            source_operations,
            unsaved_drafts,
            operations,
            submissions_in_flight,
            refinements_in_flight: refinements as u64,
        })
    }
}

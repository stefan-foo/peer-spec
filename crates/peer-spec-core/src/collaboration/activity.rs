//! Agent activity and typing in shared presence (SPEC-018 design §6, REQ-117, REQ-119).
//!
//! Activity comes from the local run lifecycle, never from interface events:
//! `agent::persistence::publish_run` calls [`run_published`] after every run commit, and a share
//! that starts or a replica link that attaches is seeded once from the store ([`active_turns`]).
//! Each hosted share and live replica keeps its own agent's turns in a [`RunActivities`] and puts
//! the latest started one in presence. Only discussions that the share discloses (host) or that
//! the replica received or submitted (guest) are named; every other turn is dropped here, so a
//! private turn never reaches a peer (REQ-117.4). Typing is reported by the composer through
//! [`Workbench::set_typing`] under the same rule. Nothing here writes the store.
//!
//! Dependency direction: uses `hosting` and `replica` for the in-memory presence, `share` for the
//! record, `agent` for run statuses; `agent::persistence` calls in.
use super::protocol::scalar::WireUuid;
use super::replica::shared_replica_discussion;
use super::share::ActivityRecord;
use crate::agent::AgentRunStatus;
use crate::agent::run_summaries::{ACTIVE_RUN, DISCUSSION_TURN};
use crate::{ChangeKind, Workbench, WorkbenchError, WriterSection};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// One agent turn as presence shows it: its shared discussion and whether it waits for its
/// owner (Q4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Turn {
    pub discussion: WireUuid,
    pub waiting_for_owner: bool,
}

/// This device's agent turns in one share or replica, by run. In memory only.
#[derive(Default)]
pub(crate) struct RunActivities(Mutex<HashMap<String, ActivityRecord>>);

impl RunActivities {
    /// Records `run_id`'s turn (`None`: ended or not shared) and returns the activity presence
    /// shows: the latest started turn. A turn keeps its start while it stays in one discussion.
    pub(crate) fn update(&self, run_id: &str, turn: Option<Turn>) -> Option<ActivityRecord> {
        let mut runs = crate::execution::recover_lock(&self.0);
        match turn {
            Some(turn) => {
                let started_at = runs
                    .get(run_id)
                    .filter(|record| record.discussion == turn.discussion)
                    .map_or_else(Instant::now, |record| record.started_at);
                runs.insert(
                    run_id.to_owned(),
                    ActivityRecord {
                        discussion: turn.discussion,
                        started_at,
                        waiting_for_owner: turn.waiting_for_owner,
                    },
                );
            }
            None => {
                runs.remove(run_id);
            }
        }
        runs.values()
            .max_by_key(|record| record.started_at)
            .copied()
    }
}

/// A discussion's wire identity: local identities are UUIDs, stored in any letter case.
pub(crate) fn wire_discussion(conversation_id: &str) -> Option<WireUuid> {
    WireUuid::parse(&conversation_id.to_ascii_lowercase()).ok()
}

/// The presence state of a run in `status`: `Some(waiting_for_owner)` while a provider turn is in
/// progress; a queued run is not one.
fn in_progress(status: Option<AgentRunStatus>) -> Option<bool> {
    status
        .filter(|status| status.is_active())
        .map(|status| status == AgentRunStatus::WaitingForAnswers)
}

/// The wake hint of the run lifecycle: updates this device's agent activity in every hosted share
/// and live replica after a commit of `run_id`. Reads the store only while a share or replica is
/// live and the run is in progress.
pub(crate) fn run_published(
    state: &WriterSection<'_>,
    run_id: &str,
    conversation_id: &str,
    status: Option<AgentRunStatus>,
) -> Result<(), WorkbenchError> {
    let shares = state.shares();
    let replicas = state.replicas();
    let sessions = replicas.live_sessions();
    if !shares.any_live() && sessions.is_empty() {
        return Ok(());
    }
    let connection = &state.store.connection;
    let progress = match (in_progress(status), wire_discussion(conversation_id)) {
        (Some(waiting), Some(discussion)) if is_discussion_turn(connection, run_id)? => {
            Some((discussion, waiting))
        }
        _ => None,
    };
    let turn = |shared: bool| {
        progress
            .filter(|_| shared)
            .map(|(discussion, waiting_for_owner)| Turn {
                discussion,
                waiting_for_owner,
            })
    };
    shares.run_activity(run_id, |share_discloses| {
        turn(progress.is_some_and(|(discussion, _)| share_discloses(discussion)))
    });
    for (session, specification_id) in sessions {
        let shared = match progress {
            Some(_) => shared_replica_discussion(connection, session, conversation_id)?,
            None => false,
        };
        if let (Some(version), Some(specification_id)) = (
            replicas.run_activity(session, run_id, turn(shared)),
            specification_id,
        ) {
            state.publish(ChangeKind::PresenceChanged {
                specification_id,
                version,
            })?;
        }
    }
    Ok(())
}

fn is_discussion_turn(connection: &Connection, run_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!("SELECT {DISCUSSION_TURN} FROM agent_runs r WHERE r.id=?1"),
            [run_id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false))
}

/// Every discussion turn of this device's agent in progress now, with its discussion and
/// whether it waits for its owner: the seed of a share that starts or a link that attaches.
pub(crate) fn active_turns(
    connection: &Connection,
) -> Result<Vec<(String, String, bool)>, WorkbenchError> {
    let mut statement = connection.prepare(&format!(
        "SELECT r.id,r.conversation_id,json_extract(r.snapshot,'$.status')='WaitingForAnswers'
         FROM agent_runs r WHERE {ACTIVE_RUN} AND {DISCUSSION_TURN}"
    ))?;
    let turns = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    Ok(turns)
}

impl Workbench {
    /// Reports that this person is typing in `discussion` of `specification_id` (`None`: stopped,
    /// for example after sending). The composer calls it at most every 3 s per discussion while
    /// keys are pressed; no text is passed. Each report renews a 5 s lease that the host enforces
    /// (REQ-119.3). Only a discussion the share discloses (host) or the replica shares (guest) is
    /// reported; any other discussion, and a specification that is not shared or joined now,
    /// reports nothing.
    pub fn set_typing(
        &self,
        specification_id: &str,
        discussion: Option<String>,
    ) -> Result<(), WorkbenchError> {
        let discussion = discussion.as_deref();
        if self
            .core
            .shares
            .set_typing(specification_id, discussion.and_then(wire_discussion))
        {
            return Ok(());
        }
        let reads = self.core.reads()?;
        let Some(session) = super::replica::live_session_of(&reads, specification_id)? else {
            return Ok(());
        };
        let typing = match discussion {
            Some(discussion) if shared_replica_discussion(&reads, session, discussion)? => {
                wire_discussion(discussion)
            }
            _ => None,
        };
        drop(reads);
        if let Some(version) = self.core.replicas().set_presence_typing(session, typing) {
            self.core.changes().publish(ChangeKind::PresenceChanged {
                specification_id: specification_id.to_owned(),
                version,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "activity_tests.rs"]
mod tests;

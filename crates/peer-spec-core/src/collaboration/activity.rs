//! Agent activity and typing in shared presence (SPEC-018 design §6, REQ-117, REQ-119).
//!
//! Activity comes from the local run lifecycle, never from interface events:
//! `agent::persistence::publish_run` calls [`run_published`] after every run commit, and a share
//! that starts or a replica link that attaches is seeded once from the store ([`active_turns`]).
//! Each hosted share and live replica keeps its own agent's turns in a [`RunActivities`] and puts
//! the latest started one in presence. Only discussions that the share discloses (host) or that
//! the replica received or submitted (guest) are named; every other turn is dropped here, so a
//! private turn never reaches a peer (REQ-117.4). Both rules are judged from memory: the share's
//! disclosure and the replica's shared discussions. Typing is reported by the composer through
//! [`Workbench::set_typing`] under the same rule and reads no store. Nothing here writes the
//! store.
//!
//! Dependency direction: uses `hosting` and `replica` for the in-memory presence, `share` for the
//! record, `agent` for run statuses; `agent::persistence` calls in.
use super::hosting::wire_id;
use super::protocol::scalar::WireUuid;
use super::share::ActivityRecord;
use crate::agent::AgentRunStatus;
use crate::agent::run_summaries::{ACTIVE_RUN, DISCUSSION_TURN, is_discussion_turn};
use crate::{ChangeKind, Workbench, WorkbenchError, WriterSection};
use rusqlite::Connection;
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

/// What the live shares and replicas know of a run's turn in a discussion, ordered so the most
/// any of them knows wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Known {
    /// None shows the discussion: the turn is shown nowhere, whatever the run is.
    Hidden,
    /// One shows the discussion and has not recorded the run in it.
    Shown,
    /// One recorded the run as a turn in the discussion: it is known to be a discussion turn.
    Recorded,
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

    /// Whether `run_id` is recorded as a turn in `discussion`.
    pub(crate) fn records(&self, run_id: &str, discussion: WireUuid) -> bool {
        crate::execution::recover_lock(&self.0)
            .get(run_id)
            .is_some_and(|record| record.discussion == discussion)
    }
}

/// The presence state of a run in `status`: `Some(waiting_for_owner)` while a provider turn is in
/// progress; a queued run is not one.
fn in_progress(status: Option<AgentRunStatus>) -> Option<bool> {
    status
        .filter(|status| status.is_active())
        .map(|status| status == AgentRunStatus::WaitingForAnswers)
}

/// The wake hint of the run lifecycle: updates this device's agent activity in every hosted share
/// and live replica after a commit of `run_id`. Reads the store only for a run in progress in a
/// discussion some share or replica shows and none recorded yet: whether it is the discussion's
/// own turn, which a run keeps for good.
pub(crate) fn run_published(
    state: &WriterSection<'_>,
    run_id: &str,
    conversation_id: &str,
    status: Option<AgentRunStatus>,
) -> Result<(), WorkbenchError> {
    let shares = state.shares();
    let replicas = state.replicas();
    if !shares.any_live() && !replicas.any_live() {
        return Ok(());
    }
    let turn = match (in_progress(status), wire_id(conversation_id)) {
        (Some(waiting_for_owner), Some(discussion)) => {
            let turn = Turn {
                discussion,
                waiting_for_owner,
            };
            match shares
                .known(run_id, discussion)
                .max(replicas.known(run_id, discussion))
            {
                Known::Hidden => None,
                Known::Recorded => Some(turn),
                Known::Shown => {
                    is_discussion_turn(&state.store.connection, run_id)?.then_some(turn)
                }
            }
        }
        _ => None,
    };
    shares.run_activity(run_id, turn);
    for (specification_id, version) in replicas.run_activity(run_id, turn) {
        state.publish(ChangeKind::PresenceChanged {
            specification_id,
            version,
        })?;
    }
    Ok(())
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
        let discussion = discussion.as_deref().and_then(wire_id);
        if self.core.shares.set_typing(specification_id, discussion) {
            return Ok(());
        }
        if let Some(version) = self
            .core
            .replicas()
            .set_presence_typing(specification_id, discussion)
        {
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

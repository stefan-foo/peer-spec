//! The guest replica of a shared specification (SPEC-009 revision 2026-10-10, "Guest replica",
//! "Replication"; work package WP-C).
//!
//! A joined specification is written to `<data>/replicas/<session>/<folder>` and registered in
//! the catalog as an ordinary specification of an app-owned replica project (discovery roots
//! empty, trusted), bound by `replica_bindings` to its session, so the reader, discussions and
//! local agents work unchanged. The person never edits that folder; only applying the host's
//! published manifests writes it ([`sink`]).
//!
//! Ownership and flow:
//! - [`join`]: nearby browsing while the Join sheet is open and the join itself, on its own
//!   thread (never an execution lane), up to the started link;
//! - [`sink`]: the [`ReplicaSink`](super::share::ReplicaSink) the link calls: it verifies and
//!   applies records in one writer transaction per batch, stores fetched objects, materializes the
//!   folder, answers the outbox and settles receipts;
//! - [`outbox`]: turns the person's local changes in a replica's discussions into commands (a
//!   registered follower thread of the change feed) and an agent edit into `PublishProposal`
//!   ([`submit_edit`], called at the source-write boundary of `review`);
//! - [`runtime`]: the in-memory links, joins and nearby browser of one workbench.
//!
//! Domain modules stay unaware of collaboration: discussions change through
//! `conversations::shared`, people through `people`, and `review` asks [`authority`] at its one
//! source-write boundary.
//!
//! Dependency direction: uses `share`, `guest`, `discovery`, `invitation`, `trust`, `identity`,
//! `persistence` and the codec, plus `conversations::shared`, `people`, `catalog`, `projects`,
//! `review` (proposal settlement) and `storage`. Nothing in `collaboration` depends on it.
mod binding;
mod join;
mod materialize;
mod outbox;
mod runtime;
mod schema;
mod sink;
#[cfg(test)]
mod tests;

use super::protocol::scalar::WireUuid;
use super::trust::MemberRole;
use crate::{Workbench, WorkbenchError};
use rusqlite::Connection;

pub(crate) use binding::ReplicaState;
pub use join::{JoinFailure, JoinId, JoinStatus, JoinTarget, NearbyJoinMode, NearbyShare};
pub(crate) use outbox::{ReplicaEdit, submit_edit};
pub(crate) use runtime::ReplicaRuntime;
pub(crate) use schema::upgrade_to_22;

/// Who may write a specification's source files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Authority {
    /// This device: source writes go through the local source operation.
    Local,
    /// The host of `session`: an edit becomes a `PublishProposal` command; only the host's
    /// published manifests change the replica's files.
    Replica { session: WireUuid },
}

/// The source authority of `specification_id`, read through any connection.
pub(crate) fn authority(
    connection: &Connection,
    specification_id: &str,
) -> Result<Authority, WorkbenchError> {
    Ok(match binding::session_of(connection, specification_id)? {
        Some(session) => Authority::Replica { session },
        None => Authority::Local,
    })
}

/// Whether a discussion with these owner columns belongs to a joined specification or to the
/// project of one. Shared discussions are the host's: only the host deletes them, and a replica
/// never sends or applies a deletion (D14).
pub(crate) fn owns_discussion(
    connection: &Connection,
    specification_id: Option<&str>,
    project_id: Option<&str>,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM replica_bindings WHERE specification_id=?1 OR project_id=?2)",
        rusqlite::params![specification_id, project_id],
        |row| row.get(0),
    )?)
}

/// After a restart no replica is connected: every joining or active binding becomes `paused`
/// until the person reconnects it ([`Workbench::reconnect_share`]). Runs when the store opens.
pub(crate) fn pause_after_restart(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE replica_bindings SET state='paused' WHERE state IN ('joining','active')",
        [],
    )?;
    Ok(())
}

/// A guest's role in a shared specification, as interfaces show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReplicaRole {
    /// The host.
    Owner,
    Viewer,
    Commenter,
    Editor,
}

impl From<MemberRole> for ReplicaRole {
    fn from(role: MemberRole) -> Self {
        match role {
            MemberRole::Viewer => Self::Viewer,
            MemberRole::Commenter => Self::Commenter,
            MemberRole::Editor => Self::Editor,
        }
    }
}

/// The replica link's connection as interfaces show it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ReplicaLinkStatus {
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
    },
    /// Not connected: after a restart, or while Collaboration is off. Reconnect resumes it.
    Paused,
    /// The person left; the replica stays readable.
    Left,
    /// The host ended sharing or removed this person, or the histories differ.
    Ended,
}

/// One person in a shared specification.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReplicaPerson {
    pub person: crate::people::PersonRef,
    pub role: ReplicaRole,
    /// Connected now (has a presence entry).
    pub present: bool,
    /// The specification-relative path of the file this person has open.
    pub open_file: Option<String>,
}

/// An agent edit the host refused, with the reason to show.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RefusedProposal {
    pub proposal_id: String,
    pub reason: String,
}

/// A replica's sharing state.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReplicaStatus {
    pub specification_id: String,
    pub host_label: String,
    /// This person's current role; interfaces hide composers for a Viewer and edit actions for
    /// anyone but an Editor.
    pub role: ReplicaRole,
    pub link: ReplicaLinkStatus,
    /// The host first, then the members in admission order; revoked members are omitted.
    pub people: Vec<ReplicaPerson>,
    /// Commands waiting for the host's answer.
    pub pending_count: u64,
    pub refused_proposals: Vec<RefusedProposal>,
}

impl Workbench {
    /// A handle on this workbench for a replica thread: it shares the state and never stops
    /// anything when dropped.
    fn replica_handle(&self) -> Workbench {
        Workbench {
            core: std::sync::Arc::clone(&self.core),
            agents: std::sync::Arc::clone(&self.agents),
            scheduling: self.scheduling.shared(),
            data_directory: self.data_directory.clone(),
        }
    }

    /// Leaves a shared specification: stops its link and follower. The replica stays readable;
    /// unanswered commands stay queued for a later reconnect.
    pub fn leave_share(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        let session = {
            let state = self.writer()?;
            let binding = binding::by_specification(&state.store.connection, specification_id)?
                .ok_or_else(not_shared)?;
            if binding.state != ReplicaState::Ended {
                binding::set_state(
                    &state.store.connection,
                    binding.session(),
                    ReplicaState::Left,
                )?;
            }
            binding.session()
        };
        if let Some(live) = self.core.replicas().remove(session) {
            live.stop();
        }
        self.core
            .changes()
            .publish(crate::ChangeKind::ShareChanged {
                specification_id: specification_id.to_owned(),
            });
        Ok(())
    }

    /// Connects a paused (after a restart) or left replica again from its stored link target.
    /// Never happens on its own. A replica whose host ended sharing is refused.
    pub fn reconnect_share(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        let binding = binding::by_specification(&*self.core.reads()?, specification_id)?
            .ok_or_else(not_shared)?;
        if binding.state == ReplicaState::Ended {
            return Err(WorkbenchError::Conflict(
                "The host ended sharing this specification.".into(),
            ));
        }
        join::reconnect(self, binding.target.clone())?;
        {
            let state = self.writer()?;
            let materialized: bool = state.store.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM replica_files WHERE session=?1)",
                [binding.session().to_string()],
                |row| row.get(0),
            )?;
            let resumed = if materialized {
                ReplicaState::Active
            } else {
                ReplicaState::Joining
            };
            binding::set_state(&state.store.connection, binding.session(), resumed)?;
        }
        self.core
            .changes()
            .publish(crate::ChangeKind::ShareChanged {
                specification_id: specification_id.to_owned(),
            });
        Ok(())
    }

    /// The sharing state of a replica, or `None` for a specification that is not one.
    pub fn replica_status(
        &self,
        specification_id: &str,
    ) -> Result<Option<ReplicaStatus>, WorkbenchError> {
        let reads = self.core.reads()?;
        let Some(binding) = binding::by_specification(&reads, specification_id)? else {
            return Ok(None);
        };
        let session = binding.session();
        let live = self.core.replicas().status(session);
        let collaborating = matches!(
            self.collaboration_state()?.phase,
            super::lifecycle::CollaborationPhase::Active
        );
        let link = match (binding.state, &live) {
            (ReplicaState::Left, _) => ReplicaLinkStatus::Left,
            (ReplicaState::Ended, _) => ReplicaLinkStatus::Ended,
            (_, Some(live)) if collaborating => match live.link() {
                super::share::LinkState::Connecting => ReplicaLinkStatus::Connecting,
                super::share::LinkState::Connected => ReplicaLinkStatus::Connected,
                super::share::LinkState::Reconnecting { attempt } => {
                    ReplicaLinkStatus::Reconnecting { attempt }
                }
                super::share::LinkState::Ended { .. } => ReplicaLinkStatus::Ended,
            },
            _ => ReplicaLinkStatus::Paused,
        };
        let presence = match (&live, &link) {
            (Some(live), ReplicaLinkStatus::Connected) => live.presence(),
            _ => Vec::new(),
        };
        let presence_of = |member: Option<WireUuid>| {
            presence
                .iter()
                .find(|entry| entry.member == member)
                .map(|entry| entry.file.clone())
        };
        let mut people = Vec::new();
        let host = super::identity::KeyPin::parse(&binding.target.host_pin).map_err(|_| {
            WorkbenchError::RecoveryRequired("A replica binding names an invalid host.".into())
        })?;
        if let Some(host) = crate::people::by_pin(&reads, &host)? {
            let present = presence_of(None);
            people.push(ReplicaPerson {
                person: crate::people::person(&reads, &host)?,
                role: ReplicaRole::Owner,
                present: present.is_some(),
                open_file: present.flatten(),
            });
        }
        let mut query = reads.prepare(
            "SELECT member,person_id,role FROM replica_members
             WHERE session=?1 AND role<>'revoked' ORDER BY rowid",
        )?;
        let members = query
            .query_map([session.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, crate::people::PersonId>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (member, person, role) in members {
            let role = MemberRole::from_name(&role).ok_or_else(|| {
                WorkbenchError::RecoveryRequired("A replica member has an invalid role.".into())
            })?;
            let present = WireUuid::parse(&member)
                .ok()
                .and_then(|member| presence_of(Some(member)));
            people.push(ReplicaPerson {
                person: crate::people::person(&reads, &person)?,
                role: role.into(),
                present: present.is_some(),
                open_file: present.flatten(),
            });
        }
        let pending_count: i64 = reads.query_row(
            "SELECT count(*) FROM replica_outbox WHERE session=?1",
            [session.to_string()],
            |row| row.get(0),
        )?;
        let mut query = reads.prepare(
            "SELECT substr(local_key,10),refusal FROM replica_sent
             WHERE session=?1 AND local_key LIKE 'proposal:%' AND refusal IS NOT NULL ORDER BY rowid",
        )?;
        let refused_proposals = query
            .query_map([session.to_string()], |row| {
                Ok(RefusedProposal {
                    proposal_id: row.get(0)?,
                    reason: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(ReplicaStatus {
            specification_id: binding.specification_id.clone(),
            host_label: binding.host_label.clone(),
            role: binding.role.into(),
            link,
            people,
            pending_count: u64::try_from(pending_count).unwrap_or(0),
            refused_proposals,
        }))
    }

    /// Sends the person's own message that the host refused ("Not sent") again, as a new
    /// operation: it shows as sending until the host answers. Refused with `Unavailable` for a
    /// message never sent to a host and with `Conflict` for any other message, a Viewer's, or one
    /// of a replica that no longer takes changes.
    pub fn retry_message(&self, message_id: &str) -> Result<(), WorkbenchError> {
        outbox::retry_message(&self.core, message_id)
    }

    /// Sets the file this person has open in a replica (`None`: none), shown to the others.
    /// Nothing is sent while the replica is not connected.
    pub fn set_replica_open_file(
        &self,
        specification_id: &str,
        relative_path: Option<String>,
    ) -> Result<(), WorkbenchError> {
        let session =
            binding::session_of(&*self.core.reads()?, specification_id)?.ok_or_else(not_shared)?;
        self.core.replicas().set_presence(session, relative_path);
        Ok(())
    }
}

fn not_shared() -> WorkbenchError {
    WorkbenchError::Unavailable("This specification is not a joined shared specification.".into())
}

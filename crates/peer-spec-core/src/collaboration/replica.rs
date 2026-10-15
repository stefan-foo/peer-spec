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
//! - [`runtime`]: the in-memory links, joins and nearby browser of one workbench;
//! - the linked checkout (D16, schema 24): the person's own checkout of the host's repository,
//!   which the replica's agents read as code context ([`Workbench::link_replica_checkout`]) and
//!   whose branch, HEAD and outside changes travel in presence.
//!
//! Domain modules stay unaware of collaboration: discussions change through
//! `conversations::shared`, people through `people`, and `review` asks [`authority`] at its one
//! source-write boundary.
//!
//! Dependency direction: uses `share`, `guest`, `discovery`, `invitation`, `trust`, `identity`,
//! `persistence` and the codec, plus `conversations::shared`, `people`, `catalog`, `projects`,
//! `review` (proposal settlement) and `storage`. Nothing in `collaboration` depends on it.
pub(super) mod binding;
mod join;
mod materialize;
mod outbox;
mod runtime;
mod schema;
mod sink;
#[cfg(test)]
mod tests;

use super::code_context::{self, CodeWatch, PresentPerson};
use super::protocol::scalar::WireUuid;
use super::share::RepositoryState;
use super::trust::MemberRole;
use crate::{Cancellation, CoreState, Workbench, WorkbenchError, files};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use binding::ReplicaState;
pub use join::{JoinFailure, JoinId, JoinStatus, JoinTarget, NearbyJoinMode, NearbyShare};
pub(crate) use outbox::{ReplicaEdit, submit_edit};
pub(crate) use runtime::ReplicaRuntime;
pub(crate) use schema::{upgrade_to_22, upgrade_to_24, upgrade_to_26};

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

/// Whether this person may accept or reject proposals of `specification_id` (SPEC-018 REQ-120.3):
/// always for a specification of this device; for a replica only as an Editor, the one role whose
/// agent edits reach the host ([`submit_edit`]). The decision commands still revalidate.
pub(crate) fn decides_proposals(
    connection: &Connection,
    specification_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(binding::by_specification(connection, specification_id)?
        .is_none_or(|binding| binding.role == MemberRole::Editor))
}

/// The discussions shared in `session`: received from the host, or submitted to it and not
/// refused. Any other discussion of a replica stays on this device, so its agent activity and
/// typing are never sent (REQ-117.4). A live replica keeps them in memory
/// ([`runtime::LiveStatus::shares_discussion`]), seeded when its link attaches and refreshed by
/// the link after it applied, sent or settled changes, so the presence path reads no store.
pub(crate) fn shared_discussions(
    connection: &Connection,
    session: WireUuid,
) -> Result<std::collections::HashSet<WireUuid>, WorkbenchError> {
    let prefix = binding::key::conversation("");
    // Every key with the prefix sorts between it and the prefix with its ':' raised to ';'.
    let end = format!("{};", &prefix[..prefix.len() - 1]);
    let mut query = connection.prepare(
        "SELECT substr(local_key,?4) FROM replica_sent
         WHERE session=?1 AND local_key>?2 AND local_key<?3 AND refusal IS NULL",
    )?;
    let ids = query
        .query_map(
            rusqlite::params![session.to_string(), prefix, end, prefix.len() as i64 + 1],
            |row| row.get::<_, String>(0),
        )?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids
        .iter()
        .filter_map(|id| super::hosting::wire_id(id))
        .collect())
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
    /// The device key pin (lowercase hex) of a remote person, the identity interfaces match
    /// presence and code context on; `None` for this device's own person.
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub pin: Option<super::identity::KeyPin>,
    pub role: ReplicaRole,
    /// Connected now (has a presence entry).
    pub present: bool,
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
    /// The host shares a repository identity, so a checkout can be linked (D16).
    pub host_shares_repository: bool,
    /// The repository root of this person's linked checkout, if any.
    pub linked_checkout: Option<String>,
}

/// A local project whose repository is the one the host shares (D16), suggested for linking.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SuggestedCheckout {
    /// The repository root to pass to [`Workbench::link_replica_checkout`].
    pub path: String,
    pub project_label: String,
}

/// A local project's repository, a candidate for a linked checkout.
struct LocalCheckout {
    root: std::path::PathBuf,
    identity: String,
    project: crate::ProjectRow,
}

impl Workbench {
    /// A handle on this workbench for a collaboration thread (a replica's or a share's): it
    /// shares the state and never stops anything when dropped.
    pub(in crate::collaboration) fn thread_handle(&self) -> Workbench {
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
        let presence = self.core.replicas().remove(session).map(|live| {
            let status = Arc::clone(&live.status);
            live.stop();
            // Nobody is present for this device any more.
            status.presence_ended()
        });
        self.core
            .changes()
            .publish(crate::ChangeKind::ShareChanged {
                specification_id: specification_id.to_owned(),
            });
        if let Some(version) = presence {
            self.core
                .changes()
                .publish(crate::ChangeKind::PresenceChanged {
                    specification_id: specification_id.to_owned(),
                    version,
                });
        }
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
        let present =
            |member: Option<WireUuid>| presence.iter().any(|entry| entry.member == member);
        let mut people = Vec::new();
        let host_pin = parse_host_pin(&binding.target.host_pin)?;
        if let Some(host) = crate::people::by_pin(&reads, &host_pin)? {
            people.push(ReplicaPerson {
                person: crate::people::person(&reads, &host)?,
                pin: Some(host_pin),
                role: ReplicaRole::Owner,
                present: present(None),
            });
        }
        let mut query = reads.prepare(
            "SELECT m.member,m.person_id,m.role,p.pin FROM replica_members m
             LEFT JOIN people p ON p.id=m.person_id
             WHERE m.session=?1 AND m.role<>'revoked' ORDER BY m.rowid",
        )?;
        let members = query
            .query_map([session.to_string()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, crate::people::PersonId>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(query);
        for (member, person, role, pin) in members {
            let role = MemberRole::from_name(&role).ok_or_else(|| {
                WorkbenchError::RecoveryRequired("A replica member has an invalid role.".into())
            })?;
            let pin = pin.as_deref().map(parse_person_pin).transpose()?;
            let present = WireUuid::parse(&member).is_ok_and(|member| present(Some(member)));
            people.push(ReplicaPerson {
                person: crate::people::person(&reads, &person)?,
                pin,
                role: role.into(),
                present,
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
        drop(query);
        let linked_checkout =
            binding::linked_checkout(&reads, specification_id)?.map(|checkout| checkout.path);
        Ok(Some(ReplicaStatus {
            specification_id: binding.specification_id.clone(),
            host_label: binding.host_label.clone(),
            role: binding.role.into(),
            link,
            people,
            pending_count: u64::try_from(pending_count).unwrap_or(0),
            refused_proposals,
            host_shares_repository: binding.host_repository.is_some(),
            linked_checkout,
        }))
    }

    /// Sends the person's own message that the host refused ("Not sent") again, as a new
    /// operation: it shows as sending until the host answers. Refused with `Unavailable` for a
    /// message never sent to a host and with `Conflict` for any other message, a Viewer's, or one
    /// of a replica that no longer takes changes.
    pub fn retry_message(&self, message_id: &str) -> Result<(), WorkbenchError> {
        outbox::retry_message(&self.core, message_id, || {
            Ok(join::device_identity(self, false)?.pin())
        })
    }

    /// The present people of a connected replica with their code context, host first (D16);
    /// `None` for a specification that is not a replica or while it is not connected. This
    /// person's own state is the latest local read rather than the host's echo. A HEAD whose
    /// distance from the host's is not counted yet wakes the code watch, which counts it in the
    /// linked checkout and announces `ShareChanged`.
    pub(crate) fn replica_code_context(
        &self,
        specification_id: &str,
    ) -> Result<Option<Vec<PresentPerson>>, WorkbenchError> {
        let reads = self.core.reads()?;
        let Some(binding) = binding::by_specification(&reads, specification_id)? else {
            return Ok(None);
        };
        let Some(live) = self.core.replicas().status(binding.session()) else {
            return Ok(None);
        };
        if live.link() != super::share::LinkState::Connected {
            return Ok(None);
        }
        let own = binding.target.member;
        let host_pin = parse_host_pin(&binding.target.host_pin)?;
        let mut people = Vec::new();
        for entry in live.presence() {
            let ((label, pin), repository) = match entry.member {
                None => (
                    (binding.host_label.clone(), Some(host_pin)),
                    entry.repository,
                ),
                Some(member) if member == own => ((String::new(), None), live.repository()),
                Some(member) => (
                    member_person(&reads, binding.session(), member)?,
                    entry.repository,
                ),
            };
            people.push(PresentPerson {
                label,
                pin,
                is_self: entry.member == Some(own),
                is_host: entry.member.is_none(),
                repository,
                distance: None,
                head_facts: None,
            });
        }
        if live.commits.attach(&mut people) {
            self.core.replicas().refresh_code(binding.session());
        }
        Ok(Some(people))
    }

    /// Local projects whose repository is the one the host of `specification_id` shares, by
    /// repository root (D16). Empty when the host shares none. Reads each project's Git
    /// metadata (bounded); run it off the interactive lane.
    pub fn suggested_replica_checkouts(
        &self,
        specification_id: &str,
    ) -> Result<Vec<SuggestedCheckout>, WorkbenchError> {
        let host = binding::by_specification(&*self.core.reads()?, specification_id)?
            .ok_or_else(not_shared)?
            .host_repository;
        let Some(host) = host else {
            return Ok(Vec::new());
        };
        let mut suggestions: Vec<SuggestedCheckout> = Vec::new();
        for checkout in self.local_checkouts()? {
            let path = files::path_string(&checkout.root)?;
            if checkout.identity == host && !suggestions.iter().any(|known| known.path == path) {
                suggestions.push(SuggestedCheckout {
                    path,
                    project_label: checkout.project.label,
                });
            }
        }
        Ok(suggestions)
    }

    /// The local projects (not replicas) inside a readable Git repository with commits, with
    /// their repository root and identity. A project whose Git cannot be read is left out.
    fn local_checkouts(&self) -> Result<Vec<LocalCheckout>, WorkbenchError> {
        let replica_projects: Vec<String> = self
            .core
            .reads()?
            .prepare("SELECT project_id FROM replica_bindings")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let cancellation = Cancellation::new();
        let mut checkouts = Vec::new();
        for project in &self.core.catalog().projects {
            if replica_projects.contains(&project.id) {
                continue;
            }
            let Ok(Some((root, identity))) = crate::repository::repository_identity(
                self.core.directory(),
                Path::new(&project.path),
                &cancellation,
            ) else {
                continue;
            };
            checkouts.push(LocalCheckout {
                root,
                identity,
                project: project.clone(),
            });
        }
        Ok(checkouts)
    }

    /// Links this person's own checkout of the host's repository to a joined specification
    /// (D16): its agents then read that checkout as their read-only code context, and its
    /// branch, HEAD and outside changes travel in presence. `path` is any folder in the
    /// checkout; the repository root is recorded with its folder identity and the local project
    /// whose trust the link goes through. Refused with `Conflict` when the host shares no
    /// repository or the checkout is a different repository (another root commit), with
    /// `InvalidInput` outside a Git repository with commits, and with `ProjectNotTrusted` unless
    /// an opened, trusted local project has the same repository root (the project trust gate,
    /// D39, applies to a linked checkout as to a registered project).
    pub fn link_replica_checkout(
        &self,
        specification_id: &str,
        path: &str,
    ) -> Result<(), WorkbenchError> {
        let binding = binding::by_specification(&*self.core.reads()?, specification_id)?
            .ok_or_else(not_shared)?;
        let host = binding.host_repository.clone().ok_or_else(|| {
            WorkbenchError::Conflict("The host does not share a repository to link.".into())
        })?;
        let (root, identity) = crate::repository::repository_identity(
            self.core.directory(),
            Path::new(path),
            &Cancellation::new(),
        )?
        .ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "Choose a folder in a Git repository with at least one commit.".into(),
            )
        })?;
        if identity != host {
            return Err(WorkbenchError::Conflict(
                "This checkout is a different repository than the one the host shares.".into(),
            ));
        }
        let (root, folder_identity) = files::canonical_directory(&root)?;
        // The project the checkout's files are trusted through: a trusted one when several local
        // projects share the root; the writer section checks the recorded answer again.
        let mut projects = Vec::new();
        for checkout in self.local_checkouts()? {
            // Another project's folder that cannot be opened now is not this checkout.
            if files::canonical_directory(&checkout.root).is_ok_and(|(other, _)| other == root) {
                projects.push(checkout.project);
            }
        }
        projects.sort_by_key(|project| project.trust != crate::ProjectTrust::Trusted);
        let project = projects.into_iter().next().ok_or_else(|| {
            WorkbenchError::ProjectNotTrusted(
                "Add this checkout as a project and trust it before linking it: your agents read its files.".into(),
            )
        })?;
        let checkout = binding::LinkedCheckout {
            path: files::path_string(&root)?,
            identity: folder_identity,
            project_id: Some(project.id),
        };
        self.set_replica_checkout(&binding, Some(&checkout))
    }

    /// Removes the linked checkout: the replica's agents read no code, and presence carries no
    /// code context. Nothing happens when none is linked.
    pub fn unlink_replica_checkout(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        let binding = binding::by_specification(&*self.core.reads()?, specification_id)?
            .ok_or_else(not_shared)?;
        self.set_replica_checkout(&binding, None)
    }

    fn set_replica_checkout(
        &self,
        binding: &binding::Binding,
        checkout: Option<&binding::LinkedCheckout>,
    ) -> Result<(), WorkbenchError> {
        {
            let state = self.writer()?;
            if let Some(checkout) = checkout {
                crate::projects::require_trusted_checkout(
                    &state.store.connection,
                    checkout.project_id.as_deref(),
                )?;
            }
            binding::set_linked_checkout(
                &state.store.connection,
                &binding.specification_id,
                checkout,
            )?;
            state.publish(crate::ChangeKind::ShareChanged {
                specification_id: binding.specification_id.clone(),
            })?;
        }
        self.core.replicas().refresh_code(binding.session());
        Ok(())
    }

    /// Sets the file this person has open in a replica (`None`: none), shown to the others and
    /// announced as `PresenceChanged`. Nothing is sent while the replica is not connected.
    pub fn set_replica_open_file(
        &self,
        specification_id: &str,
        relative_path: Option<String>,
    ) -> Result<(), WorkbenchError> {
        let session =
            binding::session_of(&*self.core.reads()?, specification_id)?.ok_or_else(not_shared)?;
        if let Some(version) = self.core.replicas().set_presence(session, relative_path) {
            self.core
                .changes()
                .publish(crate::ChangeKind::PresenceChanged {
                    specification_id: specification_id.to_owned(),
                    version,
                });
        }
        Ok(())
    }
}

/// The name and device key pin of a recorded session member; an empty name and no pin when the
/// member is not recorded yet.
fn member_person(
    connection: &Connection,
    session: WireUuid,
    member: WireUuid,
) -> Result<(String, Option<super::identity::KeyPin>), WorkbenchError> {
    use rusqlite::OptionalExtension;
    let person: Option<crate::people::PersonId> = connection
        .query_row(
            "SELECT person_id FROM replica_members WHERE session=?1 AND member=?2",
            [session.to_string(), member.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(person) = person else {
        return Ok((String::new(), None));
    };
    let (label, pin): (String, Option<String>) = connection
        .query_row(
            "SELECT label,pin FROM people WHERE id=?1",
            [person.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("The person is not recorded.".into()))?;
    Ok((label, pin.as_deref().map(parse_person_pin).transpose()?))
}

/// The device key pins of the session's recorded remote members (this device's own person has
/// none), revoked ones included: presence names whoever the host lists.
fn member_pins(
    connection: &Connection,
    session: WireUuid,
) -> Result<std::collections::HashMap<WireUuid, super::identity::KeyPin>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT m.member,p.pin FROM replica_members m JOIN people p ON p.id=m.person_id
         WHERE m.session=?1 AND p.pin IS NOT NULL",
    )?;
    let rows = query
        .query_map([session.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(member, pin)| {
            let member = WireUuid::parse(&member).map_err(|_| {
                WorkbenchError::RecoveryRequired("A replica member has an invalid identity.".into())
            })?;
            Ok((member, parse_person_pin(&pin)?))
        })
        .collect()
}

/// A replica binding's host key pin; an unreadable one needs recovery.
pub(super) fn parse_host_pin(pin: &str) -> Result<super::identity::KeyPin, WorkbenchError> {
    super::identity::KeyPin::parse(pin).map_err(|_| {
        WorkbenchError::RecoveryRequired("A replica binding names an invalid host.".into())
    })
}

/// A recorded person's device key pin; an unreadable one needs recovery.
fn parse_person_pin(pin: &str) -> Result<super::identity::KeyPin, WorkbenchError> {
    super::identity::KeyPin::parse(pin).map_err(|_| {
        WorkbenchError::RecoveryRequired("A recorded person has an invalid device key.".into())
    })
}

/// The guest's own code context for `session` (D16): read from the checkout linked to its
/// specification, opened by its recorded folder identity; `None` without a link. Also returns
/// the replica's specification once the session is registered, and the linked checkout's folder.
fn linked_repository_state(
    core: &CoreState,
    session: WireUuid,
    cancellation: &Cancellation,
) -> Result<(Option<String>, Option<PathBuf>, Option<RepositoryState>), WorkbenchError> {
    let (specification_id, checkout) = {
        let reads = core.reads()?;
        let Some(binding) = binding::by_session(&reads, session)? else {
            return Ok((None, None, None));
        };
        let checkout = binding::linked_checkout(&reads, &binding.specification_id)?;
        (binding.specification_id, checkout)
    };
    let Some(checkout) = checkout else {
        return Ok((Some(specification_id), None, None));
    };
    let folder = PathBuf::from(&checkout.path);
    files::open_root(&folder, Some(&checkout.identity))?;
    let state = code_context::checkout_repository_state(core, &folder, cancellation)?;
    Ok((Some(specification_id), Some(folder), state))
}

/// Starts the thread that keeps this person's code context from the linked checkout in the
/// replica's presence (D16) and counts every present person's HEAD against the host's in that
/// checkout, announcing `ShareChanged` when a distance is newly counted. It reads nothing while
/// the link does not run; a read that fails is reported as no code context and logged once per
/// distinct failure; a count that fails is logged the same way.
pub(super) fn watch_linked_code(
    workbench: &Workbench,
    session: WireUuid,
) -> Result<CodeWatch, WorkbenchError> {
    let core = Arc::downgrade(&workbench.core);
    let mut failure: Option<String> = None;
    let mut count_failure: Option<String> = None;
    CodeWatch::start(move |cancellation| {
        let Some(core) = core.upgrade() else {
            return;
        };
        if !core.replicas().is_running(session) {
            return;
        }
        let (specification_id, folder, state) =
            match linked_repository_state(&core, session, cancellation) {
                Ok(read) => {
                    failure = None;
                    read
                }
                Err(_) if cancellation.is_cancelled() => return,
                Err(error) => {
                    let message = error.to_string();
                    if failure.as_ref() != Some(&message) {
                        crate::diagnostics_log::warning(
                            "replica",
                            format_args!("The linked checkout could not be read: {message}"),
                        );
                        failure = Some(message);
                    }
                    (None, None, None)
                }
            };
        if let (Some(version), Some(specification_id)) = (
            core.replicas().set_presence_repository(session, state),
            specification_id.clone(),
        ) {
            core.changes().publish(crate::ChangeKind::PresenceChanged {
                specification_id,
                version,
            });
        }
        let Some(status) = core.replicas().status(session) else {
            return;
        };
        let (host, people) = status.compared_repositories();
        match status.commits.count(
            core.directory(),
            folder.as_deref(),
            host.as_ref(),
            people.iter().map(Option::as_ref),
            cancellation,
        ) {
            Ok(found) => {
                count_failure = None;
                if let (true, Some(specification_id)) = (found, specification_id) {
                    // Code context is re-read with the sharing (`useCodeContext`).
                    core.changes()
                        .publish(crate::ChangeKind::ShareChanged { specification_id });
                }
            }
            Err(_) if cancellation.is_cancelled() => {}
            Err(error) => {
                let message = error.to_string();
                if count_failure.as_ref() != Some(&message) {
                    crate::diagnostics_log::warning(
                        "replica",
                        format_args!("The commits could not be compared: {message}"),
                    );
                    count_failure = Some(message);
                }
            }
        }
    })
}

fn not_shared() -> WorkbenchError {
    WorkbenchError::Unavailable("This specification is not a joined shared specification.".into())
}

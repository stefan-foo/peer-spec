//! The replica's [`ReplicaSink`]: verified records become local rows in one writer transaction
//! per batch, fetched objects become the replica folder, and the outbox is served and settled.
//!
//! Called by the link's threads only; every method is bounded (one short writer section, or a
//! bounded folder write) and never waits on a peer or on the replica runtime's maps.
use super::binding::{self, Binding, ReplicaState, key};
use super::join::JoinSlot;
use super::runtime::LiveStatus;
use super::{fetch, materialize, outbox};
use crate::collaboration::attachment_notes::{self, AttachmentNote};
use crate::collaboration::design_notes::{self, DesignNote};
use crate::collaboration::identity::KeyPin;
use crate::collaboration::protocol::command::{CommandEnvelope, Receipt};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{
    Actor as RecordActor, ChainError, ChainPosition, EventKind, EventRecord, EventStep,
    KnownEventKind, event_record_digest, verify_next,
};
use crate::collaboration::protocol::presence::is_commit;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::{
    AgentNote, DiscussionCreatedBody, DiscussionRef, DiscussionRenamedBody,
    ExcerptRepliesRecordedBody, GenesisBody, LinkState, LinkTarget, MemberAdmittedBody,
    MemberRevokedBody, MemberRoleChangedBody, MessageCorrectedBody, MessagePostedBody,
    PresenceEntry, ProposalRejectedBody, ReplicaFailure, ReplicaSink, Scope, SideChatLinkedBody,
    SourceRevisionBody, Space,
};
use crate::collaboration::trust::MemberRole;
use crate::conversations::shared::{
    PostedMessage, Replication, SharedConversation, SharedSideChat, apply_shared_excerpt_replies,
    correct_shared_message, insert_shared_conversation, link_shared_side_chat, post_shared_message,
    rename_shared_conversation, set_message_sync, set_shared_resolution,
};
use crate::conversations::{Actor, DiscussionOwner, DiscussionScope, ExcerptReply, MessageSync};
use crate::people::PersonId;
use crate::spec_path::SpecPath;
use crate::{ChangeKind, CoreState, ProjectTrust, WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};

/// The sink of one replica link.
pub(crate) struct Sink {
    pub(super) core: Arc<CoreState>,
    pub(super) target: LinkTarget,
    pub(super) status: Arc<LiveStatus>,
    /// The explicit join that started this link, completed by verified registration or receipt
    /// for its retained replica.
    pub(super) join: Option<Arc<JoinSlot>>,
    /// Serializes folder materialization between the control and object threads.
    pub(super) materializing: Mutex<()>,
}

/// How a local error answers the link: storage faults retry after reconnecting; anything else
/// means the received data is unusable.
pub(super) fn failure(error: WorkbenchError) -> ReplicaFailure {
    match error {
        WorkbenchError::Storage(_)
        | WorkbenchError::Io(_)
        | WorkbenchError::Closed(_)
        | WorkbenchError::RecoveryRequired(_)
        | WorkbenchError::NotAdmitted(_) => ReplicaFailure::Storage,
        _ => ReplicaFailure::Invalid,
    }
}

fn body<T: DeserializeOwned>(record: &EventRecord) -> Result<T, ReplicaFailure> {
    record.body_as().map_err(|_| ReplicaFailure::Invalid)
}

/// What a committed batch must announce after its commit.
#[derive(Default)]
struct Effects {
    changed: Vec<Replication>,
    /// The specification genesis registered.
    registered: Option<String>,
    /// A new record or the exact retained checkpoint was verified in this batch.
    confirmed: bool,
    reopened: bool,
    /// This explicit join received authenticated evidence for its registered replica.
    ready: Option<String>,
    /// Specifications whose proposals the host decided.
    decided: Vec<String>,
    manifest: bool,
    /// Members admitted by the batch, with their device key pins, for presence.
    admitted: Vec<(WireUuid, KeyPin)>,
}

impl Sink {
    fn session(&self) -> WireUuid {
        self.target.session
    }

    /// The replica's specification, once genesis registered it. A session's binding never
    /// changes its specification, so it is read from the binding at most until it is known.
    pub(super) fn specification_id(&self) -> Option<String> {
        let known = &self.status.specification;
        if let Some(specification_id) = known.get() {
            return Some(specification_id.clone());
        }
        let reads = self.core.reads().ok()?;
        let specification_id = binding::by_session(&reads, self.session())
            .ok()
            .flatten()?
            .specification_id;
        Some(known.get_or_init(|| specification_id).clone())
    }

    pub(super) fn announce(&self) {
        if let Some(specification_id) = self.specification_id() {
            self.core
                .changes()
                .publish(ChangeKind::ShareChanged { specification_id });
        }
    }

    /// Announces a presence change of the replica at `version` (`None`: nothing changed).
    /// Presence is announced only once the specification is known, which genesis provides
    /// before anyone can be present.
    fn announce_presence(&self, version: Option<u64>) {
        if let (Some(version), Some(specification_id)) = (version, self.specification_id()) {
            self.core.changes().publish(ChangeKind::PresenceChanged {
                specification_id,
                version,
            });
        }
    }

    fn apply_batch(&self, records: &[EventRecord]) -> Result<Effects, ReplicaFailure> {
        let mut state = self.core.writer().map_err(failure)?;
        let mut effects = Effects::default();
        {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )
            .map_err(|error| failure(error.into()))?;
            let mut binding = binding::by_session(&transaction, self.session()).map_err(failure)?;
            let mut position = match binding.as_ref().and_then(|binding| binding.last) {
                Some((seq, hash)) => ChainPosition {
                    next_seq: seq.0.checked_add(1).ok_or(ReplicaFailure::Invalid)?,
                    prev_hash: hash,
                },
                None => ChainPosition::GENESIS,
            };
            for record in records {
                let bytes = record.encode().map_err(|_| ReplicaFailure::Invalid)?;
                match verify_next(&position, &self.session(), &self.target.epoch, &bytes) {
                    Ok(EventStep::Apply { record, next, .. }) => {
                        let mut applying = Applying {
                            connection: &transaction,
                            store: &state.store,
                            sink: self,
                            effects: &mut effects,
                        };
                        binding = Some(applying.apply(binding.take(), &record)?);
                        position = next;
                        effects.confirmed = true;
                    }
                    // A later kind this build cannot apply: nothing of the batch is kept.
                    Ok(EventStep::Pause { .. }) => return Err(ReplicaFailure::Invalid),
                    Err(ChainError::AlreadyApplied { seq }) => {
                        // Only the last applied record can be compared; identical bytes are a
                        // harmless duplicate.
                        let text =
                            std::str::from_utf8(&bytes).map_err(|_| ReplicaFailure::Invalid)?;
                        if seq.checked_add(1) == Some(position.next_seq) {
                            if event_record_digest(&record.prev_hash, text) != position.prev_hash {
                                return Err(ReplicaFailure::Diverged);
                            }
                            effects.confirmed = true;
                        }
                    }
                    Err(ChainError::PreviousHashMismatch { .. }) => {
                        return Err(ReplicaFailure::Diverged);
                    }
                    Err(_) => return Err(ReplicaFailure::Invalid),
                }
            }
            if binding.is_some() && position != ChainPosition::GENESIS {
                let last_seq = position
                    .next_seq
                    .checked_sub(1)
                    .ok_or(ReplicaFailure::Invalid)?;
                transaction
                    .execute(
                        "UPDATE replica_bindings SET last_seq=?2,last_hash=?3 WHERE session=?1",
                        params![
                            self.session().to_string(),
                            i64::try_from(last_seq).map_err(|_| ReplicaFailure::Invalid)?,
                            position.prev_hash.to_string()
                        ],
                    )
                    .map_err(|error| failure(error.into()))?;
            }
            if effects.confirmed
                && self.join.as_ref().is_some_and(|join| join.receiving())
                && let Some(binding) = &binding
                && binding.state != ReplicaState::Ended
            {
                effects.reopened =
                    crate::projects::reopen_retained_project(&state.store, &binding.project_id)
                        .map_err(failure)?;
                if effects.registered.is_none()
                    && matches!(binding.state, ReplicaState::Paused | ReplicaState::Left)
                {
                    let materialized: bool = transaction
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM replica_files WHERE session=?1)",
                            [self.session().to_string()],
                            |row| row.get(0),
                        )
                        .map_err(|error| failure(error.into()))?;
                    binding::set_state(
                        &transaction,
                        self.session(),
                        if materialized {
                            ReplicaState::Active
                        } else {
                            ReplicaState::Joining
                        },
                    )
                    .map_err(failure)?;
                }
                effects.ready = Some(binding.specification_id.clone());
            }
            transaction
                .commit()
                .map_err(|error| failure(error.into()))?;
        }
        for changed in &effects.changed {
            changed.publish(&state).map_err(failure)?;
        }
        for specification_id in &effects.decided {
            crate::review::publish_host_decision(&state, specification_id).map_err(failure)?;
        }
        if effects.registered.is_some() || effects.reopened {
            state.publish_catalog().map_err(failure)?;
        }
        Ok(effects)
    }
}

/// One record's application inside the batch transaction.
struct Applying<'a> {
    connection: &'a Connection,
    store: &'a crate::storage::Store,
    sink: &'a Sink,
    effects: &'a mut Effects,
}

impl Applying<'_> {
    fn session(&self) -> WireUuid {
        self.sink.session()
    }

    fn apply(
        &mut self,
        binding: Option<Binding>,
        record: &EventRecord,
    ) -> Result<Binding, ReplicaFailure> {
        let EventKind::Known(kind) = &record.kind else {
            return Err(ReplicaFailure::Invalid);
        };
        let kind = *kind;
        let Some(binding) = binding else {
            // The first record of a replica is its genesis, which registers it.
            return match kind {
                KnownEventKind::Genesis => self.genesis(record),
                _ => Err(ReplicaFailure::Invalid),
            };
        };
        let at = record.recorded_at_ms.0;
        match kind {
            KnownEventKind::Genesis => return Err(ReplicaFailure::Invalid),
            KnownEventKind::MemberAdmitted => self.member_admitted(body(record)?)?,
            KnownEventKind::MemberRoleChanged => {
                let changed: MemberRoleChangedBody = body(record)?;
                let role = MemberRole::from_name(&changed.role).ok_or(ReplicaFailure::Invalid)?;
                self.set_member_role(changed.member, role.as_str())?;
            }
            KnownEventKind::MemberRevoked => {
                let revoked: MemberRevokedBody = body(record)?;
                self.set_member_role(revoked.member, "revoked")?;
            }
            KnownEventKind::SessionEnded => {
                binding::set_state(self.connection, self.session(), ReplicaState::Ended)
                    .map_err(failure)?;
            }
            KnownEventKind::DiscussionCreated => {
                self.discussion_created(&binding, body(record)?, at)?
            }
            KnownEventKind::MessagePosted => {
                let person = self.person(&record.actor)?;
                self.message_posted(body(record)?, person, at)?;
            }
            KnownEventKind::MessageCorrected => {
                let corrected: MessageCorrectedBody = body(record)?;
                let person = self.person(&record.actor)?;
                let message = corrected.message.to_string();
                let changed = correct_shared_message(
                    self.connection,
                    &message,
                    i64::from(corrected.version),
                    &corrected.body,
                    &person,
                    at,
                )
                .map_err(failure)?;
                self.effects.changed.push(changed);
                binding::mark_received(
                    self.connection,
                    self.session(),
                    &key::version(&message, i64::from(corrected.version)),
                )
                .map_err(failure)?;
            }
            KnownEventKind::DiscussionRenamed => {
                let renamed: DiscussionRenamedBody = body(record)?;
                let conversation = renamed.conversation.to_string();
                let changed =
                    rename_shared_conversation(self.connection, &conversation, &renamed.title)
                        .map_err(failure)?;
                self.conversation_changed(changed, &conversation)?;
            }
            KnownEventKind::DiscussionResolved | KnownEventKind::DiscussionReopened => {
                let target: DiscussionRef = body(record)?;
                let conversation = target.conversation.to_string();
                let changed = set_shared_resolution(
                    self.connection,
                    &conversation,
                    kind == KnownEventKind::DiscussionResolved,
                    at,
                )
                .map_err(failure)?;
                self.conversation_changed(changed, &conversation)?;
            }
            KnownEventKind::ExcerptRepliesRecorded => self.excerpt_replies(body(record)?)?,
            KnownEventKind::SideChatLinked => {
                let linked: SideChatLinkedBody = body(record)?;
                let conversation = linked.conversation.to_string();
                let changed = link_shared_side_chat(
                    self.connection,
                    &SharedSideChat {
                        conversation_id: conversation.clone(),
                        parent_conversation_id: linked.parent_conversation.to_string(),
                        parent_message_id: linked.parent_message.to_string(),
                        excerpt: linked.excerpt,
                    },
                )
                .map_err(failure)?;
                self.conversation_changed(changed, &conversation)?;
            }
            KnownEventKind::SourceRevisionPublished => self.source_revision(body(record)?)?,
            KnownEventKind::ProposalRejected => {
                let rejected: ProposalRejectedBody = body(record)?;
                self.settle_proposal(&rejected.proposal.to_string(), false, &rejected.reason)?;
            }
            // Not replicated to guests in v1: deletions, review-only proposals of others, run
            // states and published answers (D14; WP-B emits none of them to guests yet).
            KnownEventKind::DiscussionDeleted
            | KnownEventKind::ConversationPublished
            | KnownEventKind::AnswerPublished
            | KnownEventKind::ProposalPublished
            | KnownEventKind::ProposalAccepted
            | KnownEventKind::RunStateChanged => {}
        }
        // Role and state may have changed above.
        binding::by_session(self.connection, self.session())
            .map_err(failure)?
            .ok_or(ReplicaFailure::Storage)
    }

    /// Registers the replica: its app-owned project and specification folder, the host person
    /// and the binding (state `joining` until the first manifest is materialized).
    fn genesis(&mut self, record: &EventRecord) -> Result<Binding, ReplicaFailure> {
        let genesis: GenesisBody = body(record)?;
        let target = &self.sink.target;
        let host = KeyPin::parse(&genesis.host_pin).map_err(|_| ReplicaFailure::Invalid)?;
        if genesis.host_pin != target.host_pin
            || record.actor != RecordActor::Host
            || genesis.project_label.trim().is_empty()
            || genesis.host_label.trim().is_empty()
            || genesis
                .repository_identity
                .as_deref()
                .is_some_and(|identity| !is_commit(identity))
        {
            return Err(ReplicaFailure::Invalid);
        }
        let folder =
            SpecPath::name(&genesis.specification_folder).map_err(|_| ReplicaFailure::Invalid)?;
        let role = MemberRole::from_name(&target.role).ok_or(ReplicaFailure::Invalid)?;
        let root = materialize::replica_root(self.sink.core.directory(), self.session());
        let folder_path = files::os_path(&root, &folder);
        std::fs::create_dir_all(&folder_path).map_err(|_| ReplicaFailure::Storage)?;
        let (root, root_identity) = files::canonical_directory(&root).map_err(failure)?;
        let project_id = crate::projects::register_project(
            self.store,
            &root,
            &root_identity,
            &genesis.project_label,
            ProjectTrust::Trusted,
        )
        .map_err(failure)?;
        // App-owned: discovery has nothing to find in a replica project.
        self.connection
            .execute("UPDATE projects SET roots='[]' WHERE id=?1", [&project_id])
            .map_err(|error| failure(error.into()))?;
        let (folder_path, folder_identity) =
            files::canonical_directory(&folder_path).map_err(failure)?;
        let specification_id = crate::catalog::register_spec(
            self.store,
            &folder_path,
            &folder_identity,
            Some(&project_id),
            folder.as_str(),
        )
        .map_err(failure)?;
        let title = genesis.specification_title.trim();
        if !title.is_empty() {
            self.connection
                .execute(
                    "UPDATE specifications SET title=?2,title_is_manual=1 WHERE id=?1",
                    params![specification_id, title],
                )
                .map_err(|error| failure(error.into()))?;
        }
        crate::people::upsert_remote(self.connection, &host, &genesis.host_label)
            .map_err(failure)?;
        self.connection
            .execute(
                "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state,
                    host_repository)
                 VALUES(?1,?2,?3,?4,?5,?6,'joining',?7)",
                params![
                    specification_id,
                    project_id,
                    self.session().to_string(),
                    serde_json::to_string(target).map_err(|_| ReplicaFailure::Invalid)?,
                    genesis.host_label,
                    role.as_str(),
                    genesis.repository_identity
                ],
            )
            .map_err(|error| failure(error.into()))?;
        self.effects.registered = Some(specification_id);
        binding::by_session(self.connection, self.session())
            .map_err(failure)?
            .ok_or(ReplicaFailure::Storage)
    }

    fn member_admitted(&mut self, admitted: MemberAdmittedBody) -> Result<(), ReplicaFailure> {
        let role = MemberRole::from_name(&admitted.role).ok_or(ReplicaFailure::Invalid)?;
        let person = if admitted.member == self.sink.target.member {
            PersonId::own()
        } else {
            let pin = KeyPin::parse(&admitted.pin).map_err(|_| ReplicaFailure::Invalid)?;
            self.effects.admitted.push((admitted.member, pin));
            crate::people::upsert_remote(self.connection, &pin, &admitted.label).map_err(failure)?
        };
        self.connection
            .execute(
                "INSERT INTO replica_members(session,member,person_id,role) VALUES(?1,?2,?3,?4)
                 ON CONFLICT(session,member) DO UPDATE SET person_id=excluded.person_id,role=excluded.role",
                params![
                    self.session().to_string(),
                    admitted.member.to_string(),
                    person.as_str(),
                    role.as_str()
                ],
            )
            .map_err(|error| failure(error.into()))?;
        self.own_role(admitted.member, role.as_str())
    }

    fn set_member_role(&mut self, member: WireUuid, role: &str) -> Result<(), ReplicaFailure> {
        let updated = self
            .connection
            .execute(
                "UPDATE replica_members SET role=?3 WHERE session=?1 AND member=?2",
                params![self.session().to_string(), member.to_string(), role],
            )
            .map_err(|error| failure(error.into()))?;
        if updated != 1 {
            return Err(ReplicaFailure::Invalid);
        }
        self.own_role(member, role)
    }

    /// The own member's role is also the binding's.
    fn own_role(&mut self, member: WireUuid, role: &str) -> Result<(), ReplicaFailure> {
        if member != self.sink.target.member || role == "revoked" {
            return Ok(());
        }
        self.connection
            .execute(
                "UPDATE replica_bindings SET role=?2 WHERE session=?1",
                params![self.session().to_string(), role],
            )
            .map_err(|error| failure(error.into()))?;
        Ok(())
    }

    /// The person a record's actor names: the host, or an admitted member.
    fn person(&self, actor: &RecordActor) -> Result<PersonId, ReplicaFailure> {
        match actor {
            RecordActor::Host => {
                let host = KeyPin::parse(&self.sink.target.host_pin)
                    .map_err(|_| ReplicaFailure::Invalid)?;
                crate::people::by_pin(self.connection, &host)
                    .map_err(failure)?
                    .ok_or(ReplicaFailure::Invalid)
            }
            RecordActor::Member(member) => self
                .connection
                .query_row(
                    "SELECT person_id FROM replica_members WHERE session=?1 AND member=?2",
                    params![self.session().to_string(), member.to_string()],
                    |row| row.get::<_, PersonId>(0),
                )
                .optional()
                .map_err(|error| failure(error.into()))?
                .ok_or(ReplicaFailure::Invalid),
            RecordActor::External => Err(ReplicaFailure::Invalid),
        }
    }

    fn discussion_created(
        &mut self,
        binding: &Binding,
        created: DiscussionCreatedBody,
        at: u64,
    ) -> Result<(), ReplicaFailure> {
        let conversation = created.conversation.to_string();
        let owner = match created.space {
            Space::Specification => DiscussionOwner::specification(&binding.specification_id),
            Space::Project => DiscussionOwner::project(&binding.project_id),
        };
        if created.space == Space::Project && self.held_by_sibling_replica(&conversation)? {
            // A project discussion of the same host already applied through another of its
            // shared specifications (architecture item 2): shared IDs are the host's, so its
            // messages apply to that copy.
            binding::mark_received(
                self.connection,
                self.session(),
                &key::conversation(&conversation),
            )
            .map_err(failure)?;
            return Ok(());
        }
        let changed = insert_shared_conversation(
            self.connection,
            &SharedConversation {
                id: conversation.clone(),
                owner,
                scope: match created.scope {
                    Scope::Global => DiscussionScope::Global,
                    Scope::Inline => DiscussionScope::Inline,
                },
                title: created.title,
                anchor: created.anchor,
                resolved: created.resolved,
                recorded_at_ms: at,
            },
        )
        .map_err(failure)?;
        binding::mark_received(
            self.connection,
            self.session(),
            &key::conversation(&conversation),
        )
        .map_err(failure)?;
        self.conversation_changed(changed, &conversation)
    }

    fn held_by_sibling_replica(&self, conversation: &str) -> Result<bool, ReplicaFailure> {
        self.connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations c JOIN replica_bindings b ON b.project_id=c.project_id
                 WHERE c.id=?1 AND b.session<>?2 AND json_extract(b.link_target,'$.host_pin')=?3)",
                params![conversation, self.session().to_string(), self.sink.target.host_pin],
                |row| row.get(0),
            )
            .map_err(|error| failure(error.into()))
    }

    fn message_posted(
        &mut self,
        posted: MessagePostedBody,
        person: PersonId,
        at: u64,
    ) -> Result<(), ReplicaFailure> {
        let message = posted.message.to_string();
        let conversation = posted.conversation.to_string();
        let current: Option<MessageSync> = self
            .connection
            .query_row("SELECT sync FROM messages WHERE id=?1", [&message], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|error| failure(error.into()))?;
        let author = match posted.agent {
            Some(agent) => Actor::Provider {
                provider: agent.provider,
                model: agent.model,
            },
            None => Actor::LocalHuman,
        };
        let changed = post_shared_message(
            self.connection,
            &PostedMessage {
                conversation_id: conversation.clone(),
                message_id: message.clone(),
                body: posted.body,
                author,
                person,
                recorded_at_ms: at,
                sync: MessageSync::Committed,
                replies_to: posted.replies_to.map(|replied| replied.to_string()),
            },
        )
        .map_err(failure)?;
        self.effects.changed.push(changed);
        // The host committed one of this person's pending messages.
        if current == Some(MessageSync::Pending) {
            let confirmed = set_message_sync(self.connection, &message, MessageSync::Committed)
                .map_err(failure)?;
            self.effects.changed.push(confirmed);
        }
        binding::mark_received(self.connection, self.session(), &key::message(&message))
            .map_err(failure)?;
        binding::mark_conversation_state(self.connection, self.session(), &conversation)
            .map_err(failure)
    }

    /// Records a shared message's excerpt replies (SPEC-033 REQ-259.1). This person's own message
    /// already holds the ones it was posted with, which stay unchanged: the host's record lists
    /// only those whose source it holds, so it may leave some out.
    fn excerpt_replies(
        &mut self,
        recorded: ExcerptRepliesRecordedBody,
    ) -> Result<(), ReplicaFailure> {
        let message = recorded.message.to_string();
        let own: Option<bool> = self
            .connection
            .query_row(
                "SELECT p.is_self FROM message_versions v JOIN people p ON p.id=v.person_id
                 WHERE v.message_id=?1 AND v.version=1",
                [&message],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| failure(error.into()))?;
        if own == Some(true) {
            return Ok(());
        }
        let replies: Vec<ExcerptReply> = recorded
            .replies
            .into_iter()
            .map(|reply| ExcerptReply {
                source_message_id: reply.source_message.to_string(),
                excerpt: reply.excerpt,
                note: reply.note,
                source_withdrawn: false,
            })
            .collect();
        let first = usize::try_from(recorded.first).map_err(|_| ReplicaFailure::Invalid)?;
        let changed = apply_shared_excerpt_replies(self.connection, &message, first, &replies)
            .map_err(failure)?;
        self.effects.changed.push(changed);
        Ok(())
    }

    fn conversation_changed(
        &mut self,
        changed: Replication,
        conversation: &str,
    ) -> Result<(), ReplicaFailure> {
        self.effects.changed.push(changed);
        binding::mark_conversation_state(self.connection, self.session(), conversation)
            .map_err(failure)
    }

    /// Replaces the current manifest; files follow when every object is stored.
    fn source_revision(&mut self, revision: SourceRevisionBody) -> Result<(), ReplicaFailure> {
        let session = self.session().to_string();
        self.connection
            .execute("DELETE FROM replica_files WHERE session=?1", [&session])
            .map_err(|error| failure(error.into()))?;
        for file in &revision.files {
            let path = SpecPath::parse(&file.relative_path).map_err(|_| ReplicaFailure::Invalid)?;
            if path.as_str() != file.relative_path
                || Sha256Digest::parse(&file.digest)
                    .map(|d| d.to_string())
                    .as_deref()
                    != Ok(file.digest.as_str())
            {
                return Err(ReplicaFailure::Invalid);
            }
            self.connection
                .execute(
                    "INSERT INTO replica_files(session,relative_path,digest,size) VALUES(?1,?2,?3,?4)",
                    params![
                        session,
                        file.relative_path,
                        file.digest,
                        i64::try_from(file.size).map_err(|_| ReplicaFailure::Invalid)?
                    ],
                )
                .map_err(|_| ReplicaFailure::Invalid)?;
        }
        self.effects.manifest = true;
        if let Some(proposal) = revision.proposal {
            self.settle_proposal(&proposal.to_string(), true, "")?;
        }
        Ok(())
    }

    /// Settles one of this replica's own proposals with the host's decision.
    fn settle_proposal(
        &mut self,
        proposal: &str,
        accepted: bool,
        reason: &str,
    ) -> Result<(), ReplicaFailure> {
        let local_key = key::proposal(proposal);
        if !binding::submitted(self.connection, self.session(), &local_key).map_err(failure)? {
            return Ok(());
        }
        if !accepted {
            self.connection
                .execute(
                    "UPDATE replica_sent SET refusal=?3 WHERE session=?1 AND local_key=?2",
                    params![self.session().to_string(), local_key, reason],
                )
                .map_err(|error| failure(error.into()))?;
        }
        if let Some(specification_id) =
            crate::review::settle_host_decision(self.connection, proposal, accepted)
                .map_err(failure)?
        {
            self.effects.decided.push(specification_id);
        }
        Ok(())
    }
}

impl ReplicaSink for Sink {
    fn last_applied(&self) -> Option<(Sequence, Sha256Digest)> {
        let reads = self.core.reads().ok()?;
        binding::by_session(&reads, self.session())
            .ok()
            .flatten()
            .and_then(|binding| binding.last)
    }

    fn apply(&self, records: &[EventRecord]) -> Result<(), ReplicaFailure> {
        let effects = self.apply_batch(records)?;
        self.refresh_shared();
        if let Some(specification_id) = &effects.registered {
            let _known = self.status.specification.set(specification_id.clone());
        }
        if let Some(specification_id) = &effects.ready
            && let Some(join) = &self.join
        {
            join.joined(specification_id.clone());
        }
        self.announce();
        self.announce_presence(self.status.remember_members(effects.admitted));
        if effects.manifest {
            materialize::if_complete(self)?;
        }
        Ok(())
    }

    fn missing_objects(&self) -> Vec<Sha256Digest> {
        let mut missing = materialize::missing(self).unwrap_or_default();
        missing.extend(fetch::missing(self));
        missing.sort_unstable();
        missing.dedup();
        missing
    }

    fn store_object(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> Result<(), ReplicaFailure> {
        // A file of the manifest completes the folder; any other object is an attachment a
        // caller asked for, which only its own record can authorize.
        let manifest = materialize::manifest(self).map_err(failure)?;
        if materialize::is_listed(&manifest, digest) {
            materialize::store(self, &manifest, digest, &bytes)?;
            materialize::if_complete(self)
        } else {
            fetch::store(self, digest, &bytes)
        }
    }

    fn object_unavailable(&self, digest: &Sha256Digest) {
        self.status.attachments.refuse(&digest.to_string());
    }

    fn attachment_notes(&self, notes: &[AttachmentNote]) {
        if let Err(error) = self.apply_attachment_notes(notes) {
            crate::diagnostics_log::warning(
                "replica",
                format_args!(
                    "The host's attachment notes could not be recorded: {}",
                    error.code()
                ),
            );
        }
    }

    fn design_notes(&self, notes: &[DesignNote]) {
        if let Err(error) = self.apply_design_notes(notes) {
            crate::diagnostics_log::warning(
                "replica",
                format_args!(
                    "The host's design notes could not be recorded: {}",
                    error.code()
                ),
            );
        }
    }

    /// Reads the picture from this device's object store; only digests an outgoing command
    /// references are asked for, and the object store holds what this device attached.
    fn upload_bytes(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        let digest = digest.to_string();
        let path = crate::storage::object_path(self.core.directory(), &digest).ok()?;
        let bytes = std::fs::read(path).ok()?;
        (files::digest(&bytes) == digest).then_some(bytes)
    }

    fn outgoing(&self) -> Vec<CommandEnvelope> {
        // The follower submits a discussion before it wakes the link to send it.
        self.refresh_shared();
        match self.core.reads() {
            Ok(reads) => outbox::outgoing(&reads, &self.target).unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    fn receipt(&self, receipt: &Receipt) {
        match outbox::settle_receipt(&self.core, &self.target, receipt) {
            Ok(()) => {
                self.refresh_shared();
                self.announce();
            }
            // The command stays in the outbox; the next connection sends it again and the host
            // answers with its stored receipt.
            Err(error) => crate::diagnostics_log::warning(
                "replica",
                format_args!("A receipt could not be recorded: {error}"),
            ),
        }
    }

    fn resends_exhausted(&self, receipt: &Receipt) {
        match outbox::settle_exhausted_resends(&self.core, &self.target, receipt) {
            Ok(()) => self.announce(),
            // The command stays in the outbox and is sent again on the next connection.
            Err(error) => crate::diagnostics_log::warning(
                "replica",
                format_args!("A command that kept failing could not be settled: {error}"),
            ),
        }
    }

    fn link_state(&self, state: LinkState) {
        if let LinkState::Ended { reason } = &state {
            if matches!(
                reason,
                ErrorCategory::SessionEnded
                    | ErrorCategory::Revoked
                    | ErrorCategory::RoleDenied
                    | ErrorCategory::NotAdmitted
                    | ErrorCategory::HistoryMismatch
            ) {
                match self.end() {
                    Ok(()) => self.status.record_end(),
                    // The entry stays: its link state is then the only record of the end.
                    Err(error) => crate::diagnostics_log::warning(
                        "replica",
                        format_args!("The ended share could not be recorded: {error}"),
                    ),
                }
            }
            if let Some(join) = &self.join {
                join.ended(*reason);
            }
        }
        let ended = matches!(state, LinkState::Ended { .. });
        let presence = self.status.set_link(state);
        self.announce();
        self.announce_presence(presence);
        if ended {
            // The code watch releases the ended entry: this link thread cannot, since stopping
            // the link joins it.
            self.core.replicas().refresh_code(self.session());
        }
    }

    /// Announces only a change of someone else's presence, as `PresenceChanged`: the host's echo
    /// of this person's own update publishes nothing. Reads nothing once the specification is
    /// known.
    fn presence(&self, entries: Vec<PresenceEntry>) {
        self.announce_presence(self.status.set_presence(entries));
    }

    fn agent_notes(&self, notes: &[AgentNote]) {
        if let Err(error) = self.apply_notes(notes) {
            crate::diagnostics_log::warning(
                "replica",
                format_args!(
                    "The host's agent notes could not be recorded: {}",
                    error.code()
                ),
            );
        }
    }
}

impl Sink {
    /// Records the host's notes in one writer transaction: whose agent each message asked and
    /// its owner's outcome. A note on a message this replica does not hold, or naming a person
    /// it does not know, is skipped (a later note or a resume brings it again). The own agent's
    /// outcomes are marked received, so they are never reported back.
    fn apply_notes(&self, notes: &[AgentNote]) -> Result<(), WorkbenchError> {
        use crate::conversations::agent_requests::{mark_request, record_outcome};
        let state = self.core.writer()?;
        let own_pin = self.status.own_pin();
        let mut changed = Vec::new();
        {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let person = |pin: &str| -> Result<Option<PersonId>, WorkbenchError> {
                let Ok(pin) = KeyPin::parse(pin) else {
                    return Ok(None);
                };
                if pin == own_pin {
                    return Ok(Some(PersonId::own()));
                }
                crate::people::by_pin(&transaction, &pin)
            };
            for note in notes {
                let local: Option<(String, String)> = transaction
                    .query_row(
                        "SELECT id,conversation_id FROM messages WHERE id=?1 OR lower(id)=?1 LIMIT 1",
                        [note.message.to_string()],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let Some((message, conversation_id)) = local else {
                    continue;
                };
                let mut touched = false;
                if let Some(addressed) = &note.addressed
                    && let Some(owner) = person(&addressed.agent_owner)?
                {
                    touched |=
                        mark_request(&transaction, &message, addressed.action.into(), &owner)?;
                }
                if let Some(outcome) = &note.outcome
                    && let Some(owner) = person(&outcome.agent_owner)?
                {
                    let outcome = crate::conversations::AgentRequestOutcome::from(outcome.outcome);
                    touched |= record_outcome(&transaction, &message, &owner, outcome)?;
                    if owner == PersonId::own() {
                        binding::mark_received(
                            &transaction,
                            self.session(),
                            &key::outcome(&message, outcome.as_str()),
                        )?;
                    }
                }
                if touched {
                    changed.push(Replication::Applied { conversation_id });
                }
            }
            transaction.commit()?;
        }
        for changed in changed {
            changed.publish(&state)?;
        }
        Ok(())
    }
}

impl Sink {
    /// Records the host's attachment notes in one writer transaction: each note makes the
    /// attachments of a message the replica holds the host's list. A note on a message this
    /// replica does not hold (in its specification) is skipped (the batch that carries it is
    /// followed by its notes).
    fn apply_attachment_notes(&self, notes: &[AttachmentNote]) -> Result<(), WorkbenchError> {
        let state = self.core.writer()?;
        let mut changed: Vec<String> = Vec::new();
        {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let Some(binding) = binding::by_session(&transaction, self.session())? else {
                return Ok(());
            };
            for note in notes {
                if let Some(conversation_id) =
                    attachment_notes::apply_note(&transaction, &binding.specification_id, note)?
                    && !changed.contains(&conversation_id)
                {
                    changed.push(conversation_id);
                }
            }
            transaction.commit()?;
        }
        for conversation_id in changed {
            Replication::Applied { conversation_id }.publish(&state)?;
        }
        Ok(())
    }
}

impl Sink {
    /// Records the host's design notes in one writer transaction: each note makes the design
    /// request of a message the replica holds the host's, with its places on this replica's
    /// specification. A note on a message (or picture attachments) this replica does not hold yet
    /// is skipped; a note the design rules refuse is logged and skipped, so the message stays a
    /// plain message with its attachments.
    fn apply_design_notes(&self, notes: &[DesignNote]) -> Result<(), WorkbenchError> {
        let state = self.core.writer()?;
        let mut changed: Vec<String> = Vec::new();
        {
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let Some(binding) = binding::by_session(&transaction, self.session())? else {
                return Ok(());
            };
            for note in notes {
                transaction.execute_batch("SAVEPOINT design_note")?;
                match design_notes::apply_note(&transaction, &binding.specification_id, note) {
                    Ok(applied) => {
                        transaction.execute_batch("RELEASE design_note")?;
                        if let Some(conversation_id) = applied
                            && !changed.contains(&conversation_id)
                        {
                            changed.push(conversation_id);
                        }
                    }
                    Err(WorkbenchError::InvalidInput(reason)) => {
                        transaction
                            .execute_batch("ROLLBACK TO design_note; RELEASE design_note")?;
                        crate::diagnostics_log::warning(
                            "replica",
                            format_args!("A design note was refused: {reason}"),
                        );
                    }
                    Err(error) => return Err(error),
                }
            }
            transaction.commit()?;
        }
        for conversation_id in changed {
            Replication::Applied { conversation_id }.publish(&state)?;
        }
        Ok(())
    }

    /// Reads the discussions shared in this session into the live status, on the link's
    /// threads after it applied, sent or settled changes, so typing and agent activity are judged
    /// from memory. A failure keeps the previous set and is logged.
    fn refresh_shared(&self) {
        let shared = self
            .core
            .reads()
            .and_then(|reads| super::shared_discussions(&reads, self.session()));
        match shared {
            Ok(shared) => self.status.set_shared_discussions(shared),
            Err(error) => crate::diagnostics_log::warning(
                "replica",
                format_args!("The shared discussions could not be read: {error}"),
            ),
        }
    }

    fn end(&self) -> Result<(), WorkbenchError> {
        let state = self.core.writer()?;
        binding::set_state(&state.store.connection, self.session(), ReplicaState::Ended)
    }
}

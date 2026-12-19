//! The host's [`SessionAuthority`] for one shared specification: roles from its access list,
//! commands executed with the shared discussion functions in one writer transaction together
//! with their records and receipt, committed records, and the objects of disclosed manifests.
//!
//! Role matrix (D11): a Viewer submits nothing; a Commenter creates, posts in (including its own
//! agents' answers, D13), renames, resolves and reopens disclosed discussions and corrects its own
//! messages; an Editor also publishes agent edits. Every other command kind is host-only and
//! refused with `RoleDenied`. A design request (`design`) is a message: who may post may send one
//! (SPEC-024 D19).
//!
//! A guest's design pictures arrive on its object path just before the command that references
//! them ([`SessionAuthority::upload`]). The host holds at most [`MAX_HELD_UPLOADS`] checked
//! pictures of each member in memory, none written to disk; the next command that references
//! them uses them up (installing the ones a design request records), and a new connection group
//! of the member forgets the rest. It refuses, with `ObjectUnavailable`, a command whose picture
//! that member does not hold, and with `IntegrityFailed` one whose attachment does not describe
//! the uploaded bytes. A replayed message (same identity, author and body) is accepted only with
//! the same design request and attachments; otherwise it is refused with `OperationConflict`.
//!
//! A message's excerpt replies (SPEC-033) must quote messages this session disclosed in the same
//! discussion; they are recorded with the message and announced right after its `MessagePosted`
//! in the same batch (`ExcerptRepliesRecorded`). A guest's side chat names a disclosed parent
//! message and is linked in the batch of its first message (`SideChatLinked`). A replay must
//! carry the same excerpt replies and link, or is refused with `OperationConflict`.
//!
//! An Editor's agent edit (`PublishProposal`, D12) becomes a `PeerPublication` proposal of the
//! review module. With automatic application it is applied through the journalled source
//! writer between two writer transactions (the proposal, then the answer with its records);
//! otherwise it waits in the host's review list, and the share runtime announces the host's later
//! decision ([`disclosure::disclose_decisions`]).
//!
//! Deduplication: a receipt is stored under (session, member, op) with the command's
//! [`command_input_digest`]. An identical retry returns the stored receipt; a changed input under
//! the same operation fails with `OperationConflict` and stores nothing. Terminal refusals are
//! stored like successes; a storage failure is not, so the guest may retry it.
//!
//! Lock order: the share's agent-edit lock (held without the writer across one edit), then the
//! writer, then the session view, then the access list. `role`, `events_after` and
//! `object` never take the writer.
use super::ShareScope;
use super::disclosure::{self, local_conversation, local_message};
use super::log::{LogWriter, SessionView, records_after};
use super::role_from_stored;
use crate::collaboration::attachment_notes::{self, AttachmentNote};
use crate::collaboration::design_notes::{self, DesignNote, DesignPost};
use crate::collaboration::host::CommitNotifier;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::protocol::command::{
    CommandEnvelope, CommandKind, Receipt, ReceiptState, command_input_digest,
};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{Actor, EventKind, EventRecord, KnownEventKind};
use crate::collaboration::protocol::replication::UploadOutcome;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::{
    AgentNote, AgentNotes, CorrectMessageInput, CreateDiscussionInput, DiscussionCreatedBody,
    DiscussionRef, DiscussionRenamedBody, MemberAdmittedBody, MemberIdentity, MessageCorrectedBody,
    MessagePostedBody, PROPOSAL_APPLIED, PROPOSAL_AWAITING_REVIEW, PROPOSAL_OUTCOME,
    PostMessageInput, ProposalPublishedBody, ProposalRejectedBody, PublishProposalInput,
    RenameDiscussionInput, ReportAgentOutcomeInput, Scope, SessionAuthority, SideChatLinkedBody,
    Space, WireAddressed, WireExcerptReply, WireOutcome, WireSideChat, excerpt_reply_records,
};
use crate::collaboration::trust::MemberRole;
use crate::conversations::agent_requests;
use crate::conversations::shared::{
    PostedMessage, Replication, SharedConversation, SharedSideChat, correct_shared_message,
    insert_shared_conversation, link_shared_side_chat, post_shared_message,
    record_shared_excerpt_replies, rename_shared_conversation, set_shared_resolution,
};
use crate::conversations::{
    Actor as Author, DiscussionOwner, DiscussionScope, ExcerptReply, MessageSync,
};
use crate::execution::recover_lock as lock;
use crate::people::PersonId;
use crate::review::{
    AutomaticApplication, PeerPreparation, PeerPublication, ProposalStatus, ProposalSummary,
};
use crate::{ChangeKind, CoreState, WorkbenchError, files};
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// Most checked design pictures the host holds for one member's next command: one request's
/// pictures, so at most this many times [`crate::collaboration::protocol::replication::MAX_UPLOAD_BYTES`]
/// of memory per member. A further upload is answered `Busy` and nothing is held.
pub(super) const MAX_HELD_UPLOADS: usize = crate::design::requests::MAXIMUM_PICTURES;

/// A checked design picture a member uploaded that no command has used yet.
struct HeldUpload {
    digest: Sha256Digest,
    bytes: Vec<u8>,
}

/// A person's access to the shared specification (`share_access`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Access {
    pub label: String,
    pub role: MemberRole,
}

/// A command refused with `category`. `stored` refusals are terminal and recorded as the
/// operation's receipt. A transient refusal ([`ErrorCategory::is_transient`]) is never stored, so
/// the guest's retry of the same operation runs again; a changed input under a stored operation
/// (`OperationConflict`) is definitive but stores nothing either.
#[derive(Debug)]
struct Refusal {
    category: ErrorCategory,
    stored: bool,
}

impl Refusal {
    fn terminal(category: ErrorCategory) -> Self {
        debug_assert!(
            !category.is_transient(),
            "a transient refusal is never stored"
        );
        Self {
            category,
            stored: true,
        }
    }

    fn transient(category: ErrorCategory) -> Self {
        debug_assert!(category.is_transient());
        Self {
            category,
            stored: false,
        }
    }
}

impl From<WorkbenchError> for Refusal {
    fn from(error: WorkbenchError) -> Self {
        match error {
            WorkbenchError::Conflict(_) => Self::terminal(ErrorCategory::OperationConflict),
            WorkbenchError::InvalidInput(_)
            | WorkbenchError::InvalidEncoding(_)
            | WorkbenchError::NotFound(_)
            | WorkbenchError::Unavailable(_) => Self::terminal(ErrorCategory::InvalidFrame),
            WorkbenchError::Limit(_) => Self::terminal(ErrorCategory::LimitExceeded),
            WorkbenchError::RecoveryRequired(_) => Self::transient(ErrorCategory::RecoveryRequired),
            _ => Self::transient(ErrorCategory::StorageUnavailable),
        }
    }
}

/// The domain side of one hosted session (see the module documentation).
pub(super) struct ShareAuthority {
    core: Weak<CoreState>,
    /// This device's key pin: the owner named for the host's own agent in notes.
    host_pin: KeyPin,
    objects_directory: PathBuf,
    pub(super) scope: ShareScope,
    pub(super) session: WireUuid,
    pub(super) epoch: WireUuid,
    view: Mutex<SessionView>,
    access: Mutex<HashMap<KeyPin, Access>>,
    auto_apply: AtomicBool,
    notifier: Mutex<Option<CommitNotifier>>,
    /// Serializes this share's Editor agent edits (D12), from the base check to the answer.
    edits: Mutex<()>,
    /// The checked design pictures each member uploaded that no command used yet, at most
    /// [`MAX_HELD_UPLOADS`] per member. Memory only: forgotten when the member attaches a new
    /// connection group, and after a restart.
    uploads: Mutex<HashMap<WireUuid, Vec<HeldUpload>>>,
}

/// How far the publication transaction of an agent edit answered it.
enum Publication {
    /// Answered (a stored receipt, a refusal, or an edit waiting for the host's review).
    Answered(Receipt),
    /// Recorded for automatic application, or already decided: answer with its application.
    Apply(WireUuid),
}

impl ShareAuthority {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        core: &Arc<CoreState>,
        host_pin: KeyPin,
        scope: ShareScope,
        session: WireUuid,
        epoch: WireUuid,
        view: SessionView,
        access: HashMap<KeyPin, Access>,
        auto_apply: bool,
    ) -> Self {
        Self {
            core: Arc::downgrade(core),
            host_pin,
            objects_directory: core.directory().to_owned(),
            scope,
            session,
            epoch,
            view: Mutex::new(view),
            access: Mutex::new(access),
            auto_apply: AtomicBool::new(auto_apply),
            notifier: Mutex::new(None),
            edits: Mutex::new(()),
            uploads: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn set_notifier(&self, notifier: CommitNotifier) {
        *lock(&self.notifier) = Some(notifier);
    }

    pub(super) fn set_auto_apply(&self, auto_apply: bool) {
        self.auto_apply.store(auto_apply, Ordering::SeqCst);
    }

    /// Serializes a share transition against an Editor publication's source operation. Release
    /// this guard before waiting for a host worker or shutting down its listeners.
    pub(super) fn block_publications(&self) -> MutexGuard<'_, ()> {
        lock(&self.edits)
    }

    /// Replaces one person's cached access (`None` removes it). Callers change the cache before
    /// a transport decision that depends on it and keep it equal to `share_access`.
    pub(super) fn set_access(&self, pin: KeyPin, access: Option<Access>) {
        let mut cached = lock(&self.access);
        match access {
            Some(access) => cached.insert(pin, access),
            None => cached.remove(&pin),
        };
    }

    /// Whether the session discloses the discussion `conversation` now (and it is not deleted),
    /// read from the committed view without copying it.
    pub(super) fn discloses(&self, conversation: WireUuid) -> bool {
        lock(&self.view)
            .conversations
            .get(&conversation)
            .is_some_and(|viewed| !viewed.deleted)
    }

    /// A copy of the committed session view.
    pub(super) fn view(&self) -> SessionView {
        lock(&self.view).clone()
    }

    /// Wakes the members' control writers to pull new records.
    pub(super) fn notify(&self) {
        if let Some(notifier) = lock(&self.notifier).as_ref() {
            notifier.notify_committed();
        }
    }

    /// Runs `work` in one immediate writer transaction with a [`LogWriter`] over the session
    /// view. After the commit it installs the advanced view, publishes the applied discussion
    /// changes (and `ShareChanged` when `share_changed`), and, once the writer is released,
    /// wakes delivery if records were appended. Returns `work`'s value and the last sequence.
    pub(super) fn transact<T, E: From<WorkbenchError>>(
        &self,
        core: &CoreState,
        share_changed: bool,
        work: impl FnOnce(&mut LogWriter<'_>, &mut Vec<Replication>) -> Result<T, E>,
    ) -> Result<(T, Option<Sequence>), E> {
        self.transact_then(core, share_changed, work, |value| value)
    }

    /// Like [`Self::transact`], with an infallible action immediately after the commit and
    /// before any writer lock is released. Admission uses it to expose a prepared member only
    /// after its access, trust and log entries are durable.
    pub(super) fn transact_then<T, U, E: From<WorkbenchError>>(
        &self,
        core: &CoreState,
        share_changed: bool,
        work: impl FnOnce(&mut LogWriter<'_>, &mut Vec<Replication>) -> Result<T, E>,
        committed: impl FnOnce(T) -> U,
    ) -> Result<(U, Option<Sequence>), E> {
        let (value, last, appended) = {
            let state = core.writer()?;
            let transaction = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )
            .map_err(WorkbenchError::from)?;
            let mut view = lock(&self.view);
            let mut log = LogWriter::new(
                &transaction,
                self.session,
                self.epoch,
                view.clone(),
                wall_clock_ms(),
            );
            let mut replications = Vec::new();
            let value = work(&mut log, &mut replications)?;
            let appended = log.appended();
            let advanced = log.into_view();
            transaction.commit().map_err(WorkbenchError::from)?;
            let last = advanced.last_sequence();
            *view = advanced;
            drop(view);
            let value = committed(value);
            for replication in &replications {
                replication.publish(&state)?;
            }
            if share_changed {
                state.publish(ChangeKind::ShareChanged {
                    specification_id: self.scope.specification_id.clone(),
                })?;
            }
            (value, last, appended)
        };
        if appended > 0 {
            self.notify();
        }
        Ok((value, last))
    }

    fn run_command(
        &self,
        core: &CoreState,
        member: &MemberIdentity,
        command: &CommandEnvelope,
        digest: &str,
    ) -> Result<Receipt, Refusal> {
        if command.kind == CommandKind::PublishProposal {
            return self.publish_proposal(core, member, command, digest);
        }
        let (receipt, _) = self.transact::<_, Refusal>(core, false, |log, replications| {
            let connection = log.connection();
            if let Some(receipt) = self.stored_receipt(log, member, command, digest)? {
                return Ok(receipt);
            }
            self.admit(log, member, command.kind)?;
            let person = crate::people::upsert_remote(connection, &member.pin, &member.label)?;
            let result = self.execute(log, replications, member, &person, command)?;
            let receipt = Receipt {
                op: command.op,
                state: ReceiptState::Committed,
                through_seq: log.view().last_sequence(),
                result,
                failure: None,
            };
            store_receipt(
                connection,
                self.session,
                member.member,
                command.op,
                digest,
                &receipt,
            )?;
            Ok(receipt)
        })?;
        if command.kind == CommandKind::ReportAgentOutcome
            && receipt.state == ReceiptState::Committed
            && let Some(message) = command
                .input
                .get("message")
                .and_then(Value::as_str)
                .and_then(|message| WireUuid::parse(message).ok())
        {
            self.announce_notes(core, message);
        }
        Ok(receipt)
    }

    /// Queues the current note on `message` for every member that negotiated `agent-requests`,
    /// after its outcome changed; the session must disclose the message. Best effort: a member
    /// that misses it gets the outcome when it resumes ([`SessionAuthority::agent_outcomes`]).
    pub(super) fn announce_notes(&self, core: &CoreState, message: WireUuid) {
        if !lock(&self.view).messages.contains_key(&message) {
            return;
        }
        let notes = core
            .reads()
            .and_then(|reads| notes_for(&reads, &self.host_pin, &[message]));
        match notes {
            Ok(notes) if !notes.is_empty() => {
                if let Some(notifier) = lock(&self.notifier).as_ref() {
                    notifier.queue_agent_notes(&AgentNotes { notes });
                }
            }
            Ok(_) => {}
            Err(error) => crate::diagnostics_log::warning(
                "lan.share",
                format_args!("An agent outcome could not be sent: {}", error.code()),
            ),
        }
    }

    /// Executes a discussion command and appends the records the session does not hold yet.
    fn execute(
        &self,
        log: &mut LogWriter<'_>,
        replications: &mut Vec<Replication>,
        member: &MemberIdentity,
        person: &PersonId,
        command: &CommandEnvelope,
    ) -> Result<Option<Map<String, Value>>, Refusal> {
        let connection = log.connection();
        let actor = Actor::Member(member.member);
        let now = log.recorded_at_ms();
        match command.kind {
            CommandKind::CreateDiscussion => {
                let input: CreateDiscussionInput = input(command)?;
                let owner = match input.space {
                    Space::Specification => {
                        DiscussionOwner::specification(&self.scope.specification_id)
                    }
                    Space::Project => DiscussionOwner::project(
                        self.scope
                            .project_id
                            .as_deref()
                            .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?,
                    ),
                };
                let id = input.conversation.to_string();
                replications.push(insert_shared_conversation(
                    connection,
                    &SharedConversation {
                        id: id.clone(),
                        owner,
                        scope: match input.scope {
                            Scope::Global => DiscussionScope::Global,
                            Scope::Inline => DiscussionScope::Inline,
                        },
                        title: input.title.clone(),
                        anchor: input.anchor.clone(),
                        resolved: false,
                        recorded_at_ms: now,
                    },
                )?);
                if !log.view().conversations.contains_key(&input.conversation) {
                    log.push(
                        KnownEventKind::DiscussionCreated,
                        actor,
                        &DiscussionCreatedBody {
                            conversation: input.conversation,
                            space: input.space,
                            scope: input.scope,
                            title: input.title,
                            anchor: input.anchor,
                            resolved: false,
                        },
                    )?;
                }
                self.post(
                    log,
                    replications,
                    member.member,
                    person,
                    PostMessageInput {
                        conversation: input.conversation,
                        message: input.message,
                        body: input.body,
                        agent: None,
                        addressed: input.addressed,
                        replies_to: None,
                        design: input.design,
                        // A new discussion's first message has nothing of it to quote.
                        excerpt_replies: Vec::new(),
                    },
                )?;
                if let Some(side_chat) = input.side_chat {
                    self.link_side_chat(log, replications, actor, input.conversation, side_chat)?;
                }
            }
            CommandKind::PostMessage => {
                let input: PostMessageInput = input(command)?;
                self.post(log, replications, member.member, person, input)?;
            }
            CommandKind::ReportAgentOutcome => {
                let input: ReportAgentOutcomeInput = input(command)?;
                if !log.view().messages.contains_key(&input.message) {
                    return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
                }
                let local = local_message(connection, input.message)?
                    .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
                let outcome = agent_requests::AgentRequestOutcome::from(input.outcome);
                if !agent_requests::may_record_outcome(connection, &local, person, outcome)? {
                    return Err(Refusal::terminal(ErrorCategory::RoleDenied));
                }
                if agent_requests::record_outcome(connection, &local, person, outcome)? {
                    let conversation_id: String = connection
                        .query_row(
                            "SELECT conversation_id FROM messages WHERE id=?1",
                            [&local],
                            |row| row.get(0),
                        )
                        .map_err(WorkbenchError::from)?;
                    replications.push(Replication::Applied { conversation_id });
                }
            }
            CommandKind::CorrectOwnMessage => {
                let input: CorrectMessageInput = input(command)?;
                if !log.view().messages.contains_key(&input.message) {
                    return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
                }
                let local = local_message(connection, input.message)?
                    .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
                let current: i64 = connection
                    .query_row(
                        "SELECT version FROM messages WHERE id=?1",
                        [&local],
                        |row| row.get(0),
                    )
                    .map_err(WorkbenchError::from)?;
                let version = current + 1;
                replications.push(correct_shared_message(
                    connection,
                    &local,
                    version,
                    &input.body,
                    person,
                    now,
                )?);
                log.push(
                    KnownEventKind::MessageCorrected,
                    actor,
                    &MessageCorrectedBody {
                        message: input.message,
                        version: u32::try_from(version)
                            .map_err(|_| Refusal::terminal(ErrorCategory::LimitExceeded))?,
                        body: input.body,
                    },
                )?;
            }
            CommandKind::RenameDiscussion => {
                let input: RenameDiscussionInput = input(command)?;
                let local = self.disclosed_conversation(log, input.conversation)?;
                replications.push(rename_shared_conversation(
                    connection,
                    &local,
                    &input.title,
                )?);
                if log.view().conversations[&input.conversation]
                    .title
                    .as_deref()
                    != Some(&input.title)
                {
                    log.push(
                        KnownEventKind::DiscussionRenamed,
                        actor,
                        &DiscussionRenamedBody {
                            conversation: input.conversation,
                            title: input.title,
                        },
                    )?;
                }
            }
            CommandKind::ResolveDiscussion | CommandKind::ReopenDiscussion => {
                let input: DiscussionRef = input(command)?;
                let resolved = command.kind == CommandKind::ResolveDiscussion;
                let local = self.disclosed_conversation(log, input.conversation)?;
                replications.push(set_shared_resolution(connection, &local, resolved, now)?);
                if log.view().conversations[&input.conversation].resolved != resolved {
                    let kind = if resolved {
                        KnownEventKind::DiscussionResolved
                    } else {
                        KnownEventKind::DiscussionReopened
                    };
                    log.push(kind, actor, &input)?;
                }
            }
            _ => return Err(Refusal::terminal(ErrorCategory::RoleDenied)),
        }
        Ok(None)
    }

    /// Posts a person's message or their own agent's answer in a disclosed discussion, with the
    /// design request a person's message carries.
    fn post(
        &self,
        log: &mut LogWriter<'_>,
        replications: &mut Vec<Replication>,
        member: WireUuid,
        person: &PersonId,
        input: PostMessageInput,
    ) -> Result<(), Refusal> {
        let actor = Actor::Member(member);
        let local = self.disclosed_conversation(log, input.conversation)?;
        // A message for an agent names its owner by pin; another person's agent must be
        // introduced in the discussion first (SPEC-018 REQ-115.1).
        let addressed = match &input.addressed {
            None => None,
            Some(_) if input.agent.is_some() => {
                return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
            }
            Some(addressed) => {
                let pin = KeyPin::parse(&addressed.agent_owner)
                    .map_err(|_| Refusal::terminal(ErrorCategory::InvalidFrame))?;
                let owner = if pin == self.host_pin {
                    PersonId::own()
                } else {
                    crate::people::by_pin(log.connection(), &pin)?
                        .ok_or(Refusal::terminal(ErrorCategory::AgentNotIntroduced))?
                };
                if owner != *person
                    && !agent_requests::is_introduced(log.connection(), &local, &owner)?
                {
                    return Err(Refusal::terminal(ErrorCategory::AgentNotIntroduced));
                }
                Some((addressed.action.into(), owner))
            }
        };
        // Only an agent's answer replies to a message (SPEC-020 D11); only a person's message
        // carries a design request.
        if (input.replies_to.is_some() && input.agent.is_none())
            || (input.design.is_some() && input.agent.is_some())
        {
            return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
        }
        let author = match &input.agent {
            None => Author::LocalHuman,
            Some(agent) => Author::Provider {
                provider: agent.provider.clone(),
                model: agent.model.clone(),
            },
        };
        let posted = post_shared_message(
            log.connection(),
            &PostedMessage {
                conversation_id: local,
                message_id: input.message.to_string(),
                body: input.body.clone(),
                author,
                person: person.clone(),
                recorded_at_ms: log.recorded_at_ms(),
                sync: MessageSync::Committed,
                replies_to: input.replies_to.map(|replied| replied.to_string()),
            },
        )?;
        // A replay of a recorded message (same identity, author and body) must also carry the
        // same design request; it never replaces the recorded one.
        let replayed = matches!(posted, Replication::Unchanged);
        if replayed
            && design_notes::post_of(log.connection(), &input.message.to_string())? != input.design
        {
            return Err(Refusal::terminal(ErrorCategory::OperationConflict));
        }
        replications.push(posted);
        let message_id = input.message.to_string();
        // A replay carries the excerpt replies recorded with the message, and adds none.
        let replies = self.received_replies(log, &input.excerpt_replies)?;
        replications.push(record_shared_excerpt_replies(
            log.connection(),
            &message_id,
            &replies,
            replayed,
        )?);
        if let Some((action, owner)) = addressed {
            agent_requests::mark_request(
                log.connection(),
                &input.message.to_string(),
                action,
                &owner,
            )?;
        }
        if let Some(design) = &input.design
            && !replayed
        {
            self.record_design(log.connection(), member, &input.message.to_string(), design)?;
        }
        if !log.view().messages.contains_key(&input.message) {
            log.push(
                KnownEventKind::MessagePosted,
                actor,
                &MessagePostedBody {
                    conversation: input.conversation,
                    message: input.message,
                    body: input.body,
                    agent: input.agent,
                    replies_to: input.replies_to,
                },
            )?;
            for record in excerpt_reply_records(input.message, input.excerpt_replies) {
                log.push(KnownEventKind::ExcerptRepliesRecorded, actor, &record)?;
            }
        }
        Ok(())
    }

    /// A guest's excerpt replies as the host stores them: each source must be a message this
    /// session disclosed (one the member may read, REQ-252.2); its discussion is checked when they
    /// are recorded. Refuses with `InvalidFrame` otherwise.
    fn received_replies(
        &self,
        log: &LogWriter<'_>,
        replies: &[WireExcerptReply],
    ) -> Result<Vec<ExcerptReply>, Refusal> {
        replies
            .iter()
            .map(|reply| {
                if !log.view().messages.contains_key(&reply.source_message) {
                    return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
                }
                let source = local_message(log.connection(), reply.source_message)?
                    .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
                Ok(ExcerptReply {
                    source_message_id: source,
                    excerpt: reply.excerpt.clone(),
                    note: reply.note.clone(),
                    source_withdrawn: false,
                })
            })
            .collect()
    }

    /// Links a guest's new discussion `conversation` as a side chat of a disclosed message of a
    /// disclosed discussion (SPEC-033 REQ-259.3) and announces the link once.
    fn link_side_chat(
        &self,
        log: &mut LogWriter<'_>,
        replications: &mut Vec<Replication>,
        actor: Actor,
        conversation: WireUuid,
        side_chat: WireSideChat,
    ) -> Result<(), Refusal> {
        let parent = self.disclosed_conversation(log, side_chat.parent_conversation)?;
        if !log.view().messages.contains_key(&side_chat.parent_message) {
            return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
        }
        let parent_message = local_message(log.connection(), side_chat.parent_message)?
            .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
        let local = local_conversation(log.connection(), conversation)?
            .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
        replications.push(link_shared_side_chat(
            log.connection(),
            &SharedSideChat {
                conversation_id: local,
                parent_conversation_id: parent,
                parent_message_id: parent_message,
                excerpt: side_chat.excerpt.clone(),
            },
        )?);
        if !log.view().side_chats.contains(&conversation) {
            log.push(
                KnownEventKind::SideChatLinked,
                actor,
                &SideChatLinkedBody {
                    conversation,
                    parent_conversation: side_chat.parent_conversation,
                    parent_message: side_chat.parent_message,
                    excerpt: side_chat.excerpt,
                },
            )?;
        }
        Ok(())
    }

    /// Records a guest's design request with its message `message_id`, inside the command's
    /// transaction: at most a request's pictures, each one `member` holds uploaded
    /// ([`SessionAuthority::upload`]) and whose attachment describes those bytes as the design
    /// module checks a picture; the pictures are installed in the object store, then become the
    /// message's attachments (with the guest's record identities, so its own list stays as it
    /// is) and the request its rows. An installed picture of a transaction that does not commit
    /// is left to storage maintenance.
    fn record_design(
        &self,
        connection: &rusqlite::Connection,
        member: WireUuid,
        message_id: &str,
        design: &DesignPost,
    ) -> Result<(), Refusal> {
        if !design.valid() {
            return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
        }
        if design.request.pictures.len() > crate::design::requests::MAXIMUM_PICTURES {
            return Err(Refusal::terminal(ErrorCategory::LimitExceeded));
        }
        let core = self
            .core
            .upgrade()
            .ok_or(Refusal::transient(ErrorCategory::StorageUnavailable))?;
        let mut records = Vec::with_capacity(design.attachments.len());
        for (number, attachment) in (1..).zip(&design.attachments) {
            let bytes = lock(&self.uploads)
                .get(&member)
                .and_then(|held| held.iter().find(|held| held.digest == attachment.digest))
                .map(|held| held.bytes.clone())
                .ok_or(Refusal::terminal(ErrorCategory::ObjectUnavailable))?;
            let candidate =
                crate::design::requests::inspect_picture(number, &attachment.name, &bytes)
                    .map_err(|_| Refusal::terminal(ErrorCategory::IntegrityFailed))?;
            let described = candidate.media_type == attachment.media_type
                && candidate.bytes == attachment.bytes
                && candidate.size == attachment.width.zip(attachment.height);
            if !described {
                return Err(Refusal::terminal(ErrorCategory::IntegrityFailed));
            }
            core.objects()
                .install(&attachment.digest.to_string(), &bytes)?;
            // The name is the host's own (`screen-N.png`/`.jpg`), never the guest's: Open hands
            // the file to the operating system, which chooses a program by its extension.
            let mut record = attachment.clone().into_record();
            record.name = candidate.name;
            records.push(record);
        }
        crate::attachments::replace_message(connection, message_id, &records)?;
        design_notes::record(
            connection,
            message_id,
            &self.scope.specification_id,
            &design.request,
        )?;
        Ok(())
    }

    /// The stored identity of a discussion this session disclosed and that is not deleted.
    fn disclosed_conversation(
        &self,
        log: &LogWriter<'_>,
        conversation: WireUuid,
    ) -> Result<String, Refusal> {
        let disclosed = log
            .view()
            .conversations
            .get(&conversation)
            .is_some_and(|viewed| !viewed.deleted);
        if !disclosed {
            return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
        }
        local_conversation(log.connection(), conversation)?
            .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))
    }

    /// The receipt stored for an identical earlier submission of `command`, if any; a changed
    /// input under the same operation is refused with `OperationConflict` and stores nothing.
    fn stored_receipt(
        &self,
        log: &LogWriter<'_>,
        member: &MemberIdentity,
        command: &CommandEnvelope,
        digest: &str,
    ) -> Result<Option<Receipt>, Refusal> {
        let stored: Option<(String, String)> = log
            .connection()
            .query_row(
                "SELECT input_digest,receipt FROM share_receipts
                 WHERE session=?1 AND member=?2 AND op=?3",
                params![
                    self.session.to_string(),
                    member.member.to_string(),
                    command.op.to_string()
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(WorkbenchError::from)?;
        let Some((stored_digest, receipt)) = stored else {
            return Ok(None);
        };
        if stored_digest != digest {
            return Err(Refusal {
                category: ErrorCategory::OperationConflict,
                stored: false,
            });
        }
        serde_json::from_str::<Receipt>(&receipt)
            .map(Some)
            .map_err(|_| Refusal::terminal(ErrorCategory::ReceiptUnavailable))
    }

    /// Checks the persisted role inside the command's writer transaction, then records the
    /// member in the session. A role captured before revocation may not authorize later work.
    fn admit(
        &self,
        log: &mut LogWriter<'_>,
        member: &MemberIdentity,
        kind: CommandKind,
    ) -> Result<(), Refusal> {
        self.require_active(log.connection())?;
        let required = required_role(kind).ok_or(Refusal::terminal(ErrorCategory::RoleDenied))?;
        let stored: Option<String> = log
            .connection()
            .query_row(
                "SELECT role FROM share_access WHERE specification_id=?1 AND pin=?2",
                params![self.scope.specification_id, member.pin.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(WorkbenchError::from)?;
        let role = stored
            .as_deref()
            .and_then(role_from_stored)
            .ok_or(Refusal::terminal(ErrorCategory::RoleDenied))?;
        if role < required {
            return Err(Refusal::terminal(ErrorCategory::RoleDenied));
        }
        ensure_member(log, member.member, &member.pin, &member.label, role)?;
        Ok(())
    }

    /// A queued command can reach the writer after Stop or a replacement session. Check the
    /// durable session identity in the same transaction as its mutation.
    fn require_active(&self, connection: &rusqlite::Connection) -> Result<(), Refusal> {
        let active: Option<i64> = connection
            .query_row(
                "SELECT 1 FROM shares WHERE specification_id=?1 AND session=?2 AND epoch=?3
                 AND state='active'",
                params![
                    self.scope.specification_id,
                    self.session.to_string(),
                    self.epoch.to_string()
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(WorkbenchError::from)?;
        active.ok_or(Refusal::terminal(ErrorCategory::RoleDenied))?;
        Ok(())
    }

    /// `PublishProposal` (D12): an Editor's agent edit becomes a `PeerPublication` proposal of
    /// the host's specification, attributed to the authenticated member and the agent it names.
    ///
    /// A new edit is checked against the current files outside the writer (an edit whose base
    /// differs from a current file is refused `StaleReview` and records nothing). With
    /// "Apply agent edits automatically" off, the proposal, its `ProposalPublished` record and the
    /// `awaiting_review` receipt commit together and the edit waits in the host's review list.
    /// With it on, the proposal commits first, the journalled source writer applies it
    /// ([`Self::apply_publication`]) and the answer commits afterwards. A retry of an operation
    /// that recorded its proposal and stopped before its receipt continues from the proposal.
    ///
    /// Agent edits of one share run one at a time, so the base check of a later edit sees every
    /// earlier edit's files: two edits of different files both apply, and of two edits from the
    /// same base the later one is out of date.
    fn publish_proposal(
        &self,
        core: &CoreState,
        member: &MemberIdentity,
        command: &CommandEnvelope,
        digest: &str,
    ) -> Result<Receipt, Refusal> {
        let _serial = lock(&self.edits);
        let parsed: Result<PublishProposalInput, Refusal> = input(command);
        // Raised only for an edit not recorded yet, after deduplication: an applied edit's base
        // is no longer current, and its retry must still find its receipt.
        let prepared = match &parsed {
            Ok(input) if member.role >= MemberRole::Editor => {
                Some(prepare_edit(core, &self.scope.specification_id, input))
            }
            _ => None,
        };
        let auto_apply = self.auto_apply.load(Ordering::SeqCst);
        let (step, _) = self.transact::<_, Refusal>(core, false, |log, _| {
            if let Some(receipt) = self.stored_receipt(log, member, command, digest)? {
                return Ok(Publication::Answered(receipt));
            }
            self.admit(log, member, command.kind)?;
            let input = parsed?;
            let connection = log.connection();
            let proposal = input.proposal.to_string();
            let undecided = match crate::review::find_proposal(connection, &proposal)? {
                Some(summary) => {
                    let own = summary.origin.publication().is_some_and(|publication| {
                        publication.session == self.session.to_string()
                            && publication.operation == command.op.to_string()
                    });
                    if !own {
                        return Err(Refusal::terminal(ErrorCategory::OperationConflict));
                    }
                    matches!(
                        summary.status,
                        ProposalStatus::Pending | ProposalStatus::Conflicted
                    )
                }
                None => {
                    let prepared =
                        prepared.ok_or(Refusal::terminal(ErrorCategory::RoleDenied))??;
                    let PeerPreparation::Ready(prepared) = prepared else {
                        return Err(Refusal::terminal(ErrorCategory::StaleReview));
                    };
                    let conversation = input
                        .conversation
                        .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?;
                    let local = self.disclosed_conversation(log, conversation)?;
                    let person =
                        crate::people::upsert_remote(connection, &member.pin, &member.label)?;
                    let person_label = crate::people::person(connection, &person)?.label;
                    crate::review::publish_peer_prepared(
                        connection,
                        prepared,
                        &proposal,
                        &local,
                        PeerPublication {
                            person_id: person.as_str().to_owned(),
                            person_label,
                            agent_provider: input.agent.provider.clone(),
                            agent_model: input.agent.model.clone(),
                            session: self.session.to_string(),
                            operation: command.op.to_string(),
                        },
                    )?;
                    true
                }
            };
            // A decided proposal is answered with its decision whatever the setting is now.
            if auto_apply || !undecided {
                return Ok(Publication::Apply(input.proposal));
            }
            if !log.view().proposals.contains_key(&input.proposal) {
                log.push(
                    KnownEventKind::ProposalPublished,
                    Actor::Member(member.member),
                    &ProposalPublishedBody {
                        proposal: input.proposal,
                        conversation: input.conversation,
                        rationale: input.rationale.clone(),
                        files: input
                            .edits
                            .iter()
                            .map(|edit| edit.relative_path.clone())
                            .collect(),
                        agent: input.agent.clone(),
                    },
                )?;
            }
            let receipt = committed(
                command.op,
                log.view().last_sequence(),
                PROPOSAL_AWAITING_REVIEW,
            );
            store_receipt(
                connection,
                self.session,
                member.member,
                command.op,
                digest,
                &receipt,
            )?;
            Ok(Publication::Answered(receipt))
        })?;
        match step {
            Publication::Answered(receipt) => Ok(receipt),
            Publication::Apply(proposal) => {
                self.apply_publication(core, member, command, digest, proposal)
            }
        }
    }

    /// Applies a recorded peer publication through the journalled source writer, the path of an
    /// automatically applied local agent edit (admission, journal steps, crash recovery), then
    /// answers in one transaction with the records: applied, a `SourceRevisionPublished` naming
    /// the proposal and agent with the member as actor, and the `applied` receipt; or refused,
    /// the proposal rejected, `ProposalRejected` and the failed receipt. A changed affected file
    /// is `StaleReview` with no file written. While a source operation of the specification is in
    /// flight or awaits the host's recovery decision, the answer is `RecoveryRequired` and is not
    /// stored, so a retry continues once the host resolved it.
    fn apply_publication(
        &self,
        core: &CoreState,
        member: &MemberIdentity,
        command: &CommandEnvelope,
        digest: &str,
        proposal: WireUuid,
    ) -> Result<Receipt, Refusal> {
        let id = proposal.to_string();
        let recorded = |core: &CoreState| -> Result<ProposalSummary, Refusal> {
            crate::review::find_proposal(&*core.reads()?, &id)?
                .ok_or(Refusal::transient(ErrorCategory::StorageUnavailable))
        };
        let summary = recorded(core)?;
        let attempt = match (summary.status, summary.operation_status) {
            (ProposalStatus::Accepted, _) => Ok(()),
            (ProposalStatus::Rejected, _) => Err(ErrorCategory::StaleReview),
            (ProposalStatus::Pending | ProposalStatus::Conflicted, None) => {
                match crate::review::apply_agent_proposal(core, &id, None) {
                    Ok(AutomaticApplication::Applied | AutomaticApplication::AlreadySatisfied) => {
                        Ok(())
                    }
                    Ok(AutomaticApplication::LeftForReview(_))
                    | Err(WorkbenchError::Conflict(_)) => Err(ErrorCategory::StaleReview),
                    Err(WorkbenchError::RecoveryRequired(_)) => {
                        Err(ErrorCategory::RecoveryRequired)
                    }
                    Ok(AutomaticApplication::StoppedOnError(_)) | Err(_) => {
                        Err(ErrorCategory::StorageUnavailable)
                    }
                }
            }
            _ => Err(ErrorCategory::RecoveryRequired),
        };
        // Settled by its source operation even when a later step of the attempt failed.
        let applied = recorded(core)?.status == ProposalStatus::Accepted;
        let refusal = match attempt {
            _ if applied => None,
            // Nothing is decided: the proposal stays recorded and a retry of the operation
            // continues from it.
            Err(category) if category.is_transient() => {
                return Err(Refusal::transient(category));
            }
            Err(category) => Some(category),
            Ok(()) => return Err(Refusal::transient(ErrorCategory::StorageUnavailable)),
        };
        let manifest = if applied {
            Some(disclosure::read_manifest(
                core,
                &self.scope.specification_id,
            )?)
        } else {
            None
        };
        let (receipt, _) = self.transact(core, false, |log, _| {
            self.require_active(log.connection())?;
            let connection = log.connection();
            let receipt = match refusal {
                None => {
                    disclosure::disclose_decisions(log, manifest.as_deref())?;
                    committed(command.op, log.view().last_sequence(), PROPOSAL_APPLIED)
                }
                Some(category) => {
                    if !crate::review::refuse_peer_publication(connection, &id)? {
                        return Err(Refusal::transient(ErrorCategory::RecoveryRequired));
                    }
                    if !log
                        .view()
                        .proposals
                        .get(&proposal)
                        .is_some_and(|viewed| viewed.decided())
                    {
                        log.push(
                            KnownEventKind::ProposalRejected,
                            Actor::Host,
                            &ProposalRejectedBody {
                                proposal,
                                reason: refused_reason(category).into(),
                            },
                        )?;
                    }
                    failed(command.op, category)
                }
            };
            store_receipt(
                connection,
                self.session,
                member.member,
                command.op,
                digest,
                &receipt,
            )?;
            Ok::<_, Refusal>(receipt)
        })?;
        crate::review::publish_peer_decision(core, &self.scope.specification_id)?;
        Ok(receipt)
    }

    fn store_refusal(
        &self,
        core: &CoreState,
        member: WireUuid,
        op: WireUuid,
        digest: &str,
        receipt: &Receipt,
    ) -> Result<(), WorkbenchError> {
        let state = core.writer()?;
        store_receipt(
            &state.store.connection,
            self.session,
            member,
            op,
            digest,
            receipt,
        )
    }
}

/// The wire identities of the messages `records` post whose body `keep` admits.
fn posted_messages(
    records: &[EventRecord],
    keep: impl Fn(&MessagePostedBody) -> bool,
) -> Vec<WireUuid> {
    records
        .iter()
        .filter(|record| record.kind == EventKind::Known(KnownEventKind::MessagePosted))
        .filter_map(|record| record.body_as::<MessagePostedBody>().ok())
        .filter(|posted| keep(posted))
        .map(|posted| posted.message)
        .collect()
}

impl ShareAuthority {
    /// The notes `read` builds from the store for `messages`; none for no messages or a closed
    /// store.
    fn read_notes<N>(
        &self,
        messages: &[WireUuid],
        read: impl FnOnce(&rusqlite::Connection) -> Result<Vec<N>, WorkbenchError>,
    ) -> Vec<N> {
        if messages.is_empty() {
            return Vec::new();
        }
        let Some(core) = self.core.upgrade() else {
            return Vec::new();
        };
        core.reads()
            .and_then(|reads| read(&reads))
            .unwrap_or_default()
    }
}

impl SessionAuthority for ShareAuthority {
    fn role(&self, pin: &KeyPin) -> Option<MemberRole> {
        lock(&self.access).get(pin).map(|access| access.role)
    }

    fn command(&self, member: &MemberIdentity, command: &CommandEnvelope) -> Receipt {
        let Some(core) = self.core.upgrade() else {
            return failed(command.op, ErrorCategory::StorageUnavailable);
        };
        let digest = command_input_digest(command).to_string();
        let result = self.run_command(&core, member, command, &digest);
        // A command uses up the pictures it references, whatever its outcome: the guest uploads
        // them again before it sends the command again.
        let used = design_notes::uploads_of(command);
        if !used.is_empty()
            && let Some(held) = lock(&self.uploads).get_mut(&member.member)
        {
            held.retain(|upload| !used.contains(&upload.digest));
        }
        match result {
            Ok(receipt) => receipt,
            Err(refusal) => {
                let receipt = failed(command.op, refusal.category);
                if refusal.stored
                    && self
                        .store_refusal(&core, member.member, command.op, &digest, &receipt)
                        .is_err()
                {
                    return failed(command.op, ErrorCategory::StorageUnavailable);
                }
                receipt
            }
        }
    }

    fn events_after(
        &self,
        after: Option<Sequence>,
        limit: usize,
    ) -> Result<Vec<EventRecord>, ErrorCategory> {
        let core = self
            .core
            .upgrade()
            .ok_or(ErrorCategory::StorageUnavailable)?;
        let reads = core
            .reads()
            .map_err(|_| ErrorCategory::StorageUnavailable)?;
        records_after(&reads, self.session, after, limit)
            .map_err(|_| ErrorCategory::StorageUnavailable)
    }

    fn object(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        let digest = digest.to_string();
        if !lock(&self.view).objects.contains(&digest) {
            return None;
        }
        crate::storage::read_object(&self.objects_directory, &digest).ok()
    }

    fn agent_notes(&self, records: &[EventRecord]) -> Vec<AgentNote> {
        let messages = posted_messages(records, |posted| posted.agent.is_none());
        self.read_notes(&messages, |reads| {
            notes_for(reads, &self.host_pin, &messages)
        })
    }

    fn agent_outcomes(&self) -> Vec<AgentNote> {
        let Some(core) = self.core.upgrade() else {
            return Vec::new();
        };
        let Ok(reads) = core.reads() else {
            return Vec::new();
        };
        let decided: Vec<WireUuid> = {
            let view = lock(&self.view);
            let Ok(mut query) = reads.prepare("SELECT message_id FROM message_agent_outcomes")
            else {
                return Vec::new();
            };
            let Ok(rows) = query.query_map([], |row| row.get::<_, String>(0)) else {
                return Vec::new();
            };
            rows.filter_map(Result::ok)
                .filter_map(|message| disclosure::wire_id(&message))
                .filter(|message| view.messages.contains_key(message))
                .collect()
        };
        notes_for(&reads, &self.host_pin, &decided).unwrap_or_default()
    }

    fn attachment_notes(&self, records: &[EventRecord]) -> Vec<AttachmentNote> {
        let messages = posted_messages(records, |_| true);
        self.read_notes(&messages, |reads| {
            attachment_notes::notes_for(reads, &messages)
        })
    }

    fn all_attachment_notes(&self) -> Vec<AttachmentNote> {
        let Some(core) = self.core.upgrade() else {
            return Vec::new();
        };
        let Ok(reads) = core.reads() else {
            return Vec::new();
        };
        let Ok(held) = attachment_notes::messages_with_attachments(&reads) else {
            return Vec::new();
        };
        let disclosed: Vec<WireUuid> = {
            let view = lock(&self.view);
            held.into_iter()
                .filter(|message| view.messages.contains_key(message))
                .collect()
        };
        attachment_notes::notes_for(&reads, &disclosed).unwrap_or_default()
    }

    fn design_notes(&self, records: &[EventRecord]) -> Vec<DesignNote> {
        let messages = posted_messages(records, |_| true);
        self.read_notes(&messages, |reads| design_notes::notes_for(reads, &messages))
    }

    fn all_design_notes(&self) -> Vec<DesignNote> {
        let Some(core) = self.core.upgrade() else {
            return Vec::new();
        };
        let Ok(reads) = core.reads() else {
            return Vec::new();
        };
        let Ok(held) = design_notes::messages_with_design_requests(&reads) else {
            return Vec::new();
        };
        let disclosed: Vec<WireUuid> = {
            let view = lock(&self.view);
            held.into_iter()
                .filter(|message| view.messages.contains_key(message))
                .collect()
        };
        design_notes::notes_for(&reads, &disclosed).unwrap_or_default()
    }

    fn upload(&self, member: WireUuid, digest: &Sha256Digest, bytes: &[u8]) -> UploadOutcome {
        let picture = files::digest(bytes) == digest.to_string()
            && crate::design::requests::inspect_picture(1, "the uploaded picture", bytes).is_ok();
        if !picture {
            return UploadOutcome::Refused;
        }
        let mut uploads = lock(&self.uploads);
        let held = uploads.entry(member).or_default();
        if held.iter().any(|upload| upload.digest == *digest) {
            return UploadOutcome::Kept;
        }
        if held.len() >= MAX_HELD_UPLOADS {
            return UploadOutcome::Busy;
        }
        held.push(HeldUpload {
            digest: *digest,
            bytes: bytes.to_vec(),
        });
        UploadOutcome::Kept
    }

    fn group_started(&self, member: WireUuid) {
        lock(&self.uploads).remove(&member);
    }

    fn attachment_object(&self, digest: &Sha256Digest) -> Option<Vec<u8>> {
        let digest = digest.to_string();
        let core = self.core.upgrade()?;
        let reads = core.reads().ok()?;
        // Only a message of a discussion this session discloses authorizes its attachments.
        let served = attachment_notes::referenced_by_disclosed_message(
            &reads,
            &digest,
            |message, conversation| {
                let view = lock(&self.view);
                view.messages.contains_key(&message)
                    && view
                        .conversations
                        .get(&conversation)
                        .is_some_and(|viewed| !viewed.deleted)
            },
        )
        .ok()?;
        if !served {
            return None;
        }
        let path = crate::storage::object_path(&self.objects_directory, &digest).ok()?;
        let bytes = std::fs::read(path).ok()?;
        (files::digest(&bytes) == digest).then_some(bytes)
    }

    /// Publishes `PresenceChanged` from memory: presence never reaches the store (REQ-118.3).
    fn presence_changed(&self, version: u64) {
        if let Some(core) = self.core.upgrade() {
            core.changes().publish(ChangeKind::PresenceChanged {
                specification_id: self.scope.specification_id.clone(),
                version,
            });
        }
    }
}

/// Records a member in the session (`share_members` and a `MemberAdmitted` record) unless the
/// session already holds it.
pub(super) fn ensure_member(
    log: &mut LogWriter<'_>,
    member: WireUuid,
    pin: &KeyPin,
    label: &str,
    role: MemberRole,
) -> Result<(), WorkbenchError> {
    if log.view().members.contains_key(&member) {
        return Ok(());
    }
    log.connection().execute(
        "INSERT OR IGNORE INTO share_members(session,member,pin) VALUES(?1,?2,?3)",
        params![
            log.session().to_string(),
            member.to_string(),
            pin.to_string()
        ],
    )?;
    log.push(
        KnownEventKind::MemberAdmitted,
        Actor::Host,
        &MemberAdmittedBody {
            member,
            pin: pin.to_string(),
            label: label.to_owned(),
            role: role.as_str().to_owned(),
        },
    )?;
    Ok(())
}

fn store_receipt(
    connection: &rusqlite::Connection,
    session: WireUuid,
    member: WireUuid,
    op: WireUuid,
    digest: &str,
    receipt: &Receipt,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT OR IGNORE INTO share_receipts(session,member,op,input_digest,receipt)
         VALUES(?1,?2,?3,?4,?5)",
        params![
            session.to_string(),
            member.to_string(),
            op.to_string(),
            digest,
            serde_json::to_string(receipt)?
        ],
    )?;
    Ok(())
}

/// The notes on `messages` (wire identities) as the host's store holds them: the agent each was
/// sent to and its owner's outcome, owners named by key pin (`host_pin` for this device). A
/// message without either has no note.
fn notes_for(
    connection: &rusqlite::Connection,
    host_pin: &KeyPin,
    messages: &[WireUuid],
) -> Result<Vec<AgentNote>, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT m.addressed_action,a.is_self,a.pin,o.outcome,op.is_self,op.pin FROM messages m
         LEFT JOIN people a ON a.id=m.addressed_agent_owner
         LEFT JOIN message_agent_outcomes o ON o.message_id=m.id
         LEFT JOIN people op ON op.id=o.agent_owner
         WHERE m.id=?1 OR lower(m.id)=?1",
    )?;
    let pin = |is_self: Option<bool>, pin: Option<String>| -> Option<String> {
        match is_self? {
            true => Some(host_pin.to_string()),
            false => pin,
        }
    };
    let mut notes = Vec::new();
    for message in messages {
        let row = query
            .query_row([message.to_string()], |row| {
                Ok((
                    row.get::<_, Option<crate::conversations::AddressedAction>>(0)?,
                    row.get::<_, Option<bool>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<agent_requests::AgentRequestOutcome>>(3)?,
                    row.get::<_, Option<bool>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            })
            .optional()?;
        let Some((action, addressed_self, addressed_pin, outcome, outcome_self, outcome_pin)) = row
        else {
            continue;
        };
        let addressed =
            action
                .zip(pin(addressed_self, addressed_pin))
                .map(|(action, agent_owner)| WireAddressed {
                    action: action.into(),
                    agent_owner,
                });
        let outcome = outcome
            .zip(pin(outcome_self, outcome_pin))
            .map(|(outcome, agent_owner)| WireOutcome {
                outcome: outcome.into(),
                agent_owner,
            });
        if addressed.is_some() || outcome.is_some() {
            notes.push(AgentNote {
                message: *message,
                addressed,
                outcome,
            });
        }
    }
    Ok(notes)
}

/// The least role that may submit `kind`; `None` for host-only commands.
fn required_role(kind: CommandKind) -> Option<MemberRole> {
    match kind {
        CommandKind::CreateDiscussion
        | CommandKind::PostMessage
        | CommandKind::CorrectOwnMessage
        | CommandKind::RenameDiscussion
        | CommandKind::ResolveDiscussion
        | CommandKind::ReopenDiscussion
        | CommandKind::ReportAgentOutcome => Some(MemberRole::Commenter),
        CommandKind::PublishProposal => Some(MemberRole::Editor),
        _ => None,
    }
}

/// Checks an agent edit against the host's current files and installs its objects, without the
/// writer (see [`crate::review::prepare_peer_publication`]).
fn prepare_edit(
    core: &CoreState,
    specification_id: &str,
    input: &PublishProposalInput,
) -> Result<PeerPreparation, Refusal> {
    Ok(crate::review::prepare_peer_publication(
        core,
        specification_id,
        &input.rationale,
        &input.edits,
    )?)
}

/// The reason a refused agent edit returns to its submitter with.
fn refused_reason(category: ErrorCategory) -> &'static str {
    match category {
        ErrorCategory::StaleReview => {
            "The documents changed since this edit was made. Run the agent again on the latest version."
        }
        _ => "The host could not apply this change.",
    }
}

/// A committed receipt whose result names the agent edit's `outcome`.
fn committed(op: WireUuid, through_seq: Option<Sequence>, outcome: &str) -> Receipt {
    let mut result = Map::new();
    result.insert(PROPOSAL_OUTCOME.into(), Value::String(outcome.into()));
    Receipt {
        op,
        state: ReceiptState::Committed,
        through_seq,
        result: Some(result),
        failure: None,
    }
}

fn input<T: DeserializeOwned>(command: &CommandEnvelope) -> Result<T, Refusal> {
    serde_json::from_value(Value::Object(command.input.clone()))
        .map_err(|_| Refusal::terminal(ErrorCategory::InvalidFrame))
}

fn failed(op: WireUuid, category: ErrorCategory) -> Receipt {
    Receipt {
        op,
        state: ReceiptState::Failed,
        through_seq: None,
        result: None,
        failure: Some(category),
    }
}

/// Milliseconds since the Unix epoch on the host's clock (display only, never ordering).
pub(super) fn wall_clock_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
        .min((1 << 53) - 1)
}

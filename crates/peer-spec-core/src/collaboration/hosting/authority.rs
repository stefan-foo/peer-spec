//! The host's [`SessionAuthority`] for one shared specification: roles from its access list,
//! commands executed with the shared discussion functions in one writer transaction together
//! with their records and receipt, committed records, and the objects of disclosed manifests.
//!
//! Role matrix (D11): a Viewer submits nothing; a Commenter creates, posts in (including its own
//! agents' answers, D13), renames, resolves and reopens disclosed discussions and corrects its own
//! messages; an Editor also publishes agent edits. Every other command kind is host-only and
//! refused with `RoleDenied`.
//!
//! Deduplication: a receipt is stored under (session, member, op) with the command's
//! [`command_input_digest`]. An identical retry returns the stored receipt; a changed input under
//! the same operation fails with `OperationConflict` and stores nothing. Terminal refusals are
//! stored like successes; a storage failure is not, so the guest may retry it.
//!
//! Lock order: writer, then the session view, then the access list. `role`, `events_after` and
//! `object` never take the writer.
use super::ShareScope;
use super::disclosure::{self, local_conversation, local_message};
use super::log::{LogWriter, SessionView, records_after};
use crate::collaboration::host::CommitNotifier;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::protocol::command::{
    CommandEnvelope, CommandKind, Receipt, ReceiptState, command_input_digest,
};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{Actor, EventRecord, KnownEventKind};
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::{
    CorrectMessageInput, CreateDiscussionInput, DiscussionCreatedBody, DiscussionRef,
    DiscussionRenamedBody, MemberAdmittedBody, MemberIdentity, MessageCorrectedBody,
    MessagePostedBody, PostMessageInput, PublishProposalInput, RenameDiscussionInput, Scope,
    SessionAuthority, Space,
};
use crate::collaboration::trust::MemberRole;
use crate::conversations::shared::{
    PostedMessage, Replication, SharedConversation, correct_shared_message,
    insert_shared_conversation, post_shared_message, rename_shared_conversation,
    set_shared_resolution,
};
use crate::conversations::{Actor as Author, DiscussionOwner, DiscussionScope, MessageSync};
use crate::people::PersonId;
use crate::spec_path::SpecPath;
use crate::{ChangeKind, CoreState, WorkbenchError, files};
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Largest total of an agent edit's new text (D12 bound, as for local proposals).
const MAX_EDIT_BYTES: usize = 4 * 1024 * 1024;

/// A person's access to the shared specification (`share_access`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Access {
    pub label: String,
    pub role: MemberRole,
}

/// A command refused with `category`. `stored` refusals are terminal and recorded as the
/// operation's receipt; the others (storage failures) may be retried.
#[derive(Debug)]
struct Refusal {
    category: ErrorCategory,
    stored: bool,
}

impl Refusal {
    fn terminal(category: ErrorCategory) -> Self {
        Self {
            category,
            stored: true,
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
            WorkbenchError::RecoveryRequired(_) => Self::terminal(ErrorCategory::RecoveryRequired),
            _ => Self {
                category: ErrorCategory::StorageUnavailable,
                stored: false,
            },
        }
    }
}

/// The domain side of one hosted session (see the module documentation).
pub(super) struct ShareAuthority {
    core: Weak<CoreState>,
    objects_directory: PathBuf,
    pub(super) scope: ShareScope,
    pub(super) session: WireUuid,
    pub(super) epoch: WireUuid,
    view: Mutex<SessionView>,
    access: Mutex<HashMap<KeyPin, Access>>,
    auto_apply: AtomicBool,
    notifier: Mutex<Option<CommitNotifier>>,
}

impl ShareAuthority {
    pub(super) fn new(
        core: &Arc<CoreState>,
        scope: ShareScope,
        session: WireUuid,
        epoch: WireUuid,
        view: SessionView,
        access: HashMap<KeyPin, Access>,
        auto_apply: bool,
    ) -> Self {
        Self {
            core: Arc::downgrade(core),
            objects_directory: core.directory().to_owned(),
            scope,
            session,
            epoch,
            view: Mutex::new(view),
            access: Mutex::new(access),
            auto_apply: AtomicBool::new(auto_apply),
            notifier: Mutex::new(None),
        }
    }

    pub(super) fn set_notifier(&self, notifier: CommitNotifier) {
        *lock(&self.notifier) = Some(notifier);
    }

    pub(super) fn set_auto_apply(&self, auto_apply: bool) {
        self.auto_apply.store(auto_apply, Ordering::SeqCst);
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

    pub(super) fn access(&self, pin: &KeyPin) -> Option<Access> {
        lock(&self.access).get(pin).cloned()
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
        // An agent edit's bases are compared with the files outside the writer.
        let edit = match command.kind {
            CommandKind::PublishProposal if member.role >= MemberRole::Editor => {
                Some(self.check_edit(core, command))
            }
            _ => None,
        };
        let (receipt, _) = self.transact(core, false, |log, replications| {
            let connection = log.connection();
            let stored: Option<(String, String)> = connection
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
            if let Some((stored_digest, receipt)) = stored {
                if stored_digest != digest {
                    return Err(Refusal {
                        category: ErrorCategory::OperationConflict,
                        stored: false,
                    });
                }
                return Ok(serde_json::from_str::<Receipt>(&receipt)
                    .map_err(|_| Refusal::terminal(ErrorCategory::ReceiptUnavailable))?);
            }
            let required =
                required_role(command.kind).ok_or(Refusal::terminal(ErrorCategory::RoleDenied))?;
            if member.role < required {
                return Err(Refusal::terminal(ErrorCategory::RoleDenied));
            }
            ensure_member(log, member.member, &member.pin, &member.label, member.role)?;
            let person = crate::people::upsert_remote(connection, &member.pin, &member.label)?;
            let result = match edit {
                Some(edit) => {
                    edit?;
                    None
                }
                None => self.execute(log, replications, member, &person, command)?,
            };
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
        Ok(receipt)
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
                    actor,
                    person,
                    PostMessageInput {
                        conversation: input.conversation,
                        message: input.message,
                        body: input.body,
                        agent: None,
                    },
                )?;
            }
            CommandKind::PostMessage => {
                let input: PostMessageInput = input(command)?;
                self.post(log, replications, actor, person, input)?;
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

    /// Posts a person's message or their own agent's answer in a disclosed discussion.
    fn post(
        &self,
        log: &mut LogWriter<'_>,
        replications: &mut Vec<Replication>,
        actor: Actor,
        person: &PersonId,
        input: PostMessageInput,
    ) -> Result<(), Refusal> {
        let local = self.disclosed_conversation(log, input.conversation)?;
        let author = match &input.agent {
            None => Author::LocalHuman,
            Some(agent) => Author::Provider {
                provider: agent.provider.clone(),
                model: agent.model.clone(),
            },
        };
        replications.push(post_shared_message(
            log.connection(),
            &PostedMessage {
                conversation_id: local,
                message_id: input.message.to_string(),
                body: input.body.clone(),
                author,
                person: person.clone(),
                recorded_at_ms: log.recorded_at_ms(),
                sync: MessageSync::Committed,
            },
        )?);
        if !log.view().messages.contains_key(&input.message) {
            log.push(
                KnownEventKind::MessagePosted,
                actor,
                &MessagePostedBody {
                    conversation: input.conversation,
                    message: input.message,
                    body: input.body,
                    agent: input.agent,
                },
            )?;
        }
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
        Ok(local_conversation(log.connection(), conversation)?
            .ok_or(Refusal::terminal(ErrorCategory::InvalidFrame))?)
    }

    /// Checks an Editor's agent edit against the current files (D12): bounded size, distinct
    /// specification paths, and every base equal to the file's current digest (`StaleReview`
    /// otherwise). Applying it is refused with `FeatureDisabled`: the journalled source writer
    /// applies only proposals that originate in a local agent run (`proposals.run_id`), and a
    /// remote edit has none, so neither automatic application nor host review exists yet.
    fn check_edit(&self, core: &CoreState, command: &CommandEnvelope) -> Result<(), Refusal> {
        let input: PublishProposalInput = input(command)?;
        let total: usize = input.edits.iter().map(|edit| edit.after_source.len()).sum();
        if input.edits.is_empty()
            || input.edits.len() > files::INVENTORY_LIMIT
            || total + input.rationale.len() > MAX_EDIT_BYTES
        {
            return Err(Refusal::terminal(ErrorCategory::LimitExceeded));
        }
        let mut paths = HashSet::new();
        for edit in &input.edits {
            let path = SpecPath::parse(&edit.relative_path)
                .map_err(|_| Refusal::terminal(ErrorCategory::InvalidFrame))?;
            if !paths.insert(path.as_str().to_owned()) {
                return Err(Refusal::terminal(ErrorCategory::InvalidFrame));
            }
            let current = disclosure::current_digest(core, &self.scope.specification_id, &path)?;
            if current.as_deref() != Some(edit.base_digest.as_str()) {
                return Err(Refusal::terminal(ErrorCategory::StaleReview));
            }
        }
        // Read for its intent: the outcome is the same until remote edits have a source writer.
        let _auto_apply = self.auto_apply.load(Ordering::SeqCst);
        Err(Refusal::terminal(ErrorCategory::FeatureDisabled))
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

impl SessionAuthority for ShareAuthority {
    fn role(&self, pin: &KeyPin) -> Option<MemberRole> {
        lock(&self.access).get(pin).map(|access| access.role)
    }

    fn command(&self, member: &MemberIdentity, command: &CommandEnvelope) -> Receipt {
        let Some(core) = self.core.upgrade() else {
            return failed(command.op, ErrorCategory::StorageUnavailable);
        };
        let digest = command_input_digest(command).to_string();
        match self.run_command(&core, member, command, &digest) {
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
        let path = crate::storage::object_path(&self.objects_directory, &digest).ok()?;
        let bytes = std::fs::read(path).ok()?;
        (files::digest(&bytes) == digest).then_some(bytes)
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

/// The least role that may submit `kind`; `None` for host-only commands.
fn required_role(kind: CommandKind) -> Option<MemberRole> {
    match kind {
        CommandKind::CreateDiscussion
        | CommandKind::PostMessage
        | CommandKind::CorrectOwnMessage
        | CommandKind::RenameDiscussion
        | CommandKind::ResolveDiscussion
        | CommandKind::ReopenDiscussion => Some(MemberRole::Commenter),
        CommandKind::PublishProposal => Some(MemberRole::Editor),
        _ => None,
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

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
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

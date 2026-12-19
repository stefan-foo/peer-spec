//! Deterministic replica tests: host records are fed straight into the sink, the outbox follower
//! runs one pass at a time and receipts are settled directly, with no network.
use super::checkout::{GuestCheckout, RepositoryIdentities, guest_checkout};
use super::materialize;
use super::outbox::{follow_once, outgoing, settle_exhausted_resends, settle_receipt};
use super::runtime::{LiveStatus, PresenceIdentities};
use super::sink::Sink;
use crate::collaboration::identity::KeyPin;
use crate::collaboration::local_code::{CheckoutMissing, LocalCode};
use crate::collaboration::presence::PresencePerson;
use crate::collaboration::protocol::command::{CommandKind, Receipt, ReceiptState};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{Actor, EventKind, EventRecord, KnownEventKind};
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest, WireUuid};
use crate::collaboration::share::{
    DiscussionCreatedBody, DiscussionRef, GenesisBody, LinkState, LinkTarget, ManifestFile,
    MemberAdmittedBody, MessagePostedBody, PresenceEntry, ReplicaFailure, ReplicaSink, Scope,
    SourceRevisionBody, Space,
};
use crate::collaboration::test_fixture::{record_digest, sha256};
use crate::conversations::MessageSync;
use crate::review::test_support::ProposalFixture;
use crate::{ProjectTrust, Workbench, WorkbenchError, files};
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const HOST_PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_PIN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// This device's own key pin, which the host's admission of this person names.
const OWN_PIN: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn uuid() -> WireUuid {
    WireUuid(uuid::Uuid::new_v4())
}

/// A guest installation with one replica sink and the host's record chain for it.
struct Replica {
    app: Workbench,
    root: PathBuf,
    sink: Sink,
    records: Vec<EventRecord>,
}

impl Replica {
    fn new(role: &str) -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-replica-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        // Sending a message again reads the device key, as after a real join.
        crate::collaboration::identity::DeviceIdentity::load_or_create(app.data_directory())
            .unwrap();
        let target = LinkTarget {
            session: uuid(),
            epoch: uuid(),
            member: uuid(),
            host_pin: HOST_PIN.into(),
            host_name: "Host".into(),
            data_address: "127.0.0.1:1".parse().unwrap(),
            role: role.into(),
        };
        let status = LiveStatus::new(
            PresenceIdentities {
                host_pin: KeyPin::parse(HOST_PIN).unwrap(),
                own_member: target.member,
                own_pin: KeyPin::parse(OWN_PIN).unwrap(),
                members: Mutex::new(HashMap::new()),
            },
            None,
        );
        let sink = Sink {
            core: Arc::clone(&app.core),
            target,
            status,
            join: None,
            materializing: Mutex::new(()),
        };
        Self {
            app,
            root,
            sink,
            records: Vec::new(),
        }
    }

    fn target(&self) -> &LinkTarget {
        &self.sink.target
    }

    /// The host's next record, chained onto the previous one.
    fn record(&mut self, kind: KnownEventKind, actor: Actor, body: impl Serialize) -> EventRecord {
        let (seq, prev_hash) = match self.records.last() {
            Some(last) => (last.seq.0 + 1, record_digest(last)),
            None => (0, Sha256Digest::ZERO),
        };
        let serde_json::Value::Object(body) = serde_json::to_value(body).unwrap() else {
            panic!("record bodies are objects");
        };
        let record = EventRecord {
            v: ProtocolVersion,
            session: self.target().session,
            epoch: self.target().epoch,
            seq: Sequence(seq),
            event_id: uuid(),
            prev_hash,
            kind: EventKind::Known(kind),
            actor,
            recorded_at_ms: Sequence(1_000 + seq),
            body,
        };
        self.records.push(record.clone());
        record
    }

    /// Genesis plus the own member's admission with the target's role.
    fn joined(&mut self) -> String {
        self.joined_sharing(None)
    }

    /// [`Self::joined`] with the host's repository identity in Genesis.
    fn joined_sharing(&mut self, repository_identity: Option<String>) -> String {
        let genesis = self.record(
            KnownEventKind::Genesis,
            Actor::Host,
            GenesisBody {
                specification_title: "Shared plan".into(),
                specification_folder: "shared-plan".into(),
                project_label: "Host project".into(),
                host_pin: HOST_PIN.into(),
                host_label: "Ana".into(),
                repository_identity,
            },
        );
        let own = MemberAdmittedBody {
            member: self.target().member,
            pin: OWN_PIN.into(),
            label: "Me".into(),
            role: self.target().role.clone(),
        };
        let admitted = self.record(KnownEventKind::MemberAdmitted, Actor::Host, own);
        self.sink.apply(&[genesis, admitted]).unwrap();
        self.specification_id()
    }

    fn specification_id(&self) -> String {
        self.sink
            .specification_id()
            .expect("genesis registered the replica")
    }

    /// A host discussion in the specification with one host message.
    fn host_discussion(&mut self) -> (WireUuid, WireUuid) {
        let conversation = uuid();
        let message = uuid();
        let created = self.record(
            KnownEventKind::DiscussionCreated,
            Actor::Host,
            DiscussionCreatedBody {
                conversation,
                space: Space::Specification,
                scope: Scope::Global,
                title: Some("Scope".into()),
                anchor: None,
                resolved: false,
            },
        );
        let posted = self.record(
            KnownEventKind::MessagePosted,
            Actor::Host,
            MessagePostedBody {
                conversation,
                message,
                body: "Is the scope right?".into(),
                agent: None,
                replies_to: None,
            },
        );
        self.sink.apply(&[created, posted]).unwrap();
        (conversation, message)
    }

    /// The person's reply typed into a replica discussion.
    fn reply(&self, conversation: WireUuid, body: &str) -> String {
        let conversation = conversation.to_string();
        let draft = self
            .app
            .start_reply_draft(&conversation, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = self
            .app
            .save_draft(&draft.id, draft.revision, &draft.title, body)
            .unwrap();
        self.app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap()
            .message_id
    }

    fn follow(&self) -> bool {
        follow_once(
            &self.app.core,
            self.target().session,
            KeyPin::parse(OWN_PIN).unwrap(),
        )
        .unwrap()
    }

    fn outbox(&self) -> Vec<crate::collaboration::protocol::command::CommandEnvelope> {
        outgoing(&self.app.core.reads().unwrap(), self.target()).unwrap()
    }

    fn message(&self, id: &str) -> (String, MessageSync) {
        self.app
            .core
            .reads()
            .unwrap()
            .query_row(
                "SELECT person_id,sync FROM messages WHERE id=?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    }

    fn query<T: rusqlite::types::FromSql>(&self, sql: &str, id: &str) -> T {
        self.app
            .core
            .reads()
            .unwrap()
            .query_row(sql, [id], |row| row.get(0))
            .unwrap()
    }

    fn folder(&self) -> PathBuf {
        materialize::replica_root(self.app.core.directory(), self.target().session)
            .join("shared-plan")
    }
}

impl Drop for Replica {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn records_become_rows_with_their_people_and_committed_sync() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let other = uuid();
    let admitted = replica.record(
        KnownEventKind::MemberAdmitted,
        Actor::Host,
        MemberAdmittedBody {
            member: other,
            pin: OTHER_PIN.into(),
            label: "Ben".into(),
            role: "commenter".into(),
        },
    );
    replica.sink.apply(&[admitted]).unwrap();
    let (conversation, host_message) = replica.host_discussion();
    let other_message = uuid();
    let posted = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Member(other),
        MessagePostedBody {
            conversation,
            message: other_message,
            body: "Looks right to me.".into(),
            agent: None,
            replies_to: None,
        },
    );
    replica.sink.apply(&[posted]).unwrap();

    let reads = replica.app.core.reads().unwrap();
    let host = crate::people::by_pin(
        &reads,
        &crate::collaboration::identity::KeyPin::parse(HOST_PIN).unwrap(),
    )
    .unwrap()
    .unwrap();
    let ben = crate::people::by_pin(
        &reads,
        &crate::collaboration::identity::KeyPin::parse(OTHER_PIN).unwrap(),
    )
    .unwrap()
    .unwrap();
    drop(reads);
    assert_eq!(
        replica.message(&host_message.to_string()),
        (host.as_str().to_owned(), MessageSync::Committed)
    );
    assert_eq!(
        replica.message(&other_message.to_string()),
        (ben.as_str().to_owned(), MessageSync::Committed)
    );
    let owner: String = replica.query(
        "SELECT specification_id FROM conversations WHERE id=?1",
        &conversation.to_string(),
    );
    assert_eq!(owner, specification_id);
    let applied: i64 = replica.query(
        "SELECT last_seq FROM replica_bindings WHERE specification_id=?1",
        &specification_id,
    );
    // Genesis, two admissions, the discussion and its two messages.
    assert_eq!(applied, 5);
    // Nothing the host sent is sent back.
    assert!(!replica.follow());
    assert!(replica.outbox().is_empty());
}

#[test]
fn a_resolution_applied_after_messages_stays_resolved() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let posted = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Host,
        MessagePostedBody {
            conversation,
            message: uuid(),
            body: "Settled.".into(),
            agent: None,
            replies_to: None,
        },
    );
    let resolved = replica.record(
        KnownEventKind::DiscussionResolved,
        Actor::Host,
        DiscussionRef { conversation },
    );
    replica.sink.apply(&[posted, resolved]).unwrap();
    assert!(!replica.follow());
    let resolved: bool = replica.query(
        "SELECT resolved FROM conversations WHERE id=?1",
        &conversation.to_string(),
    );
    assert!(resolved);
    assert!(replica.outbox().is_empty());
}

#[test]
fn a_diverged_chain_is_refused_without_moving_the_position() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let mut forged = replica.record(
        KnownEventKind::DiscussionResolved,
        Actor::Host,
        DiscussionRef {
            conversation: uuid(),
        },
    );
    forged.prev_hash = Sha256Digest::ZERO;
    assert_eq!(replica.sink.apply(&[forged]), Err(ReplicaFailure::Diverged));
    let applied: i64 = replica.query(
        "SELECT last_seq FROM replica_bindings WHERE specification_id=?1",
        &specification_id,
    );
    assert_eq!(applied, 1);
}

#[test]
fn complete_objects_become_exact_files_and_a_removed_file_is_deleted() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let readme = b"# Plan\r\nCaf\xc3\xa9\r\n".to_vec();
    let notes = b"notes\n".to_vec();
    let file = |path: &str, bytes: &[u8]| ManifestFile {
        relative_path: path.into(),
        digest: files::digest(bytes),
        size: bytes.len() as u64,
    };
    let first = replica.record(
        KnownEventKind::SourceRevisionPublished,
        Actor::Host,
        SourceRevisionBody {
            files: vec![file("README.md", &readme), file("docs/notes.md", &notes)],
            proposal: None,
            agent: None,
        },
    );
    replica.sink.apply(&[first]).unwrap();
    assert_eq!(replica.sink.missing_objects().len(), 2);
    assert!(!replica.folder().join("README.md").exists());
    replica
        .sink
        .store_object(&sha256(&readme), readme.clone())
        .unwrap();
    replica
        .sink
        .store_object(&sha256(&notes), notes.clone())
        .unwrap();
    assert_eq!(
        std::fs::read(replica.folder().join("README.md")).unwrap(),
        readme
    );
    assert_eq!(
        std::fs::read(replica.folder().join("docs/notes.md")).unwrap(),
        notes
    );
    let state: String = replica.query(
        "SELECT state FROM replica_bindings WHERE specification_id=?1",
        &specification_id,
    );
    assert_eq!(state, "active");

    let second = replica.record(
        KnownEventKind::SourceRevisionPublished,
        Actor::Host,
        SourceRevisionBody {
            files: vec![file("README.md", &readme)],
            proposal: None,
            agent: None,
        },
    );
    replica.sink.apply(&[second]).unwrap();
    assert!(replica.folder().join("README.md").exists());
    assert!(!replica.folder().join("docs/notes.md").exists());
    assert!(!replica.folder().join("docs").exists());
}

/// A host's manifest path with a drive component (`C:/x.md`) once replaced the joined replica
/// path and wrote into that drive's current folder; it is refused and nothing is written.
#[cfg(windows)]
#[test]
fn a_host_path_with_a_drive_component_never_leaves_the_replica_folder() {
    let mut replica = Replica::new("viewer");
    replica.joined();
    let current = std::env::current_dir().unwrap();
    let Some(std::path::Component::Prefix(drive)) = current.components().next() else {
        panic!("the current folder has no drive");
    };
    let drive = drive.as_os_str().to_str().unwrap().to_owned();
    let name = format!("peerspec-escape-{}.md", uuid::Uuid::new_v4());
    let bytes = b"escaped\n".to_vec();
    let record = replica.record(
        KnownEventKind::SourceRevisionPublished,
        Actor::Host,
        SourceRevisionBody {
            files: vec![ManifestFile {
                relative_path: format!("{drive}/{name}"),
                digest: files::digest(&bytes),
                size: bytes.len() as u64,
            }],
            proposal: None,
            agent: None,
        },
    );
    replica.sink.apply(&[record]).unwrap();
    assert!(replica.sink.store_object(&sha256(&bytes), bytes).is_err());
    assert!(!current.join(&name).exists());
    assert!(!replica.folder().join(&name).exists());
}

#[test]
fn an_own_post_is_sent_pending_and_committed_by_its_receipt() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let message = replica.reply(conversation, "Add the export step.");
    assert!(replica.follow());
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Pending)
    );
    let outbox = replica.outbox();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].kind, CommandKind::PostMessage);
    assert_eq!(
        outbox[0]
            .input
            .get("message")
            .and_then(|value| value.as_str()),
        Some(message.as_str())
    );
    // A second pass sends nothing again.
    assert!(!replica.follow());

    // The host's record of the post keeps the own author.
    let posted = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Member(replica.target().member),
        MessagePostedBody {
            conversation,
            message: WireUuid(message.parse().unwrap()),
            body: "Add the export step.".into(),
            agent: None,
            replies_to: None,
        },
    );
    replica.sink.apply(&[posted]).unwrap();
    settle_receipt(
        &replica.app.core,
        replica.target(),
        &Receipt {
            op: outbox[0].op,
            state: ReceiptState::Committed,
            through_seq: Some(Sequence(5)),
            result: None,
            failure: None,
        },
    )
    .unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Committed)
    );
    assert!(replica.outbox().is_empty());
    assert!(!replica.follow());
}

#[test]
fn a_failed_receipt_rejects_the_post_with_its_reason() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let message = replica.reply(conversation, "Add the export step.");
    assert!(replica.follow());
    let op = replica.outbox()[0].op;
    settle_receipt(
        &replica.app.core,
        replica.target(),
        &Receipt {
            op,
            state: ReceiptState::Failed,
            through_seq: None,
            result: None,
            failure: Some(ErrorCategory::RoleDenied),
        },
    )
    .unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Rejected)
    );
    assert!(replica.outbox().is_empty());
    let refusal: String = replica.query(
        "SELECT refusal FROM replica_sent WHERE op=?1",
        &op.to_string(),
    );
    assert_eq!(refusal, "Your role does not allow this change.");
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

#[test]
fn a_transient_failure_keeps_the_post_pending_and_queued_under_its_operation() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let message = replica.reply(conversation, "Add the export step.");
    assert!(replica.follow());
    let op = replica.outbox()[0].op;
    for category in [
        ErrorCategory::StorageUnavailable,
        ErrorCategory::RecoveryRequired,
        ErrorCategory::SourceReserved,
    ] {
        settle_receipt(&replica.app.core, replica.target(), &failed(op, category)).unwrap();
        assert_eq!(
            replica.message(&message),
            ("self".into(), MessageSync::Pending)
        );
        let outbox = replica.outbox();
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox[0].op, op);
    }
    // Nothing is queued twice.
    assert!(!replica.follow());
    assert_eq!(replica.outbox().len(), 1);
}

#[test]
fn members_with_the_same_name_keep_their_own_device_identity() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let (first, second) = (uuid(), uuid());
    let third_pin = "d".repeat(64);
    let admitted: Vec<EventRecord> = [(first, OTHER_PIN), (second, third_pin.as_str())]
        .into_iter()
        .map(|(member, pin)| {
            replica.record(
                KnownEventKind::MemberAdmitted,
                Actor::Host,
                MemberAdmittedBody {
                    member,
                    pin: pin.into(),
                    label: "Ben".into(),
                    role: "commenter".into(),
                },
            )
        })
        .collect();
    replica.sink.apply(&admitted).unwrap();

    let pin = |text: &str| crate::collaboration::identity::KeyPin::parse(text).unwrap();
    let reads = replica.app.core.reads().unwrap();
    let session = replica.target().session;
    assert_eq!(
        super::member_person(&reads, session, first).unwrap(),
        ("Ben".to_owned(), Some(pin(OTHER_PIN)))
    );
    assert_eq!(
        super::member_person(&reads, session, second).unwrap(),
        ("Ben".to_owned(), Some(pin(&third_pin)))
    );
    drop(reads);
    let status = replica
        .app
        .replica_status(&specification_id)
        .unwrap()
        .unwrap();
    let bens: Vec<_> = status
        .people
        .iter()
        .filter(|person| person.person.label == "Ben")
        .map(|person| person.pin)
        .collect();
    assert_eq!(bens, vec![Some(pin(OTHER_PIN)), Some(pin(&third_pin))]);
    let host = status
        .people
        .iter()
        .find(|person| person.role == super::ReplicaRole::Owner);
    assert_eq!(host.and_then(|host| host.pin), Some(pin(HOST_PIN)));
}

#[test]
fn a_post_whose_resends_stopped_shows_not_sent_and_can_be_retried() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let message = replica.reply(conversation, "Add the export step.");
    assert!(replica.follow());
    let first = replica.outbox()[0].op;
    settle_exhausted_resends(
        &replica.app.core,
        replica.target(),
        &failed(first, ErrorCategory::StorageUnavailable),
    )
    .unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Rejected)
    );
    assert!(replica.outbox().is_empty());

    replica.app.retry_message(&message).unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Pending)
    );
    let outbox = replica.outbox();
    assert_eq!(outbox.len(), 1);
    assert_ne!(outbox[0].op, first);
}

#[test]
fn retry_sends_a_rejected_post_again_under_a_new_operation() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, host_message) = replica.host_discussion();
    let message = replica.reply(conversation, "Add the export step.");
    // Only a rejected own message can be retried.
    assert!(matches!(
        replica.app.retry_message(&uuid().to_string()),
        Err(crate::WorkbenchError::Unavailable(_))
    ));
    assert!(matches!(
        replica.app.retry_message(&host_message.to_string()),
        Err(crate::WorkbenchError::Conflict(_))
    ));
    assert!(replica.follow());
    assert!(matches!(
        replica.app.retry_message(&message),
        Err(crate::WorkbenchError::Conflict(_))
    ));
    let first = replica.outbox()[0].op;
    settle_receipt(
        &replica.app.core,
        replica.target(),
        &failed(first, ErrorCategory::OperationConflict),
    )
    .unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Rejected)
    );

    replica.app.retry_message(&message).unwrap();
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Pending)
    );
    let outbox = replica.outbox();
    assert_eq!(outbox.len(), 1);
    assert_ne!(outbox[0].op, first);
    assert_eq!(outbox[0].kind, CommandKind::PostMessage);
    assert_eq!(
        outbox[0]
            .input
            .get("message")
            .and_then(|value| value.as_str()),
        Some(message.as_str())
    );
    let refusal: Option<String> = replica.query(
        "SELECT refusal FROM replica_sent WHERE local_key=?1",
        &format!("message:{message}"),
    );
    assert_eq!(refusal, None);
    assert!(!replica.follow());
}

#[test]
fn only_the_host_deletes_a_shared_discussion() {
    let mut replica = Replica::new("editor");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let conversation = conversation.to_string();
    assert!(
        !replica
            .app
            .read_conversation(&conversation)
            .unwrap()
            .may_delete
    );
    assert!(matches!(
        replica.app.preview_discussion_deletion(&conversation),
        Err(crate::WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        replica.app.delete_discussion(&conversation, "any token"),
        Err(crate::WorkbenchError::Conflict(_))
    ));
    let messages: i64 = replica.query(
        "SELECT count(*) FROM messages WHERE conversation_id=?1",
        &conversation,
    );
    assert_eq!(messages, 1);
}

#[test]
fn a_viewer_post_is_rejected_locally_and_never_sent() {
    let mut replica = Replica::new("viewer");
    replica.joined();
    let (conversation, _) = replica.host_discussion();
    let message = replica.reply(conversation, "Can I add this?");
    assert!(!replica.follow());
    assert_eq!(
        replica.message(&message),
        ("self".into(), MessageSync::Rejected)
    );
    assert!(replica.outbox().is_empty());
    let refusal: Option<String> = replica.query(
        "SELECT refusal FROM replica_sent WHERE local_key=?1",
        &format!("message:{message}"),
    );
    assert!(refusal.is_some());
}

/// SCN-350 and SCN-351 on a guest: an "Only me" discussion of a joined specification is never
/// sent to the host, its composer offers Ask only, a message to your agent there asks for an
/// answer instead of edits, and the guest may delete it.
#[test]
fn a_guests_only_me_discussion_stays_local_and_refuses_edits() {
    use crate::agent::SubmitRequest;
    use crate::conversations::ComposerRecipient;
    use crate::conversations::{AgentModeUnavailableReason, DiscussionOwner, DiscussionVisibility};
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let app = &replica.app;
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    assert!(
        app.composer_state_for_draft(&draft.id)
            .unwrap()
            .offers_visibility_choice
    );
    let draft = app
        .set_draft_visibility(&draft.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "Just for me")
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert!(!replica.follow());
    assert!(replica.outbox().is_empty());
    assert_eq!(
        app.composer_state(&posted.conversation_id)
            .unwrap()
            .agent_mode_unavailable,
        Some(AgentModeUnavailableReason::SharedDiscussionRequired)
    );

    let reply = app
        .start_reply_draft(&posted.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, &reply.title, "Change the scope")
        .unwrap();
    let answered = app.submit_and_act(SubmitRequest {
        draft_id: reply.id.clone(),
        draft_revision: reply.revision,
        submission_id: uuid::Uuid::new_v4().to_string(),
        content_digest: files::digest(reply.body.as_bytes()),
        to: ComposerRecipient::OwnAgent,
        answer_only: false,
        choice: None,
        refinement_id: None,
    });
    assert!(
        !matches!(answered, Err(WorkbenchError::SharedDiscussionRequired(_))),
        "{answered:?}"
    );
    assert!(!replica.follow());
    assert!(replica.outbox().is_empty());
    assert_eq!(
        app.composer_state(&posted.conversation_id)
            .unwrap()
            .audience,
        crate::conversations::DiscussionAudience::Solo
    );
    assert!(
        app.read_conversation(&posted.conversation_id)
            .unwrap()
            .may_delete
    );
    assert!(
        app.preview_discussion_deletion(&posted.conversation_id)
            .is_ok()
    );
}

/// Binds the fixture's specification as an active Editor's replica of a new session.
pub(crate) fn bind_editor_replica(fixture: &ProposalFixture, app: &Workbench) -> WireUuid {
    let session = uuid();
    {
        let state = app.writer().unwrap();
        let (root, identity) = files::canonical_directory(&fixture.root.join("spec")).unwrap();
        let project_id = crate::projects::register_project(
            &state.store,
            &root,
            &identity,
            "Host project",
            ProjectTrust::Trusted,
        )
        .unwrap();
        let target = LinkTarget {
            session,
            epoch: uuid(),
            member: uuid(),
            host_pin: HOST_PIN.into(),
            host_name: "Host".into(),
            data_address: "127.0.0.1:1".parse().unwrap(),
            role: "editor".into(),
        };
        state
            .store
            .connection
            .execute(
                "INSERT INTO replica_bindings(specification_id,project_id,session,link_target,host_label,role,state)
                 VALUES(?1,?2,?3,?4,'Ana','editor','active')",
                params![
                    fixture.specification_id,
                    project_id,
                    session.to_string(),
                    serde_json::to_string(&target).unwrap()
                ],
            )
            .unwrap();
    }
    session
}

/// The input of the replica's one queued command for `session`.
pub(crate) fn queued_input(fixture: &ProposalFixture, session: WireUuid) -> serde_json::Value {
    let (kind, input): (String, String) = fixture
        .database()
        .query_row(
            "SELECT kind,input FROM replica_outbox WHERE session=?1",
            [session.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        CommandKind::from_name(&kind),
        Some(CommandKind::PublishProposal)
    );
    serde_json::from_str(&input).unwrap()
}

#[test]
fn a_replica_agent_edit_is_sent_to_the_host_and_writes_no_file() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let session = bind_editor_replica(&fixture, &app);
    let readme = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
    let proposal = fixture.propose(&app);
    fixture.accept(&app, &proposal).unwrap();

    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        readme
    );
    let input = queued_input(&fixture, session);
    assert_eq!(input["proposal"], proposal.summary.proposal_id.as_str());
    assert_eq!(input["edits"].as_array().unwrap().len(), 2);
    let operations: i64 = fixture
        .database()
        .query_row("SELECT count(*) FROM source_operations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(operations, 0);
}

/// SPEC-016 DD-10: a replica's added and deleted files are sent with their kinds (an added file
/// without a base, a deleted file without text); a modified file travels without a kind.
#[test]
fn a_replica_agent_edit_sends_added_and_deleted_files_with_their_kinds() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let session = bind_editor_replica(&fixture, &app);
    let proposal = fixture.propose_workspace(&app, |workspace| {
        std::fs::write(workspace.join("notes.md"), "# Notes\n").unwrap();
        std::fs::write(workspace.join("README.md"), "# Revised\n").unwrap();
        std::fs::remove_file(workspace.join("rules.yaml")).unwrap();
    });
    fixture.accept(&app, &proposal).unwrap();

    assert!(fixture.root.join("spec/rules.yaml").exists());
    assert!(!fixture.root.join("spec/notes.md").exists());
    let input = queued_input(&fixture, session);
    assert_eq!(
        input["edits"],
        serde_json::json!([
            {"relative_path": "README.md",
             "base_digest": files::digest("# Original\r\nCafé 🚀\r\n".as_bytes()),
             "after_source": "# Revised\n"},
            {"relative_path": "notes.md", "kind": "Added", "after_source": "# Notes\n"},
            {"relative_path": "rules.yaml", "kind": "Deleted",
             "base_digest": files::digest(b"enabled: false\n")},
        ])
    );
}

#[test]
fn the_replica_upgrade_adds_its_tables_and_keeps_existing_rows() {
    let root = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-replica-upgrade-{}", uuid::Uuid::new_v4()));
    let specification = root.join("spec");
    std::fs::create_dir_all(&specification).unwrap();
    std::fs::write(specification.join("README.md"), "# Plan\n").unwrap();
    let state = root.join("state");
    let specification_id = {
        let app = Workbench::new(state.to_str().unwrap()).unwrap();
        app.open_specification(specification.to_str().unwrap())
            .unwrap()
            .id
    };
    // The same store without the replica tables, as schema 21 had it, then the replica steps
    // (schema 22, 24 and 26) in one transaction. Only these steps run again: the other steps are
    // not repeatable over their own upgraded tables, and a real schema 21 store never has them.
    {
        let database = rusqlite::Connection::open(state.join("workbench.sqlite")).unwrap();
        database
            .execute_batch(
                "DROP TABLE replica_checkouts;
                 DROP TABLE replica_sent; DROP TABLE replica_outbox; DROP TABLE replica_files;
                 DROP TABLE replica_members; DROP TABLE replica_bindings;",
            )
            .unwrap();
        let transaction = database.unchecked_transaction().unwrap();
        crate::collaboration::replica::upgrade_to_22(&transaction).unwrap();
        crate::collaboration::replica::upgrade_to_24(&transaction).unwrap();
        crate::collaboration::replica::upgrade_to_26(&transaction).unwrap();
        transaction.commit().unwrap();
    }
    let app = Workbench::new(state.to_str().unwrap()).unwrap();
    let reads = app.core.reads().unwrap();
    let version: i64 = reads
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, crate::storage::SCHEMA_VERSION);
    let tables: i64 = reads
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN
             ('replica_bindings','replica_members','replica_files','replica_outbox','replica_sent',
              'replica_checkouts')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 6);
    let kept: i64 = reads
        .query_row(
            "SELECT count(*) FROM specifications WHERE id=?1",
            [&specification_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1);
    drop(reads);
    drop(app);
    let _ = std::fs::remove_dir_all(&root);
}

/// D16: only a checkout of the host's repository (same root commit) can be linked; the linked
/// checkout becomes the replica's agent code context through the same repository resolution
/// the capture uses instead of the replica folder.
#[test]
fn a_linked_checkout_must_be_the_hosts_repository_and_becomes_the_agents_code_context() {
    use crate::agent::repository::RepositoryContext;
    use crate::conversations::DiscussionOwner;
    use crate::test_support::git;

    let checkouts = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-checkouts-{}", uuid::Uuid::new_v4()));
    let same = checkouts.join("same");
    let identity = git::repository(
        &same,
        &[(".specs/plan/README.md", "# Plan\n"), ("src/lib.rs", "")],
    );
    let other = checkouts.join("other");
    git::repository(&other, &[("README.md", "# Other\n")]);
    let plain = checkouts.join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let mut replica = Replica::new("editor");
    let specification_id = replica.joined_sharing(Some(identity));
    let app = &replica.app;
    let owner = DiscussionOwner::specification(&specification_id);
    let replica_root = RepositoryContext::resolve_owner(&app.core, &owner)
        .unwrap()
        .root;

    let refused = app.link_replica_checkout(&specification_id, other.to_str().unwrap());
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    let refused = app.link_replica_checkout(&specification_id, plain.to_str().unwrap());
    assert!(
        matches!(refused, Err(WorkbenchError::InvalidInput(_))),
        "{refused:?}"
    );
    let status = app.replica_status(&specification_id).unwrap().unwrap();
    assert!(status.host_shares_repository);
    assert_eq!(status.linked_checkout, None);

    // Any folder in the checkout of a trusted local project links its repository root.
    app.add_project(same.to_str().unwrap(), "Same", ProjectTrust::Trusted)
        .unwrap();
    app.link_replica_checkout(&specification_id, same.join("src").to_str().unwrap())
        .unwrap();
    let canonical = crate::platform::canonicalize(&same).unwrap();
    let status = app.replica_status(&specification_id).unwrap().unwrap();
    assert_eq!(
        status.linked_checkout.as_deref(),
        Some(files::path_string(&canonical).unwrap().as_str())
    );
    // The capture's resolution: the specification's locator, then the live repository.
    let specification = crate::specification(&app.core.catalog(), &specification_id).unwrap();
    let locator =
        RepositoryContext::registered_project(&app.core.reads().unwrap(), &specification_id)
            .unwrap();
    let context =
        RepositoryContext::resolve(locator, std::path::Path::new(&specification.path)).unwrap();
    assert_eq!(context.root, canonical);
    assert_eq!(context.working_directory, canonical);
    context.verify().unwrap();
    assert_eq!(
        RepositoryContext::resolve_owner(&app.core, &owner)
            .unwrap()
            .root,
        canonical
    );
    assert_ne!(canonical, replica_root);
    let _ = std::fs::remove_dir_all(&checkouts);
}

/// A joined specification without a linked checkout is its own repository root, whatever `.git`
/// sits above PeerSpec's data directory (an empty `.git` in a home folder once made the whole
/// home the agent's repository); its project's discussions start in the same folder.
#[test]
fn a_replica_without_a_checkout_never_takes_a_git_root_above_its_folder() {
    use crate::agent::repository::RepositoryContext;
    use crate::conversations::DiscussionOwner;

    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let app = &replica.app;
    // An empty folder, and then a real repository marker, above the replica's project folder.
    std::fs::create_dir(replica.root.join(".git")).unwrap();
    let project_id: String = app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT project_id FROM replica_bindings WHERE specification_id=?1",
            [&specification_id],
            |row| row.get(0),
        )
        .unwrap();
    let project_folder = {
        let reads = app.core.reads().unwrap();
        let path: String = reads
            .query_row(
                "SELECT path FROM projects WHERE id=?1",
                [&project_id],
                |row| row.get(0),
            )
            .unwrap();
        crate::platform::canonicalize(std::path::Path::new(&path)).unwrap()
    };
    for marker in [false, true] {
        if marker {
            std::fs::write(replica.root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        let specification = DiscussionOwner::specification(&specification_id);
        let context = RepositoryContext::resolve_owner(&app.core, &specification).unwrap();
        assert_eq!(context.root, project_folder, "marker: {marker}");
        context.verify().unwrap();
        let project = DiscussionOwner::project(&project_id);
        let context = RepositoryContext::resolve_owner(&app.core, &project).unwrap();
        assert_eq!(context.root, project_folder, "marker: {marker}");
        assert_eq!(context.working_directory, project_folder);
    }
}

/// A host that shares no repository leaves nothing to link and suggests nothing.
#[test]
fn without_the_hosts_repository_no_checkout_can_be_linked() {
    let mut replica = Replica::new("viewer");
    let specification_id = replica.joined();
    let app = &replica.app;
    assert!(
        !app.replica_status(&specification_id)
            .unwrap()
            .unwrap()
            .host_shares_repository
    );
    assert_eq!(
        guest_code(&replica, &mut RepositoryIdentities::default()).local,
        LocalCode::missing(CheckoutMissing::NoRepositoryShared, Vec::new())
    );
    let refused = app.link_replica_checkout(&specification_id, replica.root.to_str().unwrap());
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
}

/// The project trust gate (D39) applies to a linked checkout (D16): a folder that is no opened
/// local project's checkout, or only an untrusted one's, cannot be linked; a linked checkout's
/// agents are refused once its project is untrusted or closed, and again allowed when trusted.
#[test]
fn a_linked_checkout_goes_through_the_project_trust_gate() {
    use crate::projects::require_trusted_specification;
    use crate::test_support::git;
    let checkouts = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-checkout-trust-{}", uuid::Uuid::new_v4()));
    let same = checkouts.join("same");
    let identity = git::repository(&same, &[(".specs/plan/README.md", "# Plan\n")]);
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined_sharing(Some(identity));
    let app = &replica.app;
    let path = same.to_str().unwrap();
    let not_trusted = |result: Result<(), WorkbenchError>| {
        assert!(
            matches!(result, Err(WorkbenchError::ProjectNotTrusted(_))),
            "{result:?}"
        );
    };
    let gate = || require_trusted_specification(&app.core.reads().unwrap(), &specification_id);

    // Not a registered project: refused, nothing linked.
    not_trusted(app.link_replica_checkout(&specification_id, path));
    let project_id = app
        .add_project(path, "Same", ProjectTrust::Untrusted)
        .unwrap()
        .project_id;
    // Registered but untrusted: refused, nothing linked.
    not_trusted(app.link_replica_checkout(&specification_id, path));
    let status = app.replica_status(&specification_id).unwrap().unwrap();
    assert_eq!(status.linked_checkout, None);
    gate().unwrap();

    app.set_project_trust(&project_id, ProjectTrust::Trusted)
        .unwrap();
    app.link_replica_checkout(&specification_id, path).unwrap();
    gate().unwrap();
    // Withdrawing trust refuses the joined specification's agents, as for the project's own.
    app.set_project_trust(&project_id, ProjectTrust::Untrusted)
        .unwrap();
    not_trusted(gate());
    app.set_project_trust(&project_id, ProjectTrust::Trusted)
        .unwrap();
    gate().unwrap();
    // A checkout linked before schema 26 names no project and is refused until linked again.
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE replica_checkouts SET project_id=NULL WHERE specification_id=?1",
            [&specification_id],
        )
        .unwrap();
    not_trusted(gate());
    app.link_replica_checkout(&specification_id, path).unwrap();
    gate().unwrap();
    // Closing the project refuses too.
    let generation = app
        .core
        .catalog()
        .projects
        .iter()
        .find(|project| project.id == project_id)
        .unwrap()
        .catalog_generation;
    app.remove_project(&project_id, generation).unwrap();
    not_trusted(gate());
    let _ = std::fs::remove_dir_all(&checkouts);
}

/// What the guest's code watch finds for the fixture's replica, with identities remembered in
/// `identities` as the watch does.
fn guest_code(replica: &Replica, identities: &mut RepositoryIdentities) -> GuestCheckout {
    guest_checkout(
        &replica.app.core,
        replica.target().session,
        identities,
        &crate::Cancellation::new(),
    )
    .unwrap()
}

/// Without a usable link the guest's code watch links the one trusted local project of the
/// host's repository by itself (D16), says why when there is none, never guesses between several
/// checkouts and keeps a chosen link while it can be used.
#[test]
fn the_guests_checkout_is_linked_automatically_by_repository_identity() {
    use crate::collaboration::local_code::LocalCheckout;
    use crate::test_support::git;
    let checkouts = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-auto-link-{}", uuid::Uuid::new_v4()));
    let same = checkouts.join("same");
    let identity = git::repository(&same, &[(".specs/plan/README.md", "# Plan\n")]);
    let other = checkouts.join("other");
    git::repository(&other, &[(".specs/x/README.md", "# X\n")]);
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined_sharing(Some(identity));
    let mut identities = RepositoryIdentities::default();
    let linked = |replica: &Replica| {
        replica
            .app
            .replica_status(&specification_id)
            .unwrap()
            .unwrap()
            .linked_checkout
    };
    let canonical = |path: &std::path::Path| {
        files::path_string(&crate::platform::canonicalize(path).unwrap()).unwrap()
    };
    let ready_in = |found: &GuestCheckout| match &found.local.checkout {
        LocalCheckout::Ready { project_id, .. } => project_id.clone(),
        other => panic!("no checkout: {other:?}"),
    };

    assert_eq!(
        guest_code(&replica, &mut identities).local.checkout,
        LocalCheckout::Missing {
            reason: CheckoutMissing::NoMatchingProject
        }
    );

    // Another repository is never a candidate; an untrusted checkout is named but not linked.
    replica
        .app
        .add_project(other.to_str().unwrap(), "Other", ProjectTrust::Trusted)
        .unwrap();
    let project_id = replica
        .app
        .add_project(same.to_str().unwrap(), "Same", ProjectTrust::Untrusted)
        .unwrap()
        .project_id;
    let found = guest_code(&replica, &mut identities);
    assert_eq!(
        found.local.checkout,
        LocalCheckout::Missing {
            reason: CheckoutMissing::Untrusted {
                project_id: project_id.clone(),
                project_label: "Same".into(),
            }
        }
    );
    assert_eq!(
        found.local.candidates.len(),
        1,
        "{:?}",
        found.local.candidates
    );
    assert!(!found.local.candidates[0].trusted);
    assert_eq!(linked(&replica), None);

    // Trusted, it is linked by itself and read as the agents' checkout.
    replica
        .app
        .set_project_trust(&project_id, ProjectTrust::Trusted)
        .unwrap();
    let found = guest_code(&replica, &mut identities);
    assert_eq!(
        found.local.checkout,
        LocalCheckout::Ready {
            project_id: project_id.clone(),
            project_label: "Same".into(),
            root: canonical(&same),
            agent_running: false,
        }
    );
    assert_eq!(found.local.worktrees.len(), 1);
    assert!(found.local.worktrees[0].current);
    assert_eq!(
        found.local.worktrees[0].project_id,
        Some(project_id.clone())
    );
    assert!(!found.local.has_remote);
    assert_eq!(linked(&replica), Some(canonical(&same)));

    // A second trusted checkout of the repository does not move a usable link.
    let second = checkouts.join("second");
    git::run(
        &same,
        &["worktree", "add", "--detach", second.to_str().unwrap()],
    );
    let second_id = replica
        .app
        .add_project(second.to_str().unwrap(), "Second", ProjectTrust::Trusted)
        .unwrap()
        .project_id;
    let found = guest_code(&replica, &mut identities);
    assert_eq!(ready_in(&found), project_id);
    assert_eq!(found.local.candidates.len(), 2);
    assert_eq!(found.local.worktrees.len(), 2);

    // Without a link, two trusted checkouts are never guessed between: the person chooses.
    replica
        .app
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "DELETE FROM replica_checkouts WHERE specification_id=?1",
            [&specification_id],
        )
        .unwrap();
    assert_eq!(
        guest_code(&replica, &mut identities).local.checkout,
        LocalCheckout::Missing {
            reason: CheckoutMissing::SeveralCheckouts
        }
    );
    replica
        .app
        .link_replica_checkout(&specification_id, second.to_str().unwrap())
        .unwrap();
    assert_eq!(ready_in(&guest_code(&replica, &mut identities)), second_id);

    // Its project closed, the one remaining checkout takes its place.
    let close = |id: &str| {
        let generation = replica
            .app
            .core
            .catalog()
            .projects
            .iter()
            .find(|project| project.id == id)
            .unwrap()
            .catalog_generation;
        replica.app.remove_project(id, generation).unwrap();
    };
    close(&second_id);
    assert_eq!(ready_in(&guest_code(&replica, &mut identities)), project_id);
    assert_eq!(linked(&replica), Some(canonical(&same)));

    // With none left, the closed checkout is named.
    close(&project_id);
    assert_eq!(
        guest_code(&replica, &mut identities).local.checkout,
        LocalCheckout::Missing {
            reason: CheckoutMissing::CheckoutClosed
        }
    );
    let _ = std::fs::remove_dir_all(&checkouts);
}

/// The local specification in the linked checkout with the shared specification's folder name is
/// a copy of the host's: read only, so agent edits and accepted suggestions are refused there;
/// other specifications of the checkout and the replica itself are not.
#[test]
fn the_shared_specifications_copy_in_the_linked_checkout_is_read_only() {
    use crate::conversations::{
        AgentModeUnavailableReason, DiscussionVisibility, agent_mode_unavailable,
    };
    use crate::test_support::git;
    let checkouts = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-shared-copy-{}", uuid::Uuid::new_v4()));
    let same = checkouts.join("same");
    let identity = git::repository(
        &same,
        &[
            (".specs/shared-plan/README.md", "# Plan\n"),
            (".specs/other/README.md", "# Other\n"),
        ],
    );
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined_sharing(Some(identity));
    let app = &replica.app;
    let added = app
        .add_project(same.to_str().unwrap(), "Same", ProjectTrust::Trusted)
        .unwrap();
    let local = |folder: &str| {
        added
            .catalog
            .projects
            .iter()
            .find(|project| project.id == added.project_id)
            .unwrap()
            .specifications
            .iter()
            .find(|specification| specification.path.ends_with(folder))
            .unwrap()
            .id
            .clone()
    };
    let (copy, other) = (local("shared-plan"), local("other"));
    let copy_of = |id: &str| {
        app.shared_copy(id)
            .unwrap()
            .map(|copy| copy.specification_id)
    };

    // Not linked yet: nothing is a copy.
    assert_eq!(copy_of(&copy), None);
    app.link_replica_checkout(&specification_id, same.to_str().unwrap())
        .unwrap();
    assert_eq!(copy_of(&copy), Some(specification_id.clone()));
    assert_eq!(copy_of(&other), None);
    assert_eq!(copy_of(&specification_id), None);

    let reads = app.core.reads().unwrap();
    assert_eq!(
        agent_mode_unavailable(&reads, Some(&copy), DiscussionVisibility::Everyone).unwrap(),
        Some(AgentModeUnavailableReason::SharedSpecificationCopy)
    );
    assert_eq!(
        agent_mode_unavailable(&reads, Some(&other), DiscussionVisibility::Everyone).unwrap(),
        None
    );
    let refused = super::checkout::require_not_shared_copy(&reads, &copy);
    assert!(
        matches!(refused, Err(WorkbenchError::Conflict(_))),
        "{refused:?}"
    );
    super::checkout::require_not_shared_copy(&reads, &other).unwrap();
    drop(reads);
    // An edit turn in the copy is refused at admission, before anything runs (SPEC-035 D16).
    app.configure_agent(crate::preferences::InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: crate::agent::ProviderKind::Fake,
            model_id: "fake-model".into(),
        },
        reasoning_effort: "standard".into(),
    })
    .unwrap();
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&copy),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "Shall we rename it?")
        .unwrap();
    let conversation_id = app
        .submit_message(&saved.id, saved.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id;
    let trigger = app.latest_human_message(&conversation_id).unwrap().unwrap();
    let edit = app.begin_agent_action(
        &conversation_id,
        &uuid::Uuid::new_v4().to_string(),
        app.read_conversation(&conversation_id)
            .unwrap()
            .message_version,
        &trigger.id,
        crate::agent::AgentActionIntent::RequestEdit,
        None,
    );
    assert!(
        matches!(&edit, Err(WorkbenchError::Conflict(reason)) if reason.contains("read only")),
        "{edit:?}"
    );
    let _ = std::fs::remove_dir_all(&checkouts);
}

/// REQ-118.3/.5: someone else's presence change is announced as `PresenceChanged` without a
/// read and never as `ShareChanged`; the host's echo of this person's own presence reads and
/// announces nothing.
#[test]
fn the_echo_of_own_presence_reads_and_announces_nothing() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let own = replica.target().member;
    let entry = |member: Option<WireUuid>, file: &str| PresenceEntry {
        member,
        file: Some(file.into()),
        repository: None,
        activity: None,
        typing: None,
    };
    let core = &replica.app.core;
    let notices = |after: u64| {
        let notices = core.changes().notices_after(after);
        let presence = notices
            .iter()
            .filter(|notice| {
                matches!(&notice.kind, crate::ChangeKind::PresenceChanged {
                    specification_id: changed, ..
                } if changed == &specification_id)
            })
            .count();
        let share = notices
            .iter()
            .filter(|notice| matches!(&notice.kind, crate::ChangeKind::ShareChanged { .. }))
            .count();
        (presence, share)
    };
    let before = core.store_accesses();

    let cursor = core.changes().latest_sequence();
    replica
        .sink
        .presence(vec![entry(None, "a.md"), entry(Some(own), "x.md")]);
    assert_eq!(notices(cursor), (1, 0));

    let cursor = core.changes().latest_sequence();
    replica
        .sink
        .presence(vec![entry(None, "a.md"), entry(Some(own), "y.md")]);
    assert_eq!(notices(cursor), (0, 0));

    replica
        .sink
        .presence(vec![entry(None, "b.md"), entry(Some(own), "y.md")]);
    assert_eq!(notices(cursor), (1, 0));
    assert_eq!(core.store_accesses(), before);
}

/// REQ-118.3: a guest's presence is read from memory: the host and the other members by device
/// key pin, and this person's own entry from its own state rather than the host's echo. A member
/// the host lists before its admission was applied is named once it is.
#[test]
fn the_guest_presence_names_everyone_from_memory() {
    let mut replica = Replica::new("editor");
    let specification_id = replica.joined();
    let own = replica.target().member;
    let other = uuid();
    let core = Arc::clone(&replica.app.core);
    let entry = |member: Option<WireUuid>, file: &str| PresenceEntry {
        member,
        file: Some(file.into()),
        repository: None,
        activity: None,
        typing: None,
    };
    let person = |pin: &str, is_self: bool, is_host: bool, file: &str| PresencePerson {
        pin: KeyPin::parse(pin).unwrap(),
        is_self,
        is_host,
        open_file: Some(file.into()),
        repository: None,
        activity: None,
        typing: None,
    };
    let latest_presence = |after: u64| {
        core.changes()
            .notices_after(after)
            .into_iter()
            .filter_map(|notice| match notice.kind {
                crate::ChangeKind::PresenceChanged {
                    specification_id: changed,
                    version,
                } if changed == specification_id => Some(version),
                _ => None,
            })
            .last()
    };
    // Not connected: nobody is present for this device.
    assert_eq!(replica.sink.status.presence_status(), None);
    let cursor = core.changes().latest_sequence();
    replica.sink.link_state(LinkState::Connected);
    assert!(latest_presence(cursor).is_some());

    let before = core.store_accesses();
    assert!(
        replica
            .sink
            .status
            .set_file(Some("mine.md".into()))
            .is_some()
    );
    replica.sink.presence(vec![
        entry(None, "a.md"),
        entry(Some(own), "echo.md"),
        entry(Some(other), "b.md"),
    ]);
    let status = replica.sink.status.presence_status().unwrap();
    assert_eq!(
        status.people,
        vec![
            person(HOST_PIN, false, true, "a.md"),
            person(OWN_PIN, true, false, "mine.md"),
        ]
    );
    assert_eq!(core.store_accesses(), before);

    let cursor = core.changes().latest_sequence();
    let admitted = replica.record(
        KnownEventKind::MemberAdmitted,
        Actor::Host,
        MemberAdmittedBody {
            member: other,
            pin: OTHER_PIN.into(),
            label: "Ben".into(),
            role: "commenter".into(),
        },
    );
    replica.sink.apply(&[admitted]).unwrap();
    let status = replica.sink.status.presence_status().unwrap();
    assert_eq!(latest_presence(cursor), Some(status.version));
    assert_eq!(
        status.people,
        vec![
            person(HOST_PIN, false, true, "a.md"),
            person(OWN_PIN, true, false, "mine.md"),
            person(OTHER_PIN, false, false, "b.md"),
        ]
    );

    let cursor = core.changes().latest_sequence();
    replica
        .sink
        .link_state(LinkState::Reconnecting { attempt: 1 });
    assert!(latest_presence(cursor).is_some());
    assert_eq!(replica.sink.status.presence_status(), None);
}

/// SPEC-018 REQ-120.3, SCN-360: only an Editor of a joined specification may decide its
/// proposals; a Commenter and a Viewer see them without decisions.
#[test]
fn only_an_editor_decides_proposals_of_a_joined_specification() {
    for (role, decides) in [("editor", true), ("commenter", false), ("viewer", false)] {
        let mut replica = Replica::new(role);
        let specification_id = replica.joined();
        let reads = replica.app.core.reads().unwrap();
        assert_eq!(
            super::decides_proposals(&reads, &specification_id).unwrap(),
            decides,
            "{role}"
        );
    }
}

/// SCN-352 on the guest (SPEC-018 T8): another person's agent turn is counted on from the age it
/// arrived with; the same turn sent again with its newer age is no presence change, and its end
/// is one.
#[test]
fn a_received_agent_turn_counts_on_locally_and_its_newer_age_is_no_change() {
    let mut replica = Replica::new("editor");
    replica.joined();
    replica.sink.link_state(LinkState::Connected);
    let discussion = uuid();
    let host = |elapsed_ms: Option<u64>| PresenceEntry {
        member: None,
        file: None,
        repository: None,
        activity: elapsed_ms.map(|elapsed_ms| crate::collaboration::share::PresenceActivity {
            discussion,
            elapsed_ms,
            waiting_for_owner: false,
        }),
        typing: None,
    };
    assert!(
        replica
            .sink
            .status
            .set_presence(vec![host(Some(10_000))])
            .is_some()
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    let status = replica.sink.status.presence_status().unwrap();
    let activity = status.people[0].activity.clone().unwrap();
    assert_eq!(activity.discussion, discussion.to_string());
    assert!(activity.elapsed_ms >= 10_300, "{activity:?}");
    assert_eq!(
        replica.sink.status.set_presence(vec![host(Some(10_350))]),
        None
    );
    assert!(replica.sink.status.set_presence(vec![host(None)]).is_some());
    let status = replica.sink.status.presence_status().unwrap();
    assert_eq!(status.people[0].activity, None);
}

fn agent_note(
    message: WireUuid,
    addressed: Option<&str>,
    outcome: Option<(crate::collaboration::share::AgentOutcome, &str)>,
) -> crate::collaboration::share::AgentNote {
    use crate::collaboration::share::{AgentNote, WireAddressed, WireAgentAction, WireOutcome};
    AgentNote {
        message,
        addressed: addressed.map(|pin| WireAddressed {
            action: WireAgentAction::Ask,
            agent_owner: pin.into(),
        }),
        outcome: outcome.map(|(outcome, pin)| WireOutcome {
            outcome,
            agent_owner: pin.into(),
        }),
    }
}

/// SPEC-018 T9: the host's notes introduce its agent and carry outcomes; a request for it goes
/// out with `addressed` by key pin, and the own agent's outcome is reported once.
#[test]
fn agent_notes_introduce_agents_and_requests_and_outcomes_travel_by_pin() {
    use crate::collaboration::share::AgentOutcome;
    use crate::conversations::AgentRequestState;
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (conversation, host_message) = replica.host_discussion();
    let local = conversation.to_string();
    replica
        .sink
        .agent_notes(&[agent_note(host_message, Some(HOST_PIN), None)]);
    let introduced = replica
        .app
        .conversation_snapshot(&local)
        .unwrap()
        .introduced_agents;
    assert_eq!(introduced.len(), 1);
    assert_eq!(introduced[0].label, "Ana");

    let draft = replica
        .app
        .start_reply_draft(&local, &uuid().to_string())
        .unwrap();
    let draft = replica
        .app
        .save_draft(&draft.id, draft.revision, &draft.title, "Ana's agent, why?")
        .unwrap();
    let posted = replica
        .app
        .submit_and_act(crate::agent::SubmitRequest {
            draft_id: draft.id.clone(),
            draft_revision: draft.revision,
            submission_id: uuid().to_string(),
            content_digest: files::digest(draft.body.as_bytes()),
            to: crate::conversations::ComposerRecipient::PersonAgent {
                person_id: introduced[0].id.clone(),
            },
            answer_only: true,
            choice: None,
            refinement_id: None,
        })
        .unwrap();
    assert!(replica.follow());
    let sent = replica.outbox().pop().unwrap();
    assert_eq!(sent.kind, CommandKind::PostMessage);
    assert_eq!(sent.input["addressed"]["agent_owner"], HOST_PIN);
    assert_eq!(sent.input["addressed"]["action"], "Ask");

    let request = WireUuid::parse(&posted.message_id).unwrap();
    replica.sink.agent_notes(&[agent_note(
        request,
        Some(HOST_PIN),
        Some((AgentOutcome::Declined, HOST_PIN)),
    )]);
    let state = |replica: &Replica, message: &str| {
        replica
            .app
            .list_messages(&local, 0)
            .unwrap()
            .into_iter()
            .find(|listed| listed.id == message)
            .and_then(|listed| listed.agent_request)
            .map(|request| request.state)
    };
    assert_eq!(
        state(&replica, &posted.message_id),
        Some(AgentRequestState::Declined)
    );

    // The host asks this person's agent; declining it here is reported once.
    let asked = uuid();
    let record = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Host,
        MessagePostedBody {
            conversation,
            message: asked,
            body: "Your agent, please".into(),
            agent: None,
            replies_to: None,
        },
    );
    replica.sink.apply(&[record]).unwrap();
    replica
        .sink
        .agent_notes(&[agent_note(asked, Some(OWN_PIN), None)]);
    assert_eq!(
        state(&replica, &asked.to_string()),
        Some(AgentRequestState::Waiting)
    );
    replica
        .app
        .decline_agent_request(&asked.to_string())
        .unwrap();
    assert!(replica.follow());
    let reports: Vec<_> = replica
        .outbox()
        .into_iter()
        .filter(|command| command.kind == CommandKind::ReportAgentOutcome)
        .collect();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].input["outcome"], "Declined");
    assert!(!replica.follow(), "an outcome is reported once");
}

fn attachment_note(
    message: WireUuid,
    name: &str,
    bytes: &[u8],
) -> crate::collaboration::attachment_notes::AttachmentNote {
    use crate::collaboration::attachment_notes::{AttachmentNote, WireAttachment};
    AttachmentNote {
        message,
        attachments: vec![WireAttachment {
            id: uuid(),
            name: name.into(),
            media_type: "image/png".into(),
            bytes: bytes.len() as u64,
            width: Some(2),
            height: Some(2),
            digest: sha256(bytes),
        }],
    }
}

fn message_attachments(
    replica: &Replica,
    conversation: WireUuid,
) -> Vec<crate::attachments::Attachment> {
    replica
        .app
        .list_messages(&conversation.to_string(), 0)
        .unwrap()
        .into_iter()
        .flat_map(|message| message.attachments)
        .collect()
}

/// The host's note gives a replica message its attachments; the same note again changes nothing,
/// a different list replaces it, and a note on a message the replica lacks is skipped.
#[test]
fn attachment_notes_fill_replica_messages_and_repeat_harmlessly() {
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (conversation, message) = replica.host_discussion();
    let bytes = crate::collaboration::test_fixture::tiny_png(1);
    let note = attachment_note(message, "shot.png", &bytes);
    replica.sink.attachment_notes(&[
        note.clone(),
        attachment_note(uuid(), "elsewhere.png", &bytes),
    ]);
    let listed = message_attachments(&replica, conversation);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].name.as_str(), listed[0].media_type.as_str()),
        ("shot.png", "image/png")
    );
    assert_eq!(listed[0].id, note.attachments[0].id.to_string());
    assert_eq!(listed[0].digest, files::digest(&bytes));
    assert_eq!((listed[0].width, listed[0].height), (Some(2), Some(2)));

    replica.sink.attachment_notes(&[note]);
    assert_eq!(message_attachments(&replica, conversation), listed);

    replica
        .sink
        .attachment_notes(&[attachment_note(message, "other.png", &bytes)]);
    let after = message_attachments(&replica, conversation);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].name, "other.png");
    // The replaced record is gone with its last link.
    let records: i64 = replica
        .app
        .core
        .reads()
        .unwrap()
        .query_row("SELECT count(*) FROM attachments", [], |row| row.get(0))
        .unwrap();
    assert_eq!(records, 1);
}

/// A note names a message by its identity only: one of a discussion of another specification on
/// this device is never changed, whatever the note says.
#[test]
fn notes_change_only_messages_of_the_replicas_specification() {
    use crate::collaboration::design_notes::request_of;
    use crate::collaboration::test_fixture::{design_note, tiny_png};
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (conversation, message) = replica.host_discussion();
    let specification_of = |specification_id: &str| {
        let state = replica.app.writer().unwrap();
        let connection = &state.store.connection;
        connection
            .execute_batch("PRAGMA foreign_keys=OFF;")
            .unwrap();
        connection
            .execute(
                "UPDATE conversations SET specification_id=?1 WHERE lower(id)=?2",
                params![specification_id, conversation.to_string()],
            )
            .unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    };
    let specification_id: String = replica
        .app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT specification_id FROM conversations WHERE lower(id)=?1",
            [conversation.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let recorded = || request_of(&replica.app.core.reads().unwrap(), &message.to_string()).unwrap();
    specification_of("another-specification");
    let attachments = attachment_note(message, "screen-1.png", &tiny_png(1));
    let note = design_note(message, attachments.attachments[0].id);
    replica.sink.attachment_notes(&[attachments.clone()]);
    replica.sink.design_notes(&[note.clone()]);
    specification_of(&specification_id);
    assert!(message_attachments(&replica, conversation).is_empty());
    assert_eq!(recorded(), None);
    // Back in the replica's specification, the same notes apply.
    replica.sink.attachment_notes(&[attachments]);
    replica.sink.design_notes(&[note.clone()]);
    assert_eq!(message_attachments(&replica, conversation).len(), 1);
    assert_eq!(recorded(), Some(note.request));
}

/// Callers waiting for the same object share one request and are all released by the one
/// transfer that installs it.
#[test]
fn every_waiter_for_one_attachment_object_is_released_by_its_arrival() {
    use super::fetch::wait_for_object;
    use std::time::{Duration, Instant};
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (_, message) = replica.host_discussion();
    let bytes = crate::collaboration::test_fixture::tiny_png(11);
    let digest = sha256(&bytes);
    replica
        .sink
        .attachment_notes(&[attachment_note(message, "shot.png", &bytes)]);
    let directory = replica.app.core.directory().to_path_buf();
    let hex = digest.to_string();
    let results = std::thread::scope(|scope| {
        let waiting: Vec<_> = (0..3)
            .map(|_| {
                scope.spawn(|| {
                    wait_for_object(
                        &replica.sink.status.attachments,
                        &directory,
                        &hex,
                        Duration::from_secs(10),
                        || {},
                    )
                })
            })
            .collect();
        let started = Instant::now();
        while !replica.sink.missing_objects().contains(&digest) {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "never requested"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // The waiters may not all be waiting yet; the arrival releases those that are, and the
        // others find the stored object.
        replica.sink.store_object(&digest, bytes.clone()).unwrap();
        let waited = Instant::now();
        let results: Vec<_> = waiting
            .into_iter()
            .map(|waiter| waiter.join().unwrap())
            .collect();
        assert!(waited.elapsed() < Duration::from_secs(5));
        results
    });
    assert!(results.iter().all(Result::is_ok), "{results:?}");
}

/// A fetch waits for the link to install the object, which is stored only when its digest and
/// size match the record of a replica message; a host that does not serve it, a failed
/// verification and silence each end the wait with their own typed error.
#[test]
fn a_missing_attachment_object_is_fetched_verified_and_its_failures_are_typed() {
    use super::fetch::wait_for_object;
    use std::time::{Duration, Instant};
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (_, message) = replica.host_discussion();
    let (_, second) = replica.host_discussion();
    let bytes = crate::collaboration::test_fixture::tiny_png(7);
    let digest = sha256(&bytes);
    replica
        .sink
        .attachment_notes(&[attachment_note(message, "shot.png", &bytes)]);
    let directory = replica.app.core.directory().to_path_buf();
    let hex = digest.to_string();
    // Nothing asked for it yet: only a request lists it as missing.
    assert!(!replica.sink.missing_objects().contains(&digest));

    // One wait with the link's part played by `link` once the object is requested.
    let wait = |link: &dyn Fn()| {
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                wait_for_object(
                    &replica.sink.status.attachments,
                    &directory,
                    &hex,
                    Duration::from_secs(5),
                    || {},
                )
            });
            let started = Instant::now();
            while !replica.sink.missing_objects().contains(&digest) {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "never requested"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            link();
            waiting.join().unwrap()
        })
    };

    // Bytes that are not the object are refused and never installed; the host's refusal ends
    // the wait as not found.
    let refused = wait(&|| {
        assert_eq!(
            replica
                .sink
                .store_object(&digest, b"not the object".to_vec()),
            Err(ReplicaFailure::Invalid)
        );
        replica.sink.object_unavailable(&digest);
    });
    assert!(
        matches!(refused, Err(WorkbenchError::NotFound(_))),
        "{refused:?}"
    );
    assert!(
        !crate::storage::object_path(&directory, &hex)
            .unwrap()
            .is_file()
    );

    // The right bytes under a record of another size, and bytes no message lists, are refused.
    let other = crate::collaboration::test_fixture::tiny_png(8);
    let mut lying = attachment_note(second, "lie.png", &other);
    lying.attachments[0].bytes += 1;
    replica.sink.attachment_notes(&[lying]);
    assert_eq!(
        replica.sink.store_object(&sha256(&other), other.clone()),
        Err(ReplicaFailure::Invalid)
    );
    let stray = b"stray".to_vec();
    assert_eq!(
        replica.sink.store_object(&sha256(&stray), stray),
        Err(ReplicaFailure::Invalid)
    );

    // Silence ends in Unavailable.
    let silent = wait_for_object(
        &replica.sink.status.attachments,
        &directory,
        &hex,
        Duration::from_millis(100),
        || {},
    );
    assert!(
        matches!(silent, Err(WorkbenchError::Unavailable(_))),
        "{silent:?}"
    );

    // The right object installs, and the waiter is released.
    let fetched = wait(&|| {
        replica.sink.store_object(&digest, bytes.clone()).unwrap();
    });
    assert!(fetched.is_ok(), "{fetched:?}");
    assert_eq!(
        std::fs::read(crate::storage::object_path(&directory, &hex).unwrap()).unwrap(),
        bytes
    );
    assert!(!replica.sink.missing_objects().contains(&digest));

    // The workbench serves the installed object without any link.
    let served = replica.app.attachment_object(&hex).unwrap();
    assert_eq!(served.media_type, "image/png");
    assert_eq!(std::fs::read(served.path).unwrap(), bytes);
}

/// Without a running link the object of a replica message is `Unavailable` (the route answers
/// 503), and a digest no message lists is `NotFound` (404).
#[test]
fn a_replica_attachment_without_a_link_is_unavailable_and_an_unlisted_digest_not_found() {
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (_, message) = replica.host_discussion();
    let bytes = crate::collaboration::test_fixture::tiny_png(9);
    replica
        .sink
        .attachment_notes(&[attachment_note(message, "shot.png", &bytes)]);
    let unavailable = replica
        .app
        .attachment_object(&files::digest(&bytes))
        .unwrap_err();
    assert!(
        matches!(unavailable, WorkbenchError::Unavailable(_)),
        "{unavailable:?}"
    );
    let unlisted = replica
        .app
        .attachment_object(&files::digest(b"unlisted"))
        .unwrap_err();
    assert!(
        matches!(unlisted, WorkbenchError::NotFound(_)),
        "{unlisted:?}"
    );
}

/// A guest does not send attachments yet: a draft of a discussion visible to everyone in a joined
/// specification refuses a file with `Unavailable` and stores nothing; a draft visible only to
/// the guest takes it, and the reason is readable ahead of time.
#[test]
fn a_guests_shared_discussion_refuses_attachments_and_an_only_me_discussion_takes_them() {
    use crate::attachments::{AttachmentsUnavailableReason, unavailable};
    use crate::conversations::{DiscussionOwner, DiscussionVisibility};
    let mut replica = Replica::new("commenter");
    let specification_id = replica.joined();
    let (conversation, _) = replica.host_discussion();
    let app = &replica.app;
    let png = crate::collaboration::test_fixture::tiny_png(3);

    let reply = app
        .start_reply_draft(&conversation.to_string(), &uuid().to_string())
        .unwrap();
    let refused = app
        .add_draft_attachment(&reply.id, reply.revision, "shot.png", &png)
        .unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::Unavailable(_)),
        "{refused:?}"
    );
    assert!(app.read_draft(&reply.id).unwrap().attachments.is_empty());
    let reads = app.core.reads().unwrap();
    let reason = |visibility| unavailable(&reads, Some(&specification_id), visibility).unwrap();
    assert_eq!(
        reason(DiscussionVisibility::Everyone),
        Some(AttachmentsUnavailableReason::JoinedSharedDiscussion)
    );
    assert_eq!(reason(DiscussionVisibility::OnlyMe), None);
    assert_eq!(
        unavailable(&reads, None, DiscussionVisibility::Everyone).unwrap(),
        None
    );
    drop(reads);

    let private = app
        .start_chat_draft(
            &DiscussionOwner::specification(&specification_id),
            &uuid().to_string(),
        )
        .unwrap();
    let private = app
        .set_draft_visibility(&private.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    let private = app
        .add_draft_attachment(&private.id, private.revision, "shot.png", &png)
        .unwrap();
    assert_eq!(private.attachments.len(), 1);
}

/// The host's design note makes a replica message a design request once the message holds the
/// attachments its pictures name: a note before them is skipped, the same note again changes
/// nothing, and a note the design rules refuse leaves the message a plain message with its
/// attachments.
#[test]
fn design_notes_follow_attachment_notes_and_refused_ones_leave_a_plain_message() {
    use crate::collaboration::design_notes::request_of;
    use crate::collaboration::test_fixture::{design_note, tiny_png};
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (_, message) = replica.host_discussion();
    let attachments = attachment_note(message, "screen-1.png", &tiny_png(1));
    let note = design_note(message, attachments.attachments[0].id);
    let recorded = || request_of(&replica.app.core.reads().unwrap(), &message.to_string()).unwrap();

    replica.sink.design_notes(&[note.clone()]);
    assert_eq!(recorded(), None, "a note before its attachments is skipped");

    replica.sink.attachment_notes(&[attachments]);
    replica.sink.design_notes(&[note.clone()]);
    assert_eq!(recorded(), Some(note.request.clone()));
    replica.sink.design_notes(&[note.clone()]);
    assert_eq!(recorded(), Some(note.request.clone()));

    let (conversation, other) = replica.host_discussion();
    let other_attachments = attachment_note(other, "screen-1.png", &tiny_png(2));
    let mut refused = design_note(other, other_attachments.attachments[0].id);
    refused.request.places[0].evidence = "{}".into();
    replica.sink.attachment_notes(&[other_attachments]);
    replica.sink.design_notes(&[refused]);
    assert_eq!(
        request_of(&replica.app.core.reads().unwrap(), &other.to_string()).unwrap(),
        None
    );
    assert_eq!(message_attachments(&replica, conversation).len(), 1);
}

// ---- Excerpt replies and side chats (SPEC-033 REQ-259) ----

/// REQ-259.2–.4: the guest's reply carries its excerpt replies to the host, a side chat visible
/// to everyone carries its parent and excerpt, and an Only me or unposted side chat is never
/// queued. The host's record of the own message's excerpt replies changes nothing.
#[test]
fn excerpt_share_a_guests_excerpts_and_side_chat_go_to_the_host_and_private_ones_stay() {
    use crate::collaboration::share::ExcerptRepliesRecordedBody;
    use crate::conversations::DiscussionVisibility;
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (conversation, parent) = replica.host_discussion();
    let app = &replica.app;
    let parent_id = parent.to_string();
    let draft = app
        .start_reply_draft(&conversation.to_string(), &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .add_draft_excerpt_reply(&draft.id, draft.revision, &parent_id, "the scope", "Which?")
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Narrow it.")
        .unwrap();
    let reply = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    assert!(replica.follow());
    let outbox = replica.outbox();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].kind, CommandKind::PostMessage);
    assert_eq!(
        outbox[0].input["excerpt_replies"],
        serde_json::json!([{"source_message": parent_id, "excerpt": "the scope", "note": "Which?"}])
    );

    // Only me and unposted side chats are never queued.
    let side_chat = |excerpt: &str| {
        app.start_side_chat_draft(&conversation.to_string(), &parent_id, excerpt)
            .unwrap()
    };
    let private = side_chat("a private excerpt");
    assert_eq!(private.visibility, DiscussionVisibility::OnlyMe);
    let private = app
        .save_draft(&private.id, private.revision, "", "Private side question")
        .unwrap();
    app.submit_message(
        &private.id,
        private.revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .unwrap();
    let unposted = side_chat("an unposted excerpt");
    let unposted = app
        .set_draft_visibility(&unposted.id, DiscussionVisibility::Everyone)
        .unwrap();
    app.save_draft(&unposted.id, unposted.revision, "", "Not sent yet")
        .unwrap();
    assert!(!replica.follow());
    assert_eq!(replica.outbox().len(), 1);

    let shared = side_chat("the scope");
    let shared = app
        .set_draft_visibility(&shared.id, DiscussionVisibility::Everyone)
        .unwrap();
    let shared = app
        .save_draft(&shared.id, shared.revision, "", "Side question")
        .unwrap();
    let posted = app
        .submit_message(
            &shared.id,
            shared.revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    assert!(replica.follow());
    let outbox = replica.outbox();
    assert_eq!(outbox.len(), 2);
    assert_eq!(outbox[1].kind, CommandKind::CreateDiscussion);
    assert_eq!(
        outbox[1].input["conversation"],
        posted.conversation_id.as_str()
    );
    assert_eq!(
        outbox[1].input["side_chat"],
        serde_json::json!({"parent_conversation": conversation.to_string(),
                           "parent_message": parent_id, "excerpt": "the scope"})
    );
    let queued = serde_json::to_string(&outbox).unwrap();
    for hidden in [
        "a private excerpt",
        "Private side question",
        "an unposted excerpt",
        "Not sent yet",
    ] {
        assert!(!queued.contains(hidden), "{hidden} was queued");
    }

    // The host's records of the own reply keep its one excerpt reply.
    let message = WireUuid(reply.message_id.parse().unwrap());
    let posted = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Member(replica.target().member),
        MessagePostedBody {
            conversation,
            message,
            body: "Narrow it.".into(),
            agent: None,
            replies_to: None,
        },
    );
    let recorded = replica.record(
        KnownEventKind::ExcerptRepliesRecorded,
        Actor::Member(replica.target().member),
        ExcerptRepliesRecordedBody {
            message,
            first: 0,
            replies: vec![crate::collaboration::share::WireExcerptReply {
                source_message: parent,
                excerpt: "the scope".into(),
                note: "Which?".into(),
            }],
        },
    );
    // A record that left a source out (one the host never received) lists other excerpt replies
    // at the same positions; the own message still keeps its own.
    let filtered = replica.record(
        KnownEventKind::ExcerptRepliesRecorded,
        Actor::Member(replica.target().member),
        ExcerptRepliesRecordedBody {
            message,
            first: 0,
            replies: vec![crate::collaboration::share::WireExcerptReply {
                source_message: parent,
                excerpt: "another excerpt".into(),
                note: String::new(),
            }],
        },
    );
    replica.sink.apply(&[posted, recorded, filtered]).unwrap();
    let replies: i64 = replica.query(
        "SELECT COUNT(*) FROM message_excerpt_replies WHERE message_id=?1",
        &reply.message_id,
    );
    assert_eq!(replies, 1);
}

/// REQ-259.1, .3: another person's excerpt replies and side chat link arrive with their
/// messages, so the guest sees the quote cards and the side chat on the parent message, and an
/// excerpt reply of a message of another discussion is refused as invalid data.
#[test]
fn excerpt_share_another_persons_excerpt_replies_and_side_chat_link_are_applied() {
    use crate::collaboration::share::{
        ExcerptRepliesRecordedBody, SideChatLinkedBody, WireExcerptReply,
    };
    let mut replica = Replica::new("commenter");
    replica.joined();
    let (conversation, parent) = replica.host_discussion();
    let answer = uuid();
    let posted = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Host,
        MessagePostedBody {
            conversation,
            message: answer,
            body: "Narrow it.".into(),
            agent: None,
            replies_to: None,
        },
    );
    let quote = |first: u32, note: &str| ExcerptRepliesRecordedBody {
        message: answer,
        first,
        replies: vec![WireExcerptReply {
            source_message: parent,
            excerpt: "the scope".into(),
            note: note.into(),
        }],
    };
    let first = replica.record(
        KnownEventKind::ExcerptRepliesRecorded,
        Actor::Host,
        quote(0, "Which?"),
    );
    let second = replica.record(
        KnownEventKind::ExcerptRepliesRecorded,
        Actor::Host,
        quote(1, "And when?"),
    );
    replica.sink.apply(&[posted, first, second]).unwrap();
    let messages = replica
        .app
        .list_messages(&conversation.to_string(), 0)
        .unwrap();
    let quoted = messages
        .iter()
        .find(|message| message.id == answer.to_string())
        .unwrap();
    let notes: Vec<&str> = quoted
        .excerpt_replies
        .iter()
        .map(|reply| reply.note.as_str())
        .collect();
    assert_eq!(notes, ["Which?", "And when?"]);
    assert_eq!(
        quoted.excerpt_replies[0].source_message_id,
        parent.to_string()
    );

    let side = uuid();
    let side_message = uuid();
    let created = replica.record(
        KnownEventKind::DiscussionCreated,
        Actor::Host,
        DiscussionCreatedBody {
            conversation: side,
            space: Space::Specification,
            scope: Scope::Global,
            title: None,
            anchor: None,
            resolved: false,
        },
    );
    let opened = replica.record(
        KnownEventKind::MessagePosted,
        Actor::Host,
        MessagePostedBody {
            conversation: side,
            message: side_message,
            body: "Side question".into(),
            agent: None,
            replies_to: None,
        },
    );
    let linked = replica.record(
        KnownEventKind::SideChatLinked,
        Actor::Host,
        SideChatLinkedBody {
            conversation: side,
            parent_conversation: conversation,
            parent_message: parent,
            excerpt: "the scope".into(),
        },
    );
    replica.sink.apply(&[created, opened, linked]).unwrap();
    let links = replica
        .app
        .list_messages(&conversation.to_string(), 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == parent.to_string())
        .unwrap()
        .side_chats;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].conversation_id, side.to_string());

    // A side chat message quoting its parent discussion quotes another discussion: invalid.
    let foreign = replica.record(
        KnownEventKind::ExcerptRepliesRecorded,
        Actor::Host,
        ExcerptRepliesRecordedBody {
            message: side_message,
            first: 0,
            replies: vec![WireExcerptReply {
                source_message: parent,
                excerpt: "the scope".into(),
                note: String::new(),
            }],
        },
    );
    assert_eq!(replica.sink.apply(&[foreign]), Err(ReplicaFailure::Invalid));
}

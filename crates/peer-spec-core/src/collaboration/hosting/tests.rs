//! The host share domain: baseline, commands, roles, host-local disclosure and Stop sharing.
//! Sessions listen on loopback with an in-memory device identity; commands are given to the
//! authority as the transport would after authenticating a member.
use super::*;
use crate::collaboration::protocol::command::{
    CommandEnvelope, CommandKind, Receipt, ReceiptState,
};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{EventKind, EventRecord};
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest};
use crate::collaboration::share::{MemberIdentity, SessionAuthority};
use crate::collaboration::test_fixture::record_digest;
use crate::conversations::DiscussionOwner;
use serde_json::json;
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    app: Option<Workbench>,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-hosting-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Shared\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        app.set_collaboration_enabled(true).unwrap();
        app.core.shares.use_for_tests(DeviceIdentity::ephemeral());
        Self {
            root,
            app: Some(app),
            specification_id,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    /// Posts a new specification discussion as the host; returns its identity.
    fn post_discussion(&self, body: &str) -> String {
        let app = self.app();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&self.specification_id),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
        app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap()
            .conversation_id
    }

    fn share(&self, include_existing_discussions: bool) -> ShareStatus {
        self.app()
            .share_specification(
                &self.specification_id,
                ShareOptions {
                    general_access: GeneralAccess::PeopleWithAccess,
                    join_mode: JoinMode::Secured,
                    auto_apply: true,
                    host_label: "Alex".into(),
                    include_existing_discussions,
                },
            )
            .unwrap()
    }

    fn active(&self) -> Arc<ActiveShare> {
        self.app().core.shares.live(&self.specification_id).unwrap()
    }

    fn records(&self) -> Vec<EventRecord> {
        let share = self.active();
        share.authority.events_after(None, 1000).unwrap()
    }

    fn kinds(&self) -> Vec<KnownEventKind> {
        kinds(&self.records())
    }

    /// A member with `role` and access to the specification.
    fn member(&self, role: MemberRole) -> MemberIdentity {
        let mut bytes = [0; 32];
        bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
        let pin = KeyPin::from(bytes);
        self.active().authority.set_access(
            pin,
            Some(Access {
                label: "Ana".into(),
                role,
            }),
        );
        MemberIdentity {
            member: WireUuid(uuid::Uuid::new_v4()),
            pin,
            label: "Ana".into(),
            role,
        }
    }

    fn command(&self, kind: CommandKind, input: serde_json::Value) -> CommandEnvelope {
        let share = self.active();
        CommandEnvelope {
            v: ProtocolVersion,
            session: share.authority.session,
            epoch: share.authority.epoch,
            op: WireUuid(uuid::Uuid::new_v4()),
            kind,
            membership_version: Sequence(1),
            expected_version: None,
            expected_digest: None,
            input: input.as_object().unwrap().clone(),
        }
    }

    fn run(&self, member: &MemberIdentity, command: &CommandEnvelope) -> Receipt {
        self.active().authority.command(member, command)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(app) = self.app.take() {
            let _ = app.close();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn kinds(records: &[EventRecord]) -> Vec<KnownEventKind> {
    records
        .iter()
        .map(|record| match record.kind {
            EventKind::Known(kind) => kind,
            EventKind::Unknown(_) => panic!("unknown kind"),
        })
        .collect()
}

fn failure(receipt: &Receipt) -> Option<ErrorCategory> {
    assert!(receipt.failure.is_none() || receipt.state == ReceiptState::Failed);
    receipt.failure
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[test]
fn sharing_writes_a_chained_baseline_with_the_manifest_and_existing_discussions() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Is the scope right?");
    let status = fixture.share(true);
    assert_eq!(status.state, ShareState::Active);
    let records = fixture.records();
    assert_eq!(
        kinds(&records),
        [
            KnownEventKind::Genesis,
            KnownEventKind::SourceRevisionPublished,
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted
        ]
    );
    assert_eq!(records[0].prev_hash, Sha256Digest::ZERO);
    for pair in records.windows(2) {
        assert_eq!(pair[1].seq.0, pair[0].seq.0 + 1);
        assert_eq!(pair[1].prev_hash, record_digest(&pair[0]));
    }
    assert_eq!(records[0].body["host_label"], "Alex");
    let files = records[1].body["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["relative_path"], "README.md");
    assert_eq!(files[0]["digest"], crate::files::digest(b"# Shared\n"));
    assert_eq!(records[2].body["conversation"], conversation.to_lowercase());
    assert_eq!(records[3].actor, Actor::Host);
    // Manifest objects are served; other digests are not disclosed.
    let share = fixture.active();
    let digest = Sha256Digest::parse(files[0]["digest"].as_str().unwrap()).unwrap();
    assert_eq!(share.authority.object(&digest).unwrap(), b"# Shared\n");
    assert!(share.authority.object(&Sha256Digest([7; 32])).is_none());
    // Sharing again while active is refused.
    assert!(matches!(
        fixture.app().share_specification(
            &fixture.specification_id,
            ShareOptions {
                general_access: GeneralAccess::PeopleWithAccess,
                join_mode: JoinMode::Secured,
                auto_apply: true,
                host_label: "Alex".into(),
                include_existing_discussions: true,
            },
        ),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn existing_discussions_stay_private_unless_included() {
    let fixture = Fixture::new();
    fixture.post_discussion("Private note");
    fixture.share(false);
    assert_eq!(
        fixture.kinds(),
        [
            KnownEventKind::Genesis,
            KnownEventKind::SourceRevisionPublished
        ]
    );
    let share = fixture.active();
    share.disclose(&fixture.app().core, true).unwrap();
    assert_eq!(fixture.records().len(), 2);
    // A discussion started after sharing is disclosed.
    fixture.post_discussion("Shared from now on");
    share.disclose(&fixture.app().core, false).unwrap();
    assert_eq!(
        fixture.kinds()[2..],
        [
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted
        ]
    );
}

#[test]
fn an_identical_retry_returns_the_stored_receipt_and_a_changed_input_conflicts() {
    let fixture = Fixture::new();
    fixture.share(false);
    let member = fixture.member(MemberRole::Commenter);
    let conversation = new_id();
    let create = fixture.command(
        CommandKind::CreateDiscussion,
        json!({"conversation": conversation, "space": "Specification", "scope": "Global",
               "message": new_id(), "body": "First"}),
    );
    let receipt = fixture.run(&member, &create);
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    let count = fixture.records().len();
    assert_eq!(fixture.run(&member, &create), receipt);
    assert_eq!(fixture.records().len(), count);
    let mut changed = create.clone();
    changed.input.insert("body".into(), json!("Different"));
    assert_eq!(
        failure(&fixture.run(&member, &changed)),
        Some(ErrorCategory::OperationConflict)
    );
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn roles_decide_which_commands_a_member_may_submit() {
    let fixture = Fixture::new();
    fixture.share(false);
    let commenter = fixture.member(MemberRole::Commenter);
    let conversation = new_id();
    let created = fixture.run(
        &commenter,
        &fixture.command(
            CommandKind::CreateDiscussion,
            json!({"conversation": conversation, "space": "Specification", "scope": "Global",
                   "message": new_id(), "body": "From Ana"}),
        ),
    );
    assert_eq!(created.state, ReceiptState::Committed, "{created:?}");
    let records = fixture.records();
    let tail = &records[2..];
    assert_eq!(
        kinds(tail),
        [
            KnownEventKind::MemberAdmitted,
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted
        ]
    );
    assert_eq!(tail[2].actor, Actor::Member(commenter.member));
    assert_eq!(created.through_seq, Some(tail[2].seq));
    // The message is stored with the remote person as its author.
    let messages = fixture.app().list_messages(&conversation, 0).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].person.label, "Ana");

    let viewer = fixture.member(MemberRole::Viewer);
    let post = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": new_id(), "body": "Viewer"}),
    );
    assert_eq!(
        failure(&fixture.run(&viewer, &post)),
        Some(ErrorCategory::RoleDenied)
    );
    let edit = |base: &str| {
        fixture.command(
            CommandKind::PublishProposal,
            json!({"proposal": new_id(), "rationale": "Tighten", "agent":
                   {"provider": "codex", "model": "gpt"},
                   "edits": [{"relative_path": "README.md", "base_digest": base,
                              "after_source": "# Better\n"}]}),
        )
    };
    let current = crate::files::digest(b"# Shared\n");
    assert_eq!(
        failure(&fixture.run(&commenter, &edit(&current))),
        Some(ErrorCategory::RoleDenied)
    );
    let editor = fixture.member(MemberRole::Editor);
    // An edit made from an older file is refused as out of date.
    let stale = crate::files::digest(b"# Older\n");
    assert_eq!(
        failure(&fixture.run(&editor, &edit(&stale))),
        Some(ErrorCategory::StaleReview)
    );
    // A current edit is not applied yet: remote edits have no source writer (recorded gap).
    assert_eq!(
        failure(&fixture.run(&editor, &edit(&current))),
        Some(ErrorCategory::FeatureDisabled)
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Shared\n"
    );
}

#[test]
fn host_posts_are_disclosed_once_and_guest_posts_are_not_repeated() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Opening");
    fixture.share(true);
    let share = fixture.active();
    let before = fixture.records().len();
    // The host answers in the shared discussion.
    let app = fixture.app();
    let draft = app.start_reply_draft(&conversation, &new_id()).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "", "Host reply")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &new_id())
        .unwrap();
    share.disclose(&app.core, false).unwrap();
    share.disclose(&app.core, true).unwrap();
    let records = fixture.records();
    assert_eq!(kinds(&records[before..]), [KnownEventKind::MessagePosted]);
    assert_eq!(records[before].body["body"], "Host reply");
    assert_eq!(records[before].actor, Actor::Host);

    let member = fixture.member(MemberRole::Commenter);
    let post = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation.to_lowercase(), "message": new_id(),
               "body": "Guest reply"}),
    );
    assert_eq!(fixture.run(&member, &post).state, ReceiptState::Committed);
    let count = fixture.records().len();
    share.disclose(&app.core, true).unwrap();
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn stopping_ends_the_session_and_resume_is_refused_afterwards() {
    let fixture = Fixture::new();
    fixture.share(false);
    let records = fixture.records();
    let session = fixture.active().authority.session;
    fixture
        .app()
        .stop_sharing(&fixture.specification_id)
        .unwrap();
    let status = fixture
        .app()
        .share_status(&fixture.specification_id)
        .unwrap()
        .unwrap();
    assert_eq!(status.state, ShareState::Ended);
    assert!(
        fixture
            .app()
            .core
            .shares
            .live(&fixture.specification_id)
            .is_none()
    );
    let stored = {
        let reads = fixture.app().core.reads().unwrap();
        log::records_after(&reads, session, None, 100).unwrap()
    };
    assert_eq!(stored.len(), records.len() + 1);
    assert_eq!(kinds(&stored).last(), Some(&KnownEventKind::SessionEnded));
    assert!(matches!(
        fixture.app().resume_sharing(&fixture.specification_id),
        Err(WorkbenchError::Conflict(_))
    ));
    // Stopping again changes nothing.
    fixture
        .app()
        .stop_sharing(&fixture.specification_id)
        .unwrap();
}

#[test]
fn sharing_needs_the_collaboration_capability() {
    let fixture = Fixture::new();
    fixture.app().set_collaboration_enabled(false).unwrap();
    assert!(matches!(
        fixture.app().share_specification(
            &fixture.specification_id,
            ShareOptions {
                general_access: GeneralAccess::PeopleWithAccess,
                join_mode: JoinMode::Secured,
                auto_apply: true,
                host_label: "Alex".into(),
                include_existing_discussions: false,
            },
        ),
        Err(WorkbenchError::Unavailable(_))
    ));
}

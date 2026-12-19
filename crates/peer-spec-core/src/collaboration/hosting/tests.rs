//! The host share domain: baseline, commands, roles, host-local disclosure and Stop sharing.
//! Sessions listen on loopback with an in-memory device identity; commands are given to the
//! authority as the transport would after authenticating a member.
use super::*;
use crate::collaboration::presence::PersonActivity;
use crate::collaboration::protocol::command::{
    CommandEnvelope, CommandKind, Receipt, ReceiptState,
};
use crate::collaboration::protocol::control::ErrorCategory;
use crate::collaboration::protocol::events::{EventKind, EventRecord};
use crate::collaboration::protocol::hello::ProtocolVersion;
use crate::collaboration::protocol::replication::UploadOutcome;
use crate::collaboration::protocol::scalar::{Sequence, Sha256Digest};
use crate::collaboration::share::{MemberIdentity, SessionAuthority};
use crate::collaboration::test_fixture::record_digest;
use crate::conversations::{
    ComposerPreferences, ComposerRecipient, DiscussionAudience, DiscussionOwner,
    DiscussionVisibility,
};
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

    /// Posts a new owner-only specification discussion ("Only me") as the host; returns its
    /// identity. The specification must be shared.
    fn post_private_discussion(&self, body: &str) -> String {
        let app = self.app();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&self.specification_id),
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let draft = app
            .set_draft_visibility(&draft.id, DiscussionVisibility::OnlyMe)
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
        self.app()
            .writer()
            .unwrap()
            .store
            .connection
            .execute(
                "INSERT INTO share_access(specification_id,pin,label,role) VALUES(?1,?2,?3,?4)",
                rusqlite::params![
                    self.specification_id,
                    pin.to_string(),
                    "Ana",
                    stored_role(role)
                ],
            )
            .unwrap();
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

/// A discussion started with a title its draft names (an Edit request, "Fix Mermaid diagram")
/// carries that title to the session; one started without a title stays provisional (no title),
/// so each guest names it from its first message as the host does.
#[test]
fn a_chosen_discussion_title_is_disclosed_and_a_provisional_one_is_not() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &new_id(),
        )
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Reword the bullet list",
            "Reword the first bullet item.",
        )
        .unwrap();
    let titled = app
        .submit_message(&draft.id, draft.revision, &new_id())
        .unwrap()
        .conversation_id;
    let untitled = fixture.post_discussion("Is the scope right?");
    share.disclose(&app.core, false).unwrap();
    let created: Vec<_> = fixture
        .records()
        .into_iter()
        .filter(|record| record.kind == EventKind::Known(KnownEventKind::DiscussionCreated))
        .map(|record| {
            (
                record.body["conversation"].as_str().unwrap().to_owned(),
                record.body.get("title").cloned(),
            )
        })
        .collect();
    assert_eq!(
        created,
        [
            (titled.to_lowercase(), Some(json!("Reword the bullet list"))),
            (untitled.to_lowercase(), None),
        ]
    );
    assert!(!fixture.kinds().contains(&KnownEventKind::DiscussionRenamed));
}

/// SCN-350: an owner-only discussion, its messages and its agent's answer reach no peer: no
/// record names it and the session's records do not grow, so no count of it can be derived
/// either. A discussion visible to everyone started next is disclosed as before.
#[test]
fn an_only_me_discussion_and_its_answer_never_reach_the_session() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let private = fixture.post_private_discussion("Only for me: is the scope right?");
    let answer = new_id();
    {
        let state = fixture.app().writer().unwrap();
        let transaction = state.store.connection.unchecked_transaction().unwrap();
        crate::conversations::append_agent_message(
            &transaction,
            &private,
            &answer,
            "Private answer",
            "codex:fixture",
            &crate::conversations::newest_message_id(&transaction, &private),
            &[],
        )
        .unwrap();
        transaction.commit().unwrap();
        crate::conversations::publish_changed(&state, &private).unwrap();
    }
    share.disclose(&fixture.app().core, true).unwrap();
    let records = fixture.records();
    assert_eq!(
        kinds(&records),
        [
            KnownEventKind::Genesis,
            KnownEventKind::SourceRevisionPublished
        ]
    );
    let wire = serde_json::to_string(&records).unwrap();
    for hidden in [
        private.to_lowercase().as_str(),
        answer.as_str(),
        "Only for me",
        "Private answer",
    ] {
        assert!(!wire.contains(hidden), "{hidden} reached the session");
    }
    // The owner still sees it, marked as owner-only.
    let listed = fixture
        .app()
        .list_conversations(&fixture.specification_id, 0)
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].visibility, DiscussionVisibility::OnlyMe);

    let shared = fixture.post_discussion("For everyone");
    share.disclose(&fixture.app().core, false).unwrap();
    let records = fixture.records();
    assert_eq!(
        kinds(&records)[2..],
        [
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted
        ]
    );
    assert_eq!(records[2].body["conversation"], shared.to_lowercase());
}

/// REQ-116.1, .2, .6: the choice is offered only for a new discussion of a shared specification,
/// "Only me" starts with your agent tagged (Ask) and "Everyone" plain, and a posted discussion
/// keeps its visibility.
#[test]
fn only_a_new_discussion_of_a_shared_specification_chooses_its_visibility() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let solo = app.start_chat_draft(&owner, &new_id()).unwrap();
    assert!(
        !app.composer_state_for_draft(&solo.id)
            .unwrap()
            .offers_visibility_choice
    );
    assert!(matches!(
        app.set_draft_visibility(&solo.id, DiscussionVisibility::OnlyMe),
        Err(WorkbenchError::InvalidInput(_))
    ));

    let discard = app.preview_draft_deletion(&solo.id).unwrap();
    app.delete_draft(&solo.id, &discard.revision_token).unwrap();
    fixture.share(false);
    let draft = app.start_chat_draft(&owner, &new_id()).unwrap();
    assert_eq!(draft.visibility, DiscussionVisibility::Everyone);
    assert_eq!(draft.composer_preferences.to, ComposerRecipient::Chat);
    let state = app.composer_state_for_draft(&draft.id).unwrap();
    assert!(state.offers_visibility_choice);
    assert_eq!(state.audience, DiscussionAudience::Shared);
    let private = app
        .set_draft_visibility(&draft.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    assert_eq!(private.composer_preferences.to, ComposerRecipient::OwnAgent);
    // The choice survives the first save, which makes the draft durable.
    let saved = app
        .save_draft(&private.id, private.revision, "", "Just me")
        .unwrap();
    assert_eq!(saved.visibility, DiscussionVisibility::OnlyMe);
    let back = app
        .set_draft_visibility(&saved.id, DiscussionVisibility::Everyone)
        .unwrap();
    assert_eq!(back.composer_preferences.to, ComposerRecipient::Chat);
    let again = app
        .set_draft_visibility(&back.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    assert_eq!(
        app.read_draft(&again.id).unwrap().visibility,
        DiscussionVisibility::OnlyMe
    );
    let posted = app
        .submit_message(&again.id, again.revision, &new_id())
        .unwrap();
    let state = app.composer_state(&posted.conversation_id).unwrap();
    // The host may Ask and Edit in its own owner-only discussion (D11).
    assert_eq!(state.agent_mode_unavailable, None);
    assert!(!state.offers_visibility_choice);
    assert_eq!(state.audience, DiscussionAudience::Solo);
    assert!(matches!(
        app.set_draft_visibility(&again.id, DiscussionVisibility::Everyone),
        Err(WorkbenchError::Conflict(_))
    ));
}

/// REQ-116.6: sharing again keeps an owner-only discussion private even when the share includes
/// existing discussions; the others are included as chosen.
#[test]
fn sharing_with_existing_discussions_keeps_only_me_discussions_private() {
    let fixture = Fixture::new();
    fixture.share(false);
    let private = fixture.post_private_discussion("Kept to myself");
    let everyone = fixture.post_discussion("For the next session");
    fixture
        .app()
        .stop_sharing(&fixture.specification_id)
        .unwrap();
    fixture.share(true);
    let records = fixture.records();
    let created: Vec<_> = records
        .iter()
        .filter(|record| record.kind == EventKind::Known(KnownEventKind::DiscussionCreated))
        .map(|record| record.body["conversation"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(created, [everyone.to_lowercase()]);
    assert!(
        !serde_json::to_string(&records)
            .unwrap()
            .contains(&private.to_lowercase())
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
        json!({"conversation": conversation, "message": new_id(), "body": "Viewer",
               "excerpt_replies": []}),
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
    // An agent edit belongs to a shared discussion: one without it records nothing.
    assert_eq!(
        failure(&fixture.run(&editor, &edit(&current))),
        Some(ErrorCategory::InvalidFrame)
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Shared\n"
    );
}

#[test]
fn persisted_role_changes_block_commands_with_a_stale_cached_role() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let share = fixture.active();
    let before = fixture.records().len();

    // Model the interval after the access transaction commits and before its cache is updated.
    fixture
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE share_access SET role=?3 WHERE specification_id=?1 AND pin=?2",
            rusqlite::params![
                fixture.specification_id,
                editor.pin.to_string(),
                stored_role(MemberRole::Commenter)
            ],
        )
        .unwrap();
    assert_eq!(share.authority.role(&editor.pin), Some(MemberRole::Editor));
    let edit = fixture.agent_edit(
        &conversation,
        &[("README.md", b"# Shared\n", "# Changed\n")],
    );
    assert_eq!(
        failure(&fixture.run(&editor, &edit)),
        Some(ErrorCategory::RoleDenied)
    );
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
    assert_eq!(fixture.count("SELECT COUNT(*) FROM proposals"), 0);

    fixture
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "DELETE FROM share_access WHERE specification_id=?1 AND pin=?2",
            rusqlite::params![fixture.specification_id, editor.pin.to_string()],
        )
        .unwrap();
    let post = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": new_id(), "body": "After revoke",
               "excerpt_replies": []}),
    );
    assert_eq!(
        failure(&fixture.run(&editor, &post)),
        Some(ErrorCategory::RoleDenied)
    );
    assert_eq!(fixture.records().len(), before);
}

#[test]
fn ended_or_replaced_share_refuses_queued_member_mutations() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let share = fixture.active();
    let before = fixture.records().len();
    fixture
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE shares SET state='ended' WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();

    let post = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": new_id(), "body": "After stop",
               "excerpt_replies": []}),
    );
    assert_eq!(share.authority.role(&editor.pin), Some(MemberRole::Editor));
    assert_eq!(
        failure(&fixture.run(&editor, &post)),
        Some(ErrorCategory::RoleDenied)
    );
    let edit = fixture.agent_edit(
        &conversation,
        &[("README.md", b"# Shared\n", "# Changed\n")],
    );
    assert_eq!(
        failure(&fixture.run(&editor, &edit)),
        Some(ErrorCategory::RoleDenied)
    );
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
    assert_eq!(fixture.count("SELECT COUNT(*) FROM proposals"), 0);
    assert_eq!(fixture.records().len(), before);

    fixture
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE shares SET state='active',epoch=?2 WHERE specification_id=?1",
            rusqlite::params![fixture.specification_id, uuid::Uuid::new_v4().to_string()],
        )
        .unwrap();
    let second = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": new_id(), "body": "Old epoch",
               "excerpt_replies": []}),
    );
    assert_eq!(
        failure(&fixture.run(&editor, &second)),
        Some(ErrorCategory::RoleDenied)
    );
    assert_eq!(fixture.records().len(), before);
}

#[test]
fn failed_access_changes_restore_only_the_persisted_role() {
    let fixture = Fixture::new();
    fixture.share(false);
    let viewer = fixture.member(MemberRole::Viewer);
    let editor = fixture.member(MemberRole::Editor);
    fixture
        .app()
        .writer()
        .unwrap()
        .store
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_role_change BEFORE UPDATE ON share_access
             BEGIN SELECT RAISE(ABORT, 'refused for the test'); END;",
        )
        .unwrap();

    // A grant waits for its commit; a failed write cannot raise the cached role.
    assert!(
        fixture
            .app()
            .set_share_access(
                &fixture.specification_id,
                &viewer.pin.to_string(),
                Some(MemberRole::Editor),
            )
            .is_err()
    );
    assert_eq!(
        fixture.active().authority.role(&viewer.pin),
        Some(MemberRole::Viewer)
    );

    // A downgrade fences data access early, then restores only the role verified on disk.
    assert!(
        fixture
            .app()
            .set_share_access(
                &fixture.specification_id,
                &editor.pin.to_string(),
                Some(MemberRole::Viewer),
            )
            .is_err()
    );
    assert_eq!(
        fixture.active().authority.role(&editor.pin),
        Some(MemberRole::Editor)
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
               "body": "Guest reply", "excerpt_replies": []}),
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
fn stopping_an_already_ended_share_closes_both_listeners_with_a_retained_handle() {
    let fixture = Fixture::new();
    fixture.share(false);
    let app = fixture.app();
    let spec = &fixture.specification_id;
    let share = fixture.active();
    // Recreate a retry after the durable terminal record but before network teardown.
    let through = app.record_share_end(spec, Some(&share)).unwrap().unwrap();
    app.stop_sharing(spec).unwrap();
    assert!(app.core.shares.live(spec).is_none());
    assert!(
        share
            .authority
            .events_after(Some(through), 10)
            .unwrap()
            .is_empty()
    );
    assert_share_listeners_closed(&share);
}

#[test]
fn failed_end_record_closes_the_host_and_can_be_retried_offline() {
    let fixture = Fixture::new();
    fixture.share(false);
    let app = fixture.app();
    let spec = &fixture.specification_id;
    let share = fixture.active();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_end BEFORE UPDATE OF state ON shares WHEN NEW.state='ended'
             BEGIN SELECT RAISE(ABORT, 'end record unavailable'); END;",
        )
        .unwrap();
    assert!(app.stop_sharing(spec).is_err());
    assert!(app.core.shares.live(spec).is_none());
    assert_share_listeners_closed(&share);
    app.writer()
        .unwrap()
        .store
        .connection
        .execute_batch("DROP TRIGGER refuse_end")
        .unwrap();
    app.stop_sharing(spec).unwrap();
    assert_eq!(
        app.share_status(spec).unwrap().unwrap().state,
        ShareState::Ended
    );
}

fn assert_share_listeners_closed(share: &ActiveShare) {
    for address in share
        .host
        .enrollment_addresses()
        .iter()
        .chain(share.host.data_addresses())
    {
        std::net::TcpListener::bind(address).expect("Stop released the loopback listener");
    }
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

#[test]
fn an_admission_whose_access_cannot_be_stored_is_undone() {
    use crate::collaboration::guest::{self, JoinRequest, JoinTarget, JoinTimings};
    use crate::collaboration::test_fixture::Installation;
    use crate::collaboration::trust::KnownHosts;
    use std::sync::atomic::AtomicBool;

    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let invitation = share.host.invite(wall_clock_ms()).unwrap();
    let guest = Arc::new(Installation::new());
    let identity = Arc::new(DeviceIdentity::ephemeral());
    let pin = identity.pin();
    let joining = {
        let (guest, identity) = (Arc::clone(&guest), Arc::clone(&identity));
        std::thread::spawn(move || {
            let known_hosts = Mutex::new(KnownHosts::new());
            let name = DisplayName::new("Ana").unwrap();
            guest::join(
                &guest,
                JoinRequest {
                    identity: &identity,
                    name: &name,
                    target: &JoinTarget::Invitation(invitation),
                    timings: JoinTimings::default(),
                },
                &known_hosts,
                &mut |_code| {},
                &AtomicBool::new(false),
            )
            .is_err()
        })
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let request = loop {
        if let Some(pending) = share
            .host
            .pending()
            .into_iter()
            .find(|pending| pending.pin == pin && pending.guest_code_shown)
        {
            break pending.id;
        }
        assert!(std::time::Instant::now() < deadline, "no pending request");
        std::thread::sleep(Duration::from_millis(5));
    };
    fixture
        .app()
        .show_share_code(&fixture.specification_id, request.number())
        .unwrap();
    {
        let state = fixture.app().writer().unwrap();
        state
            .store
            .connection
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_access BEFORE INSERT ON share_access
                 BEGIN SELECT RAISE(ABORT, 'refused for the test'); END;",
            )
            .unwrap();
    }

    assert!(
        fixture
            .app()
            .admit_share_request(
                &fixture.specification_id,
                request.number(),
                MemberRole::Editor
            )
            .is_err()
    );
    assert_eq!(share.authority.role(&pin), None);
    assert!(share.host.members().iter().all(|member| member.pin != pin));
    while let Some(event) = share.host.wait_event(Duration::ZERO) {
        assert!(
            !matches!(event, super::super::host::HostEvent::Admitted { pin: admitted, .. } if admitted == pin),
            "a failed durable write exposed an admission to the host"
        );
    }
    let device = fixture.app().core.shares.device(fixture.app()).unwrap();
    assert!(lock(&device.known_people).get(&pin).is_none());
    assert_eq!(fixture.count("SELECT count(*) FROM share_access"), 0);
    // A failed write leaves the request pending for retry. End it explicitly so the guest
    // thread need not wait for the pairing lifetime to expire.
    share.host.decline(request).unwrap();
    assert!(
        joining.join().unwrap(),
        "the guest was admitted before storage failed"
    );
}

// ---- Editor agent edits (D12) ----

impl Fixture {
    /// An Editor's agent edit in `conversation`: per file its path, the base bytes the agent read
    /// and the complete new text.
    fn agent_edit(&self, conversation: &str, edits: &[(&str, &[u8], &str)]) -> CommandEnvelope {
        let edits: Vec<_> = edits
            .iter()
            .map(|(path, base, after)| {
                json!({"relative_path": path, "base_digest": crate::files::digest(base),
                       "after_source": after})
            })
            .collect();
        self.command(
            CommandKind::PublishProposal,
            json!({"proposal": new_id(), "conversation": conversation.to_lowercase(),
                   "rationale": "Tighten the plan",
                   "agent": {"provider": "codex", "model": "gpt-5"}, "edits": edits}),
        )
    }

    fn read(&self, path: &str) -> Vec<u8> {
        std::fs::read(self.root.join("spec").join(path)).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        let reads = self.app().core.reads().unwrap();
        reads.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    /// Closes the workbench as a crashed process would be left and opens it again.
    fn restart(&mut self) {
        if let Some(app) = self.app.take() {
            app.close().unwrap();
        }
        let app = Workbench::new(self.root.join("state").to_str().unwrap()).unwrap();
        app.set_collaboration_enabled(true).unwrap();
        app.core.shares.use_for_tests(DeviceIdentity::ephemeral());
        self.app = Some(app);
    }
}

fn outcome(receipt: &Receipt) -> &str {
    receipt.result.as_ref().unwrap()["outcome"]
        .as_str()
        .unwrap()
}

fn proposal_of(command: &CommandEnvelope) -> String {
    command.input["proposal"].as_str().unwrap().to_owned()
}

/// The records that announce `proposal` as applied.
fn revisions_naming<'a>(records: &'a [EventRecord], proposal: &str) -> Vec<&'a EventRecord> {
    records
        .iter()
        .filter(|record| {
            record.kind == EventKind::Known(KnownEventKind::SourceRevisionPublished)
                && record.body.get("proposal").and_then(|p| p.as_str()) == Some(proposal)
        })
        .collect()
}

#[test]
fn an_agent_edit_applies_automatically_through_the_journal_as_one_attributed_revision() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Tighten the plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let after = "# Shared\r\nCafé 🚀 tightened\n";
    let edit = fixture.agent_edit(&conversation, &[("README.md", b"# Shared\n", after)]);
    let receipt = fixture.run(&editor, &edit);
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    assert_eq!(outcome(&receipt), "applied");
    assert_eq!(fixture.read("README.md"), after.as_bytes());
    // The runtime may disclose the change too; either way one revision names the edit.
    fixture
        .active()
        .disclose(&fixture.app().core, true)
        .unwrap();
    let proposal = proposal_of(&edit);
    let records = fixture.records();
    let named = revisions_naming(&records, &proposal);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].actor, Actor::Member(editor.member));
    assert_eq!(
        named[0].body["agent"],
        json!({"provider": "codex", "model": "gpt-5"})
    );
    assert_eq!(
        named[0].body["files"][0]["digest"],
        crate::files::digest(after.as_bytes())
    );
    assert!(receipt.through_seq >= Some(named[0].seq));
    // The host's proposal is accepted, attributed to Ana's agent and applied by a journalled
    // source operation.
    let detail = fixture.app().read_proposal(&proposal).unwrap();
    assert_eq!(
        detail.summary.status,
        crate::review::ProposalStatus::Accepted
    );
    assert_eq!(
        detail.summary.operation_status,
        Some(crate::review::SourceOperationStatus::Applied)
    );
    assert_eq!(detail.summary.origin.run_id(), None);
    let publication = detail.summary.origin.publication().unwrap();
    assert_eq!(publication.person_label, "Ana");
    assert_eq!(
        (
            publication.agent_provider.as_str(),
            publication.agent_model.as_str()
        ),
        ("codex", "gpt-5")
    );
    assert_eq!(detail.summary.conversation_id, conversation);
    assert!(
        fixture.count(
            "SELECT COUNT(*) FROM operation_steps s JOIN source_operations o
             ON o.id=s.operation_id WHERE o.proposal_id IS NOT NULL"
        ) > 0
    );
    // An identical retry is answered from its receipt and appends nothing.
    let count = fixture.records().len();
    assert_eq!(fixture.run(&editor, &edit), receipt);
    assert_eq!(fixture.records().len(), count);
}

#[test]
fn a_stale_agent_edit_is_refused_and_records_and_writes_nothing() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let stale = fixture.agent_edit(&conversation, &[("README.md", b"# Older\n", "# Mine\n")]);
    assert_eq!(
        failure(&fixture.run(&editor, &stale)),
        Some(ErrorCategory::StaleReview)
    );
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
    assert_eq!(fixture.count("SELECT COUNT(*) FROM proposals"), 0);
    assert_eq!(fixture.count("SELECT COUNT(*) FROM source_operations"), 0);
}

#[test]
fn agent_edits_of_different_files_both_apply_and_of_one_base_only_the_first() {
    let fixture = Fixture::new();
    std::fs::write(fixture.root.join("spec/notes.md"), "Notes\n").unwrap();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let ana = fixture.member(MemberRole::Editor);
    let bo = fixture.member(MemberRole::Editor);
    let readme = fixture.agent_edit(&conversation, &[("README.md", b"# Shared\n", "# Ana\n")]);
    let notes = fixture.agent_edit(&conversation, &[("notes.md", b"Notes\n", "Bo's notes\n")]);
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| fixture.run(&ana, &readme));
        let second = scope.spawn(|| fixture.run(&bo, &notes));
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!(outcome(&first), "applied", "{first:?}");
    assert_eq!(outcome(&second), "applied", "{second:?}");
    assert_eq!(fixture.read("README.md"), b"# Ana\n");
    assert_eq!(fixture.read("notes.md"), b"Bo's notes\n");

    // Two edits made from the same version of one file: the first applies, the second is out
    // of date and its agent runs again on the latest version.
    let ana_again = fixture.agent_edit(&conversation, &[("README.md", b"# Ana\n", "# Ana 2\n")]);
    let bo_again = fixture.agent_edit(&conversation, &[("README.md", b"# Ana\n", "# Bo 2\n")]);
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| fixture.run(&ana, &ana_again));
        let second = scope.spawn(|| fixture.run(&bo, &bo_again));
        (first.join().unwrap(), second.join().unwrap())
    });
    let (applied, refused, text) = if first.state == ReceiptState::Committed {
        (first, second, "# Ana 2\n")
    } else {
        (second, first, "# Bo 2\n")
    };
    assert_eq!(outcome(&applied), "applied", "{applied:?}");
    assert_eq!(failure(&refused), Some(ErrorCategory::StaleReview));
    assert_eq!(fixture.read("README.md"), text.as_bytes());
    assert_eq!(fixture.count("SELECT COUNT(*) FROM proposals"), 3);
}

#[test]
fn without_automatic_application_an_agent_edit_waits_for_the_hosts_decision() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let app = fixture.app();
    app.set_share_options(&fixture.specification_id, None, Some(false))
        .unwrap();
    let editor = fixture.member(MemberRole::Editor);
    let edit = fixture.agent_edit(&conversation, &[("README.md", b"# Shared\n", "# Ana\n")]);
    let receipt = fixture.run(&editor, &edit);
    assert_eq!(outcome(&receipt), "awaiting_review", "{receipt:?}");
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
    let proposal = proposal_of(&edit);
    let records = fixture.records();
    let published = records.last().unwrap();
    assert_eq!(
        published.kind,
        EventKind::Known(KnownEventKind::ProposalPublished)
    );
    assert_eq!(published.actor, Actor::Member(editor.member));
    assert_eq!(published.body["proposal"], proposal.as_str());
    assert_eq!(published.body["files"], json!(["README.md"]));
    assert_eq!(receipt.through_seq, Some(published.seq));
    // It waits in the host's normal review list of the discussion.
    let listed = app.list_proposals(&conversation, 0).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].proposal_id, proposal);
    assert_eq!(listed[0].status, crate::review::ProposalStatus::Pending);
    assert!(listed[0].origin.publication().is_some());

    // The host accepts it: the revision is announced as the proposer's agent edit.
    app.accept_proposal(&proposal, &listed[0].group_digest, &listed[0].base_revision)
        .unwrap();
    assert_eq!(fixture.read("README.md"), b"# Ana\n");
    let share = fixture.active();
    share.disclose(&app.core, true).unwrap();
    let records = fixture.records();
    let named = revisions_naming(&records, &proposal);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].actor, Actor::Member(editor.member));
    assert_eq!(named[0].body["agent"]["provider"], "codex");

    // The host rejects the next one: it is announced as rejected and nothing changes.
    let next = fixture.agent_edit(&conversation, &[("README.md", b"# Ana\n", "# Again\n")]);
    assert_eq!(outcome(&fixture.run(&editor, &next)), "awaiting_review");
    let rejected = proposal_of(&next);
    let summary = app.read_proposal(&rejected).unwrap().summary;
    app.reject_proposal(&rejected, &summary.group_digest, &summary.base_revision)
        .unwrap();
    share.disclose(&app.core, false).unwrap();
    let records = fixture.records();
    let refusals: Vec<_> = records
        .iter()
        .filter(|record| record.kind == EventKind::Known(KnownEventKind::ProposalRejected))
        .collect();
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].body["proposal"], rejected.as_str());
    assert_eq!(refusals[0].actor, Actor::Host);
    assert!(revisions_naming(&records, &rejected).is_empty());
    assert_eq!(fixture.read("README.md"), b"# Ana\n");
}

#[test]
fn a_crash_while_applying_an_agent_edit_is_recovered_by_the_source_journal() {
    use crate::journal::{Phase, StepKind, faults};
    let mut fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let after = "# Recovered\n";
    let edit = fixture.agent_edit(&conversation, &[("README.md", b"# Shared\n", after)]);
    let crash = faults::arm(
        fixture.app().data_directory(),
        StepKind::Verified,
        Phase::BeforeRecord,
        1,
    );
    let crashed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fixture.run(&editor, &edit)));
    assert!(crashed.is_err());
    assert!(crash.fired());
    fixture.restart();
    // Startup recovery settled the journalled operation with every file installed.
    let proposal = proposal_of(&edit);
    assert_eq!(fixture.read("README.md"), after.as_bytes());
    assert_eq!(
        fixture
            .app()
            .read_proposal(&proposal)
            .unwrap()
            .summary
            .status,
        crate::review::ProposalStatus::Accepted
    );
    // Resuming announces the applied edit; the retried operation is answered as applied.
    fixture
        .app()
        .resume_sharing(&fixture.specification_id)
        .unwrap();
    let named = revisions_naming(&fixture.records(), &proposal).len();
    assert_eq!(named, 1);
    let receipt = fixture.run(&editor, &edit);
    assert_eq!(outcome(&receipt), "applied", "{receipt:?}");
    assert_eq!(revisions_naming(&fixture.records(), &proposal).len(), 1);
}

// ---- Entry kinds in agent edits (SPEC-016 DD-10) ----

impl Fixture {
    /// An Editor's agent edit in `conversation` with each file's wire fields as given.
    fn agent_edit_entries(
        &self,
        conversation: &str,
        edits: Vec<serde_json::Value>,
    ) -> CommandEnvelope {
        self.command(
            CommandKind::PublishProposal,
            json!({"proposal": new_id(), "conversation": conversation.to_lowercase(),
                   "rationale": "Restructure the plan",
                   "agent": {"provider": "codex", "model": "gpt-5"}, "edits": edits}),
        )
    }
}

/// SCN-318: a guest's added file reaches the host's review as an `Added` entry and is created
/// when the host accepts it; a `Modified` file of the same edit travels without a kind.
#[test]
fn a_guest_added_file_reaches_the_host_for_review() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let app = fixture.app();
    app.set_share_options(&fixture.specification_id, None, Some(false))
        .unwrap();
    let editor = fixture.member(MemberRole::Editor);
    let edit = fixture.agent_edit_entries(
        &conversation,
        vec![
            json!({"relative_path": "adrs/001-plan.md", "kind": "Added",
                   "after_source": "# Plan\n"}),
            json!({"relative_path": "README.md",
                   "base_digest": crate::files::digest(b"# Shared\n"),
                   "after_source": "# Shared plan\n"}),
        ],
    );
    let receipt = fixture.run(&editor, &edit);
    assert_eq!(outcome(&receipt), "awaiting_review", "{receipt:?}");
    assert!(!fixture.root.join("spec/adrs").exists());

    let proposal = proposal_of(&edit);
    let detail = app.preview_proposal(&proposal).unwrap();
    let kinds: Vec<_> = detail
        .files
        .iter()
        .map(|file| (file.relative_path.as_str(), file.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("README.md", crate::review::EntryKind::Modified),
            ("adrs/001-plan.md", crate::review::EntryKind::Added),
        ]
    );
    app.accept_reviewed_proposal(
        &proposal,
        &detail.summary.group_digest,
        &detail.summary.base_revision,
        detail.acceptance_digest.as_deref().unwrap(),
    )
    .unwrap();
    assert_eq!(fixture.read("adrs/001-plan.md"), b"# Plan\n");
    assert_eq!(fixture.read("README.md"), b"# Shared plan\n");
}

/// A guest's deleted file is removed by automatic application.
#[test]
fn a_guest_deleted_file_is_removed_on_the_host() {
    let fixture = Fixture::new();
    std::fs::write(fixture.root.join("spec/notes.md"), "Notes\n").unwrap();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let edit = fixture.agent_edit_entries(
        &conversation,
        vec![json!({"relative_path": "notes.md", "kind": "Deleted",
                    "base_digest": crate::files::digest(b"Notes\n")})],
    );
    let receipt = fixture.run(&editor, &edit);
    assert_eq!(outcome(&receipt), "applied", "{receipt:?}");
    assert!(!fixture.root.join("spec/notes.md").exists());
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
}

/// REQ-106.3: an `Added` path that exists, or a `Deleted` file whose base differs, refuses the
/// whole edit as stale: nothing is recorded and no file changes, including the edit's other
/// files. An edit whose fields do not match its kind is refused as malformed.
#[test]
fn a_stale_added_or_deleted_entry_refuses_the_whole_edit() {
    let fixture = Fixture::new();
    std::fs::write(fixture.root.join("spec/notes.md"), "Notes\n").unwrap();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let editor = fixture.member(MemberRole::Editor);
    let readme = json!({"relative_path": "README.md",
                        "base_digest": crate::files::digest(b"# Shared\n"),
                        "after_source": "# Mine\n"});
    let existing = fixture.agent_edit_entries(
        &conversation,
        vec![
            readme.clone(),
            json!({"relative_path": "notes.md", "kind": "Added", "after_source": "New\n"}),
        ],
    );
    let changed = fixture.agent_edit_entries(
        &conversation,
        vec![
            readme.clone(),
            json!({"relative_path": "notes.md", "kind": "Deleted",
                   "base_digest": crate::files::digest(b"Older notes\n")}),
        ],
    );
    for stale in [&existing, &changed] {
        assert_eq!(
            failure(&fixture.run(&editor, stale)),
            Some(ErrorCategory::StaleReview)
        );
    }
    let malformed = fixture.agent_edit_entries(
        &conversation,
        vec![json!({"relative_path": "notes.md", "kind": "Deleted",
                    "base_digest": crate::files::digest(b"Notes\n"), "after_source": "x\n"})],
    );
    assert_eq!(
        failure(&fixture.run(&editor, &malformed)),
        Some(ErrorCategory::InvalidFrame)
    );
    assert_eq!(fixture.read("README.md"), b"# Shared\n");
    assert_eq!(fixture.read("notes.md"), b"Notes\n");
    assert_eq!(fixture.count("SELECT COUNT(*) FROM proposals"), 0);
}

/// A `Modified` file is encoded without a kind, and an edit queued before entry kinds existed
/// reads as `Modified`.
#[test]
fn a_modified_edit_encodes_without_a_kind() {
    let edit = crate::collaboration::share::RemoteEdit {
        relative_path: "README.md".into(),
        kind: crate::collaboration::share::RemoteEditKind::Modified,
        base_digest: Some("ab".into()),
        after_source: Some("# New\n".into()),
    };
    let encoded = serde_json::to_value(&edit).unwrap();
    assert_eq!(
        encoded,
        json!({"relative_path": "README.md", "base_digest": "ab", "after_source": "# New\n"})
    );
    assert_eq!(
        serde_json::from_value::<crate::collaboration::share::RemoteEdit>(encoded).unwrap(),
        edit
    );
}

/// D16: Genesis names the host's repository by its root commit, and the host's branch, HEAD
/// and outside changes reach presence and the code context; specification edits never count.
#[test]
fn a_shared_specification_carries_the_hosts_code_context() {
    let root = crate::test_support::non_repository_temp_dir()
        .join(format!("peer-spec-hosting-code-{}", uuid::Uuid::new_v4()));
    let repo = root.join("repo");
    let identity = crate::test_support::git::repository(
        &repo,
        &[(".specs/plan/README.md", "# Plan\n"), ("src/lib.rs", "")],
    );
    let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
    let specification_id = app
        .open_specification(repo.join(".specs/plan").to_str().unwrap())
        .unwrap()
        .id;
    app.set_collaboration_enabled(true).unwrap();
    app.core.shares.use_for_tests(DeviceIdentity::ephemeral());
    let fixture = Fixture {
        root,
        app: Some(app),
        specification_id,
    };
    fixture.share(false);
    let genesis: GenesisBody =
        serde_json::from_value(serde_json::Value::Object(fixture.records()[0].body.clone()))
            .unwrap();
    assert_eq!(
        genesis.repository_identity.as_deref(),
        Some(identity.as_str())
    );

    let context = || {
        fixture
            .app()
            .collaboration_context(&fixture.specification_id)
            .unwrap()
    };
    assert!(crate::test_support::wait_until(
        Duration::from_secs(10),
        || { context().is_some_and(|context| context.you.head_short.is_some()) }
    ));
    let status = context().unwrap();
    assert_eq!(status.you.branch.as_deref(), Some("main"));
    assert_eq!(status.you.head_short.as_deref(), Some(&identity[..7]));
    assert!(status.you.is_host && status.you.is_self && status.aligned);
    assert_eq!(status.you.state, code_context::CodeContextState::Matches);

    // A specification edit is not an outside change; a code edit is, once a notice wakes the
    // refresh.
    std::fs::write(repo.join("src/lib.rs"), "fn changed() {}\n").unwrap();
    fixture.active().refresh_code();
    assert!(crate::test_support::wait_until(
        Duration::from_secs(10),
        || { context().is_some_and(|context| context.you.outside_spec_changes) }
    ));
    assert_eq!(
        context().unwrap().you.state,
        code_context::CodeContextState::UncommittedCode
    );
    // Alone in the share, nothing is out of line with anyone.
    assert!(context().unwrap().aligned);
    std::fs::write(repo.join("src/lib.rs"), "").unwrap();
    std::fs::write(repo.join(".specs/plan/README.md"), "# Changed plan\n").unwrap();
    fixture.active().refresh_code();
    assert!(crate::test_support::wait_until(
        Duration::from_secs(10),
        || { context().is_some_and(|context| !context.you.outside_spec_changes) }
    ));

    fixture
        .app()
        .stop_sharing(&fixture.specification_id)
        .unwrap();
    assert_eq!(context(), None);
}

/// SCN-355: an idle share's runtime reads nothing from SQLite, and a presence change is
/// announced (as `PresenceChanged`) from memory alone.
#[test]
fn an_idle_share_and_its_presence_changes_read_nothing_from_the_store() {
    let fixture = Fixture::new();
    fixture.share(false);
    let core = &fixture.app().core;
    // The runtime's first ticks check once for decisions made before the share started.
    std::thread::sleep(Duration::from_millis(500));
    let before = core.store_accesses();
    // Ten runtime ticks.
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(core.store_accesses(), before);

    let cursor = core.changes().latest_sequence();
    fixture.active().host.set_presence(Some("README.md".into()));
    assert!(core.changes().notices_after(cursor).iter().any(|notice| {
        matches!(&notice.kind, ChangeKind::PresenceChanged { specification_id, .. }
            if specification_id == &fixture.specification_id)
    }));
    assert_eq!(core.store_accesses(), before);
}

/// REQ-118.3 (SPEC-018 T2): the host's open file is a presence change only: it publishes
/// `PresenceChanged` with the version `presence_status` then reports, never `ShareChanged`, and
/// both read nothing from the store. Stopping the share ends its presence.
#[test]
fn the_hosts_open_file_publishes_presence_changed_and_no_share_changed() {
    let fixture = Fixture::new();
    fixture.share(false);
    let app = fixture.app();
    let core = &app.core;
    let specification_id = &fixture.specification_id;
    let pin = core.shares.device(app).unwrap().identity.pin();
    // The runtime's first ticks check once for decisions made before the share started.
    std::thread::sleep(Duration::from_millis(500));
    let cursor = core.changes().latest_sequence();
    let before = core.store_accesses();

    app.set_host_open_file(specification_id, Some("README.md".into()))
        .unwrap();
    let status = app.presence_status(specification_id).unwrap();
    assert_eq!(core.store_accesses(), before);
    assert_eq!(
        status.people,
        vec![PresencePerson {
            pin,
            is_self: true,
            is_host: true,
            open_file: Some("README.md".into()),
            repository: None,
            activity: None,
            typing: None,
        }]
    );
    // Three runtime ticks.
    std::thread::sleep(Duration::from_millis(300));
    let kinds: Vec<ChangeKind> = core
        .changes()
        .notices_after(cursor)
        .into_iter()
        .map(|notice| notice.kind)
        .collect();
    assert_eq!(
        kinds,
        vec![ChangeKind::PresenceChanged {
            specification_id: specification_id.clone(),
            version: status.version,
        }]
    );

    let cursor = core.changes().latest_sequence();
    app.stop_sharing(specification_id).unwrap();
    assert_eq!(app.presence_status(specification_id), None);
    assert!(core.changes().notices_after(cursor).iter().any(|notice| {
        matches!(&notice.kind, ChangeKind::PresenceChanged { specification_id: changed, .. }
            if changed == specification_id)
    }));
}

/// REQ-111.8: the pending join requests are counted per hosted specification from the session
/// in memory, without a store read.
#[test]
fn pending_join_counts_come_from_the_hosted_sessions() {
    use crate::collaboration::guest::{self, JoinRequest, JoinTarget, JoinTimings};
    use crate::collaboration::test_fixture::Installation;
    use crate::collaboration::trust::KnownHosts;
    use std::sync::atomic::AtomicBool;

    let fixture = Fixture::new();
    fixture.share(false);
    let app = fixture.app();
    assert_eq!(app.pending_join_counts(), Vec::new());
    let share = fixture.active();
    let invitation = share.host.invite(wall_clock_ms()).unwrap();
    let guest = Arc::new(Installation::new());
    let identity = Arc::new(DeviceIdentity::ephemeral());
    let pin = identity.pin();
    let joining = {
        let (guest, identity) = (Arc::clone(&guest), Arc::clone(&identity));
        std::thread::spawn(move || {
            let known_hosts = Mutex::new(KnownHosts::new());
            let name = DisplayName::new("Ana").unwrap();
            // Declined below: the guest is never a member.
            let _outcome = guest::join(
                &guest,
                JoinRequest {
                    identity: &identity,
                    name: &name,
                    target: &JoinTarget::Invitation(invitation),
                    timings: JoinTimings::default(),
                },
                &known_hosts,
                &mut |_code| {},
                &AtomicBool::new(false),
            );
        })
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let request = loop {
        if let Some(pending) = share
            .host
            .pending()
            .into_iter()
            .find(|pending| pending.pin == pin)
        {
            break pending.id;
        }
        assert!(std::time::Instant::now() < deadline, "no pending request");
        std::thread::sleep(Duration::from_millis(5));
    };
    let before = app.core.store_accesses();
    assert_eq!(
        app.pending_join_counts(),
        vec![PendingJoinCount {
            specification_id: fixture.specification_id.clone(),
            pending: 1,
        }]
    );
    assert_eq!(app.core.store_accesses(), before);
    app.decline_share_request(&fixture.specification_id, request.number())
        .unwrap();
    assert_eq!(app.pending_join_counts(), Vec::new());
    joining.join().unwrap();
}

/// A host rejection changes no file and its notices may be deduplicated; the review decision
/// path signals the share, whose runtime then discloses the rejection on its own.
#[test]
fn the_runtime_discloses_a_rejection_after_the_decision_signal() {
    let fixture = Fixture::new();
    let conversation = fixture.post_discussion("Plan");
    fixture.share(true);
    let app = fixture.app();
    app.set_share_options(&fixture.specification_id, None, Some(false))
        .unwrap();
    let editor = fixture.member(MemberRole::Editor);
    let edit = fixture.agent_edit(&conversation, &[("README.md", b"# Shared\n", "# Ana\n")]);
    assert_eq!(outcome(&fixture.run(&editor, &edit)), "awaiting_review");
    let proposal = proposal_of(&edit);
    let summary = app.read_proposal(&proposal).unwrap().summary;
    app.reject_proposal(&proposal, &summary.group_digest, &summary.base_revision)
        .unwrap();
    assert!(crate::test_support::wait_until(
        Duration::from_secs(5),
        || {
            fixture.records().iter().any(|record| {
                record.kind == EventKind::Known(KnownEventKind::ProposalRejected)
                    && record.body["proposal"] == proposal.as_str()
            })
        }
    ));
}

/// SPEC-020 D3: a new discussion starts on your agent while the specification is not shared, and
/// on Chat while it is shared.
#[test]
fn a_new_discussion_starts_on_your_agent_alone_and_on_chat_while_shared() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let new_recipient = || {
        let draft = app.start_chat_draft(&owner, &new_id()).unwrap();
        let preview = app.preview_draft_deletion(&draft.id).unwrap();
        app.delete_draft(&draft.id, &preview.revision_token)
            .unwrap();
        draft.composer_preferences.to
    };
    assert_eq!(new_recipient(), ComposerRecipient::OwnAgent);
    fixture.share(false);
    assert_eq!(new_recipient(), ComposerRecipient::Chat);
    app.stop_sharing(&fixture.specification_id).unwrap();
    assert_eq!(new_recipient(), ComposerRecipient::OwnAgent);
}

/// SPEC-020 D3: a shared discussion that started as an Ask (its first message went to your agent)
/// stays on your agent once posted, also after a restart; one started on Chat stays on Chat.
#[test]
fn a_shared_discussion_started_as_an_ask_stays_on_your_agent() {
    let fixture = Fixture::new();
    fixture.share(false);
    let start = |to: ComposerRecipient| {
        let app = fixture.app();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &new_id(),
            )
            .unwrap();
        app.save_composer_preferences(
            &draft.id,
            ComposerPreferences {
                to,
                ..draft.composer_preferences.clone()
            },
        )
        .unwrap();
        let draft = app
            .save_draft(&draft.id, draft.revision, "", "What about timeouts?")
            .unwrap();
        app.submit_message(&draft.id, draft.revision, &new_id())
            .unwrap()
            .conversation_id
    };
    let ask = start(ComposerRecipient::OwnAgent);
    let chat = start(ComposerRecipient::Chat);
    let app = fixture.app();
    assert_eq!(
        app.composer_state(&ask).unwrap().to,
        ComposerRecipient::OwnAgent
    );
    assert_eq!(
        app.composer_state(&chat).unwrap().to,
        ComposerRecipient::Chat
    );
    let reply = app.start_reply_draft(&ask, &new_id()).unwrap();
    assert_eq!(reply.composer_preferences.to, ComposerRecipient::OwnAgent);
}

/// Writes a run snapshot with `status` for `conversation` and publishes it as a run commit does.
fn commit_run(app: &Workbench, run_id: &str, conversation: &str, status: &str) {
    let state = app.core.writer().unwrap();
    state
        .store
        .connection
        .execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)
             ON CONFLICT(id) DO UPDATE SET snapshot=excluded.snapshot",
            rusqlite::params![
                run_id,
                conversation,
                json!({ "status": status }).to_string()
            ],
        )
        .unwrap();
    crate::agent::publish_run(&state, run_id).unwrap();
}

fn host_activity(app: &Workbench, specification_id: &str) -> Option<PersonActivity> {
    app.presence_status(specification_id).unwrap().people[0]
        .activity
        .clone()
}

/// SCN-352 source and REQ-117.4 (SPEC-018 T8): the host's agent turn in a disclosed discussion is
/// its presence activity from the run lifecycle, with Q4's waiting state, until it ends; a turn
/// in a discussion the share does not disclose is never shown; a share that starts while a turn
/// runs is seeded from the store.
#[test]
fn the_hosts_agent_turn_is_activity_only_in_a_disclosed_discussion() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let specification_id = &fixture.specification_id;
    let private = fixture.post_discussion("Private note");
    fixture.share(false);
    let shared = fixture.post_discussion("Shared from now on");
    fixture.active().disclose(&app.core, false).unwrap();

    commit_run(app, "run-private", &private, "Running");
    assert_eq!(host_activity(app, specification_id), None);

    commit_run(app, "run-shared", &shared, "Preparing");
    let activity = host_activity(app, specification_id).unwrap();
    assert_eq!(activity.discussion, shared.to_ascii_lowercase());
    assert!(!activity.waiting_for_owner);
    commit_run(app, "run-shared", &shared, "WaitingForAnswers");
    assert!(
        host_activity(app, specification_id)
            .unwrap()
            .waiting_for_owner
    );
    commit_run(app, "run-shared", &shared, "Completed");
    assert_eq!(host_activity(app, specification_id), None);
    commit_run(app, "run-private", &private, "Completed");

    // Seeded when a share starts while a turn runs.
    commit_run(app, "run-later", &shared, "Running");
    app.stop_sharing(specification_id).unwrap();
    fixture.share(true);
    let seeded = host_activity(app, specification_id).unwrap();
    assert_eq!(seeded.discussion, shared.to_ascii_lowercase());
}

/// SCN-357 source: typing names only a disclosed discussion; a private one reports nothing.
#[test]
fn the_host_types_only_in_a_disclosed_discussion() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let specification_id = &fixture.specification_id;
    let private = fixture.post_discussion("Private note");
    fixture.share(false);
    let shared = fixture.post_discussion("Shared from now on");
    fixture.active().disclose(&app.core, false).unwrap();
    let typing = || {
        app.presence_status(specification_id).unwrap().people[0]
            .typing
            .clone()
    };

    app.set_typing(specification_id, Some(private.clone()))
        .unwrap();
    assert_eq!(typing(), None);
    app.set_typing(specification_id, Some(shared.clone()))
        .unwrap();
    assert_eq!(typing().unwrap().discussion, shared.to_ascii_lowercase());
    app.set_typing(specification_id, None).unwrap();
    assert_eq!(typing(), None);
}

/// SPEC-018 REQ-115.1, T9: the host refuses a message for an agent its owner has not introduced
/// in that discussion, records whose agent a message asks without changing its durable record,
/// and accepts an outcome only from the agent's owner.
#[test]
fn the_host_checks_introductions_and_takes_outcomes_only_from_the_owner() {
    let fixture = Fixture::new();
    fixture.share(false);
    let ana = fixture.member(MemberRole::Commenter);
    let mut bo = fixture.member(MemberRole::Commenter);
    bo.label = "Bo".into();
    let conversation = new_id();
    let addressed = |owner: &KeyPin| json!({"action": "Ask", "agent_owner": owner.to_string()});
    let created = fixture.run(
        &ana,
        &fixture.command(
            CommandKind::CreateDiscussion,
            json!({"conversation": conversation, "space": "Specification", "scope": "Global",
                   "message": new_id(), "body": "@Bo's agent?", "addressed": addressed(&bo.pin)}),
        ),
    );
    assert_eq!(failure(&created), Some(ErrorCategory::AgentNotIntroduced));
    let introduced = new_id();
    let created = fixture.run(
        &ana,
        &fixture.command(
            CommandKind::CreateDiscussion,
            json!({"conversation": conversation, "space": "Specification", "scope": "Global",
                   "message": introduced, "body": "Asking my agent", "addressed": addressed(&ana.pin)}),
        ),
    );
    assert_eq!(created.state, ReceiptState::Committed, "{created:?}");
    let records = fixture.records();
    let posted = records.last().unwrap();
    assert!(
        !posted.body.contains_key("addressed"),
        "the durable record is unchanged"
    );
    let notes = fixture.active().authority.agent_notes(&records);
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0].addressed.as_ref().unwrap().agent_owner,
        ana.pin.to_string()
    );

    let request = new_id();
    let post = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": request, "body": "Why?",
               "addressed": addressed(&ana.pin), "excerpt_replies": []}),
    );
    assert_eq!(fixture.run(&bo, &post).state, ReceiptState::Committed);
    let report = |outcome: &str| {
        fixture.command(
            CommandKind::ReportAgentOutcome,
            json!({"message": request, "outcome": outcome}),
        )
    };
    assert_eq!(
        failure(&fixture.run(&bo, &report("Approved"))),
        Some(ErrorCategory::RoleDenied)
    );
    assert_eq!(
        fixture.run(&ana, &report("Declined")).state,
        ReceiptState::Committed
    );
    let messages = fixture.app().list_messages(&conversation, 0).unwrap();
    let state = messages
        .iter()
        .find(|message| message.id == request)
        .and_then(|message| message.agent_request.clone())
        .unwrap();
    assert_eq!(state.agent_owner.label, "Ana");
    assert_eq!(
        state.state,
        crate::conversations::AgentRequestState::Declined
    );
    let outcomes = fixture.active().authority.agent_outcomes();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        outcomes[0].outcome.as_ref().unwrap().agent_owner,
        ana.pin.to_string()
    );
}

impl Fixture {
    /// Posts a new specification discussion whose first message carries one attached file, as
    /// the host; returns the discussion, the message and the attachment. `only_me` starts it
    /// owner-only.
    fn post_discussion_with_file(
        &self,
        body: &str,
        name: &str,
        bytes: &[u8],
        only_me: bool,
    ) -> (String, String, crate::attachments::Attachment) {
        let app = self.app();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&self.specification_id),
                &new_id(),
            )
            .unwrap();
        let draft = if only_me {
            app.set_draft_visibility(&draft.id, DiscussionVisibility::OnlyMe)
                .unwrap()
        } else {
            draft
        };
        let draft = app
            .add_draft_attachment(&draft.id, draft.revision, name, bytes)
            .unwrap();
        let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
        let attachment = draft.attachments[0].clone();
        let posted = app
            .submit_message(&draft.id, draft.revision, &new_id())
            .unwrap();
        (posted.conversation_id, posted.message_id, attachment)
    }
}

/// Attachments reach guests as notes on disclosed messages only, and their bytes are served for
/// those messages' digests alone: not for an owner-only discussion, a digest only a draft holds,
/// an unknown digest, and never as a source object.
#[test]
fn attachments_are_noted_and_served_only_for_messages_the_session_disclosed() {
    use crate::collaboration::test_fixture::tiny_png;
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let png = tiny_png(1);
    let (_, message, attachment) =
        fixture.post_discussion_with_file("Look at this", "shot.png", &png, false);
    let (_, _, hidden) = fixture.post_discussion_with_file("Mine", "secret.txt", b"secret", true);
    // A file only a draft holds is not part of any message.
    let app = fixture.app();
    let reply = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &new_id(),
        )
        .unwrap();
    let reply = app
        .add_draft_attachment(&reply.id, reply.revision, "draft.txt", b"unsent")
        .unwrap();
    share.disclose(&app.core, false).unwrap();

    let records = fixture.records();
    let wire = serde_json::to_string(&records).unwrap();
    assert!(
        !wire.contains("shot.png"),
        "durable records carry no attachment"
    );
    let authority = &share.authority;
    let notes = authority.attachment_notes(&records);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].message.to_string(), message.to_lowercase());
    let listed = &notes[0].attachments[0];
    assert_eq!(listed.id.to_string(), attachment.id);
    assert_eq!(
        (
            listed.name.as_str(),
            listed.media_type.as_str(),
            listed.bytes
        ),
        ("shot.png", "image/png", png.len() as u64)
    );
    assert_eq!((listed.width, listed.height), (Some(2), Some(2)));
    assert_eq!(listed.digest.to_string(), attachment.digest);
    assert_eq!(authority.all_attachment_notes(), notes);

    let digest = |hex: &str| Sha256Digest::parse(hex).unwrap();
    assert_eq!(
        authority.attachment_object(&digest(&attachment.digest)),
        Some(png)
    );
    assert_eq!(authority.attachment_object(&digest(&hidden.digest)), None);
    assert_eq!(
        authority.attachment_object(&digest(&reply.attachments[0].digest)),
        None
    );
    assert_eq!(authority.attachment_object(&Sha256Digest([5; 32])), None);
    // The source path never serves an attachment.
    assert_eq!(authority.object(&digest(&attachment.digest)), None);
}

const DESIGN: &str = "designs/checkout.html";
const DESIGN_SOURCE: &str = "<!doctype html>\n<html><body><main><button class=\"pay\">Pay now</button></main></body></html>\n";

impl Fixture {
    /// Writes the host's design into the specification (before sharing, so it is shared).
    fn write_design(&self) {
        std::fs::create_dir_all(self.root.join("spec/designs")).unwrap();
        std::fs::write(self.root.join("spec").join(DESIGN), DESIGN_SOURCE).unwrap();
    }

    /// Sends a design request on the host's design as the host (one element place, no picture)
    /// and returns the wire form its message records: the request a guest sends for that place.
    fn host_design_request(&self) -> crate::collaboration::design_notes::WireDesignRequest {
        use crate::design::requests::{
            DesignAction, DesignDraftInput, DesignPlaceBox, DesignPlaceDetails, DesignPlaceInput,
            DesignPlaceTarget, DesignSubmitRequest, DesignViewport,
        };
        let app = self.app();
        let viewport = DesignViewport {
            width: 393,
            height: 852,
            name: None,
        };
        let place = DesignPlaceInput {
            target: DesignPlaceTarget::Element {
                offset: DESIGN_SOURCE.find("<button").unwrap() as u64,
                stand_in: None,
            },
            specification_id: self.specification_id.clone(),
            screen_path: DESIGN.into(),
            screen_node: None,
            source_revision: crate::files::digest(DESIGN_SOURCE.as_bytes()),
            words: "Bigger".into(),
            details: DesignPlaceDetails {
                // Fractional and negative numbers travel as the details' JSON text.
                bounds: Some(DesignPlaceBox {
                    x: -2.5,
                    y: 410.25,
                    width: 108.0,
                    height: 64.0,
                }),
                viewport: viewport.clone(),
                styles: std::collections::BTreeMap::from([(
                    "color".to_owned(),
                    "rgb(17, 24, 39)".to_owned(),
                )]),
                role: "button".into(),
                name: "Pay now".into(),
                component: None,
            },
        };
        let draft = app
            .save_design_draft(
                &self.specification_id,
                DESIGN,
                None,
                DesignDraftInput {
                    body: String::new(),
                    preferences: ComposerPreferences::default(),
                    visibility: DiscussionVisibility::Everyone,
                    viewport,
                    places: vec![place],
                },
            )
            .unwrap();
        let receipt = app
            .submit_design_request(
                "main",
                DesignSubmitRequest {
                    draft_id: draft.id.clone(),
                    draft_revision: draft.revision,
                    discussion_draft: None,
                    current_place: None,
                    action: DesignAction::Describe,
                    action_detail: None,
                    view_ids: Vec::new(),
                    submission_id: new_id(),
                    content_digest: format!("design-{}", draft.id),
                    to: ComposerRecipient::Chat,
                    answer_only: false,
                    choice: None,
                    refinement_id: None,
                },
                Vec::new(),
            )
            .unwrap();
        crate::collaboration::design_notes::request_of(
            &app.core.reads().unwrap(),
            &receipt.message_id,
        )
        .unwrap()
        .unwrap()
    }

    /// A guest's `CreateDiscussion` that sends `request` with one picture of `picture`'s bytes,
    /// described by `describe`; returns the command, the message and the attachment.
    fn guest_design_command(
        &self,
        request: &crate::collaboration::design_notes::WireDesignRequest,
        picture: &[u8],
        describe: impl FnOnce(&mut crate::collaboration::attachment_notes::WireAttachment),
    ) -> (
        CommandEnvelope,
        String,
        crate::collaboration::attachment_notes::WireAttachment,
    ) {
        use crate::collaboration::design_notes::{DesignPost, WireDesignPicture, WirePictureRole};
        let mut attachment = crate::collaboration::attachment_notes::WireAttachment {
            id: WireUuid(uuid::Uuid::new_v4()),
            name: "screen-1.png".into(),
            media_type: "image/png".into(),
            bytes: picture.len() as u64,
            width: Some(2),
            height: Some(2),
            digest: Sha256Digest::parse(&crate::files::digest(picture)).unwrap(),
        };
        describe(&mut attachment);
        let mut request = request.clone();
        request.pictures = vec![WireDesignPicture {
            ordinal: 1,
            role: WirePictureRole::Request,
            screen_path: DESIGN.into(),
            variant: None,
            place: None,
            attachment: Some(attachment.id),
            no_picture_reason: None,
        }];
        let place = &request.places[0];
        let message = new_id();
        let command = self.command(
            CommandKind::CreateDiscussion,
            json!({
                "conversation": new_id(),
                "space": "Specification",
                "scope": "Inline",
                "anchor": {"source_revision": place.source_revision, "evidence": place.evidence},
                "message": message,
                "body": "Bigger",
                "design": DesignPost {
                    request: request.clone(),
                    attachments: vec![attachment.clone()],
                },
            }),
        );
        (command, message, attachment)
    }
}

/// A guest's design request is accepted only with a picture that member uploaded and the host
/// checked: then the picture becomes the message's attachment under the guest's identity and the
/// request its rows, noted for every member; a picture nobody (or another member) uploaded is
/// refused `ObjectUnavailable`, one its attachment misdescribes `IntegrityFailed`, and uploads
/// that are not a PNG or JPEG picture or do not match their digest are not kept. A Viewer may not
/// send one, as for any message.
#[test]
fn a_guest_design_request_is_recorded_with_the_picture_it_uploaded() {
    use crate::collaboration::design_notes;
    use crate::collaboration::test_fixture::tiny_png;
    let fixture = Fixture::new();
    fixture.write_design();
    fixture.share(false);
    let request = fixture.host_design_request();
    fixture
        .active()
        .disclose(&fixture.app().core, false)
        .unwrap();
    let authority = fixture.active().authority.clone();
    let ana = fixture.member(MemberRole::Commenter);
    let other = fixture.member(MemberRole::Commenter);
    let picture = tiny_png(1);
    let digest = Sha256Digest::parse(&crate::files::digest(&picture)).unwrap();

    let (unknown, unknown_message, _) = fixture.guest_design_command(&request, &picture, |_| {});
    assert_eq!(
        failure(&fixture.run(&ana, &unknown)),
        Some(ErrorCategory::ObjectUnavailable)
    );
    let text_digest = Sha256Digest::parse(&crate::files::digest(b"text")).unwrap();
    assert_eq!(
        authority.upload(other.member, &Sha256Digest([7; 32]), &picture),
        UploadOutcome::Refused
    );
    assert_eq!(
        authority.upload(other.member, &text_digest, b"text"),
        UploadOutcome::Refused
    );
    assert_eq!(
        authority.upload(other.member, &digest, &picture),
        UploadOutcome::Kept
    );
    let (foreign, _, _) = fixture.guest_design_command(&request, &picture, |_| {});
    assert_eq!(
        failure(&fixture.run(&ana, &foreign)),
        Some(ErrorCategory::ObjectUnavailable)
    );

    assert_eq!(
        authority.upload(ana.member, &digest, &picture),
        UploadOutcome::Kept
    );
    let (misdescribed, _, _) =
        fixture.guest_design_command(&request, &picture, |attachment| attachment.width = Some(3));
    assert_eq!(
        failure(&fixture.run(&ana, &misdescribed)),
        Some(ErrorCategory::IntegrityFailed)
    );
    // The refused command used the upload up: the same command again needs it uploaded again.
    let (unuploaded, _, _) = fixture.guest_design_command(&request, &picture, |_| {});
    assert_eq!(
        failure(&fixture.run(&ana, &unuploaded)),
        Some(ErrorCategory::ObjectUnavailable)
    );
    let viewer = fixture.member(MemberRole::Viewer);
    assert_eq!(
        authority.upload(viewer.member, &digest, &picture),
        UploadOutcome::Kept
    );
    let (denied, _, _) = fixture.guest_design_command(&request, &picture, |_| {});
    assert_eq!(
        failure(&fixture.run(&viewer, &denied)),
        Some(ErrorCategory::RoleDenied)
    );

    assert_eq!(
        authority.upload(ana.member, &digest, &picture),
        UploadOutcome::Kept
    );
    // The guest's own name never reaches the record: Open would pick a program by its extension.
    let (accepted, message, attachment) =
        fixture.guest_design_command(&request, &picture, |attachment| {
            attachment.name = "mockup.html".into();
        });
    let receipt = fixture.run(&ana, &accepted);
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    let app = fixture.app();
    let reads = app.core.reads().unwrap();
    let listed = crate::attachments::list(
        &reads,
        crate::attachments::Holder::Message(&message.to_lowercase()),
    )
    .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, attachment.id.to_string());
    assert_eq!(listed[0].digest, digest.to_string());
    assert_eq!(listed[0].name, "screen-1.png");
    let recorded = design_notes::request_of(&reads, &message.to_lowercase())
        .unwrap()
        .unwrap();
    assert_eq!(recorded.places, request.places);
    assert_eq!(recorded.pictures[0].attachment, Some(attachment.id));
    let unrecorded: i64 = reads
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE lower(id)=?1",
            [unknown_message.to_lowercase()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unrecorded, 0, "a refused request records nothing");
    drop(reads);

    let notes = authority.design_notes(&fixture.records());
    let noted = notes
        .iter()
        .find(|note| note.message.to_string() == message.to_lowercase())
        .expect("the guest's request is noted");
    assert_eq!(noted.request, recorded);
    assert_eq!(notes.len(), 2, "the host's own request is noted too");
    // Notes carry no order: compare them by message.
    let by_message = |mut notes: Vec<design_notes::DesignNote>| {
        notes.sort_by_key(|note| note.message.to_string());
        notes
    };
    assert_eq!(by_message(authority.all_design_notes()), by_message(notes));
    // The picture is served to members as an attachment of a disclosed message.
    assert_eq!(authority.attachment_object(&digest), Some(picture));
}

/// The host holds at most one request's pictures per member, in memory only: a further upload is
/// `Busy`, a held picture reaches the object store only when a command records it, and a new
/// connection group of the member forgets what no command used.
#[test]
fn held_uploads_are_bounded_per_member_and_written_only_when_used() {
    use crate::collaboration::test_fixture::tiny_png;
    use crate::design::requests::MAXIMUM_PICTURES;
    let fixture = Fixture::new();
    fixture.write_design();
    fixture.share(false);
    let request = fixture.host_design_request();
    fixture
        .active()
        .disclose(&fixture.app().core, false)
        .unwrap();
    let authority = fixture.active().authority.clone();
    let ana = fixture.member(MemberRole::Commenter);
    let other = fixture.member(MemberRole::Commenter);
    let pictures: Vec<Vec<u8>> = (1..=MAXIMUM_PICTURES as u8 + 1).map(tiny_png).collect();
    let digest = |picture: &[u8]| Sha256Digest::parse(&crate::files::digest(picture)).unwrap();
    let stored = |picture: &[u8]| {
        crate::storage::object_path(fixture.app().core.directory(), &digest(picture).to_string())
            .unwrap()
            .exists()
    };
    for picture in &pictures[..MAXIMUM_PICTURES] {
        assert_eq!(
            authority.upload(ana.member, &digest(picture), picture),
            UploadOutcome::Kept
        );
    }
    // Uploading a held picture again holds nothing more.
    assert_eq!(
        authority.upload(ana.member, &digest(&pictures[0]), &pictures[0]),
        UploadOutcome::Kept
    );
    let extra = &pictures[MAXIMUM_PICTURES];
    assert_eq!(
        authority.upload(ana.member, &digest(extra), extra),
        UploadOutcome::Busy
    );
    // Another member's allowance is its own.
    assert_eq!(
        authority.upload(other.member, &digest(extra), extra),
        UploadOutcome::Kept
    );
    assert!(
        pictures.iter().all(|picture| !stored(picture)),
        "nothing on disk yet"
    );

    let (command, _, _) = fixture.guest_design_command(&request, &pictures[0], |_| {});
    let receipt = fixture.run(&ana, &command);
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    assert!(stored(&pictures[0]));
    assert!(!stored(&pictures[1]));
    // The command used its picture, which frees room for one more.
    assert_eq!(
        authority.upload(ana.member, &digest(extra), extra),
        UploadOutcome::Kept
    );
    assert_eq!(
        authority.upload(ana.member, &digest(&pictures[0]), &pictures[0]),
        UploadOutcome::Busy
    );
    authority.group_started(ana.member);
    assert_eq!(
        authority.upload(ana.member, &digest(&pictures[0]), &pictures[0]),
        UploadOutcome::Kept
    );
    let (forgotten, _, _) = fixture.guest_design_command(&request, &pictures[1], |_| {});
    assert_eq!(
        failure(&fixture.run(&ana, &forgotten)),
        Some(ErrorCategory::ObjectUnavailable)
    );
}

/// A replayed message (same identity, author and body under a new operation) is accepted only
/// with the design request and attachments recorded for it; a different design is refused as a
/// conflict and leaves the recorded rows and attachments as they were.
#[test]
fn a_replayed_design_message_must_carry_the_same_design() {
    use crate::collaboration::design_notes::{self, DesignPost};
    use crate::collaboration::test_fixture::tiny_png;
    let fixture = Fixture::new();
    fixture.write_design();
    fixture.share(false);
    let request = fixture.host_design_request();
    fixture
        .active()
        .disclose(&fixture.app().core, false)
        .unwrap();
    let authority = fixture.active().authority.clone();
    let ana = fixture.member(MemberRole::Commenter);
    let picture = tiny_png(1);
    let digest = Sha256Digest::parse(&crate::files::digest(&picture)).unwrap();
    assert_eq!(
        authority.upload(ana.member, &digest, &picture),
        UploadOutcome::Kept
    );
    let (created, message, _) = fixture.guest_design_command(&request, &picture, |_| {});
    let receipt = fixture.run(&ana, &created);
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    let recorded = || {
        let app = fixture.app();
        let reads = app.core.reads().unwrap();
        design_notes::post_of(&reads, &message.to_lowercase())
            .unwrap()
            .unwrap()
    };
    let before = recorded();
    let replay = |design: &DesignPost| {
        fixture.command(
            CommandKind::PostMessage,
            json!({
                "conversation": created.input["conversation"],
                "message": message,
                "body": "Bigger",
                "design": design,
                "excerpt_replies": [],
            }),
        )
    };
    let mut changed = before.clone();
    changed.request.action_detail = Some("Another detail".into());
    assert_eq!(
        failure(&fixture.run(&ana, &replay(&changed))),
        Some(ErrorCategory::OperationConflict)
    );
    assert_eq!(recorded(), before);
    let same = fixture.run(&ana, &replay(&before));
    assert_eq!(same.state, ReceiptState::Committed, "{same:?}");
    assert_eq!(recorded(), before);

    // A look-again picture names its screen without a place; it is held to a place's path rules.
    assert_eq!(
        authority.upload(ana.member, &digest, &picture),
        UploadOutcome::Kept
    );
    let (mut outside, _, _) = fixture.guest_design_command(&request, &picture, |_| {});
    let shown = &mut outside.input["design"]["request"]["pictures"][0];
    shown["role"] = json!("LookAgain");
    shown["screen_path"] = json!("../outside.html");
    assert_eq!(
        failure(&fixture.run(&ana, &outside)),
        Some(ErrorCategory::InvalidFrame)
    );
}

// ---- Excerpt replies and side chats (SPEC-033 REQ-259) ----

/// Posts a new specification discussion visible to everyone as the host.
fn host_discussion(fixture: &Fixture, body: &str) -> crate::conversations::Submission {
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &new_id(),
        )
        .unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
    app.submit_message(&draft.id, draft.revision, &new_id())
        .unwrap()
}

/// Posts a side chat of `parent`'s message about `excerpt` with `visibility`.
fn host_side_chat(
    fixture: &Fixture,
    parent: &crate::conversations::Submission,
    excerpt: &str,
    visibility: DiscussionVisibility,
    body: &str,
) -> crate::conversations::Submission {
    let app = fixture.app();
    let draft = app
        .start_side_chat_draft(&parent.conversation_id, &parent.message_id, excerpt)
        .unwrap();
    let draft = app.set_draft_visibility(&draft.id, visibility).unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
    app.submit_message(&draft.id, draft.revision, &new_id())
        .unwrap()
}

/// REQ-259.1: the host's excerpt replies follow their message's `MessagePosted` in the same
/// disclosure, so every participant reads them with the message.
#[test]
fn excerpt_share_host_excerpt_replies_follow_their_message() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let app = fixture.app();
    let parent = host_discussion(&fixture, "Ship the export first.");
    share.disclose(&app.core, false).unwrap();
    let draft = app
        .start_reply_draft(&parent.conversation_id, &new_id())
        .unwrap();
    let draft = app
        .add_draft_excerpt_reply(
            &draft.id,
            draft.revision,
            &parent.message_id,
            "the export",
            "Why first?",
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Agreed otherwise.")
        .unwrap();
    let reply = app
        .submit_message(&draft.id, draft.revision, &new_id())
        .unwrap();
    let before = fixture.records().len();
    share.disclose(&app.core, false).unwrap();
    let records = fixture.records();
    assert_eq!(
        kinds(&records[before..]),
        [
            KnownEventKind::MessagePosted,
            KnownEventKind::ExcerptRepliesRecorded
        ]
    );
    let recorded = &records[before + 1];
    assert_eq!(recorded.actor, Actor::Host);
    assert_eq!(
        serde_json::Value::Object(recorded.body.clone()),
        json!({"message": reply.message_id.to_lowercase(), "first": 0, "replies": [
            {"source_message": parent.message_id.to_lowercase(), "excerpt": "the export",
             "note": "Why first?"}
        ]})
    );
    // Disclosed once.
    share.disclose(&app.core, true).unwrap();
    assert_eq!(fixture.records().len(), records.len());
}

/// REQ-259.2, REQ-252.2: a guest's excerpt replies must quote messages of the same discussion
/// the session disclosed; the host records them with the message and announces them in the same
/// batch, which every member receives. A replay must carry the same excerpt replies.
#[test]
fn excerpt_share_a_guests_excerpt_replies_reach_the_host_and_the_session() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let app = fixture.app();
    let parent = host_discussion(&fixture, "Ship the export first.");
    let other = host_discussion(&fixture, "Another topic.");
    share.disclose(&app.core, false).unwrap();
    let ana = fixture.member(MemberRole::Commenter);
    let conversation = parent.conversation_id.to_lowercase();
    let post = |message: &str, source: &str, note: &str| {
        fixture.command(
            CommandKind::PostMessage,
            json!({"conversation": conversation, "message": message, "body": "Agreed otherwise.",
                   "excerpt_replies": [{"source_message": source, "excerpt": "the export",
                                        "note": note}]}),
        )
    };
    let before = fixture.records().len();
    // A message the session never disclosed, and one of another discussion, are refused.
    assert_eq!(
        failure(&fixture.run(&ana, &post(&new_id(), &new_id(), "Why?"))),
        Some(ErrorCategory::InvalidFrame)
    );
    assert_eq!(
        failure(&fixture.run(
            &ana,
            &post(&new_id(), &other.message_id.to_lowercase(), "Why?")
        )),
        Some(ErrorCategory::InvalidFrame)
    );
    assert_eq!(fixture.records().len(), before);
    // A source of the discussion is recorded with the message, in the same batch.
    let message = new_id();
    let source = parent.message_id.to_lowercase();
    let receipt = fixture.run(&ana, &post(&message, &source, "Why first?"));
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    let records = fixture.records();
    assert_eq!(
        kinds(&records[before..]),
        [
            KnownEventKind::MemberAdmitted,
            KnownEventKind::MessagePosted,
            KnownEventKind::ExcerptRepliesRecorded
        ]
    );
    assert_eq!(records[before + 2].actor, Actor::Member(ana.member));
    assert_eq!(
        records[before + 2].body["replies"][0]["note"],
        json!("Why first?")
    );
    let posted = app
        .list_messages(&parent.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|posted| posted.id == message)
        .unwrap();
    assert_eq!(posted.excerpt_replies.len(), 1);
    assert_eq!(
        posted.excerpt_replies[0].source_message_id,
        parent.message_id
    );
    assert_eq!(posted.excerpt_replies[0].note, "Why first?");
    // The same message again under another operation must carry the same excerpt replies.
    assert_eq!(
        failure(&fixture.run(&ana, &post(&message, &source, "Changed"))),
        Some(ErrorCategory::OperationConflict)
    );
    // A replay never adds excerpt replies to the immutable list, nor leaves them out.
    for replies in [
        json!([]),
        json!([{"source_message": source, "excerpt": "the export", "note": "Why first?"},
               {"source_message": source, "excerpt": "first", "note": "Added later"}]),
    ] {
        let replay = fixture.command(
            CommandKind::PostMessage,
            json!({"conversation": conversation, "message": message, "body": "Agreed otherwise.",
                   "excerpt_replies": replies}),
        );
        assert_eq!(
            failure(&fixture.run(&ana, &replay)),
            Some(ErrorCategory::OperationConflict)
        );
    }
    assert_eq!(
        fixture
            .run(&ana, &post(&message, &source, "Why first?"))
            .state,
        ReceiptState::Committed
    );
    assert_eq!(fixture.records().len(), records.len());
    assert_eq!(
        app.list_messages(&parent.conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|posted| posted.id == message)
            .unwrap()
            .excerpt_replies
            .len(),
        1
    );
    // The field is required (strict inputs).
    let missing = fixture.command(
        CommandKind::PostMessage,
        json!({"conversation": conversation, "message": new_id(), "body": "No field"}),
    );
    assert_eq!(
        failure(&fixture.run(&ana, &missing)),
        Some(ErrorCategory::InvalidFrame)
    );
}

/// REQ-259.3, .4: a side chat visible to everyone carries its link with its first message; an
/// Only me side chat (its excerpt and message) and an unposted side chat never reach the session.
#[test]
fn excerpt_share_side_chat_links_travel_only_when_visible_to_everyone() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let app = fixture.app();
    let parent = host_discussion(&fixture, "Ship the export first.");
    share.disclose(&app.core, false).unwrap();
    let before = fixture.records().len();

    let unposted = app
        .start_side_chat_draft(
            &parent.conversation_id,
            &parent.message_id,
            "an unposted excerpt",
        )
        .unwrap();
    // While the specification is shared a side chat starts visible to you only (D10).
    assert_eq!(unposted.visibility, DiscussionVisibility::OnlyMe);
    let unposted = app
        .set_draft_visibility(&unposted.id, DiscussionVisibility::Everyone)
        .unwrap();
    app.save_draft(&unposted.id, unposted.revision, "", "Not sent yet")
        .unwrap();
    host_side_chat(
        &fixture,
        &parent,
        "a private excerpt",
        DiscussionVisibility::OnlyMe,
        "Private side question",
    );
    share.disclose(&app.core, false).unwrap();
    assert_eq!(fixture.records().len(), before);

    let shared = host_side_chat(
        &fixture,
        &parent,
        "the export",
        DiscussionVisibility::Everyone,
        "Side question",
    );
    share.disclose(&app.core, false).unwrap();
    let records = fixture.records();
    assert_eq!(
        kinds(&records[before..]),
        [
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted,
            KnownEventKind::SideChatLinked
        ]
    );
    assert_eq!(
        serde_json::Value::Object(records[before + 2].body.clone()),
        json!({"conversation": shared.conversation_id.to_lowercase(),
               "parent_conversation": parent.conversation_id.to_lowercase(),
               "parent_message": parent.message_id.to_lowercase(),
               "excerpt": "the export"})
    );
    share.disclose(&app.core, true).unwrap();
    assert_eq!(fixture.records().len(), records.len());
    let wire = serde_json::to_string(&records).unwrap();
    for hidden in [
        "an unposted excerpt",
        "Not sent yet",
        "a private excerpt",
        "Private side question",
    ] {
        assert!(!wire.contains(hidden), "{hidden} reached the session");
    }
}

/// REQ-259.3: a guest's side chat names a disclosed message of a disclosed discussion; the host
/// links it, shows it on the parent message and announces the link with the first message.
#[test]
fn excerpt_share_a_guests_side_chat_is_linked_on_the_host() {
    let fixture = Fixture::new();
    fixture.share(false);
    let share = fixture.active();
    let app = fixture.app();
    let parent = host_discussion(&fixture, "Ship the export first.");
    share.disclose(&app.core, false).unwrap();
    let ana = fixture.member(MemberRole::Commenter);
    let create = |conversation: &str, parent_message: &str| {
        fixture.command(
            CommandKind::CreateDiscussion,
            json!({"conversation": conversation, "space": "Specification", "scope": "Global",
                   "message": new_id(), "body": "Side question",
                   "side_chat": {"parent_conversation": parent.conversation_id.to_lowercase(),
                                 "parent_message": parent_message, "excerpt": "the export"}}),
        )
    };
    let before = fixture.records().len();
    assert_eq!(
        failure(&fixture.run(&ana, &create(&new_id(), &new_id()))),
        Some(ErrorCategory::InvalidFrame)
    );
    assert_eq!(fixture.records().len(), before);
    let side = new_id();
    let receipt = fixture.run(&ana, &create(&side, &parent.message_id.to_lowercase()));
    assert_eq!(receipt.state, ReceiptState::Committed, "{receipt:?}");
    let records = fixture.records();
    assert_eq!(
        kinds(&records[before..]),
        [
            KnownEventKind::MemberAdmitted,
            KnownEventKind::DiscussionCreated,
            KnownEventKind::MessagePosted,
            KnownEventKind::SideChatLinked
        ]
    );
    assert_eq!(records[before + 3].body["conversation"], json!(side));
    let linked = app
        .list_messages(&parent.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == parent.message_id)
        .unwrap()
        .side_chats;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].conversation_id, side);
}

#[test]
fn unreadable_share_policy_requires_recovery() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch(
        "CREATE TABLE shares AS SELECT 'test' AS specification_id,
         '00000000-0000-4000-8000-000000000001' AS session,
         '00000000-0000-4000-8000-000000000002' AS epoch,
         'people' AS general_access, 0 AS auto_apply, 'secured' AS join_mode,
         1234 AS enrollment_port, 1235 AS data_port, 'paused' AS state, 0 AS disclosed_after_ordinal;",
    ).unwrap();
    assert!(StoredShare::load(&connection, "test").unwrap().is_some());
    for (access, auto_apply, join_mode, state) in [
        ("unknown", 0, "secured", "paused"),
        ("people", 2, "secured", "paused"),
        ("people", 0, "unknown", "paused"),
        ("people", 0, "secured", "unknown"),
    ] {
        connection
            .execute(
                "UPDATE shares SET general_access=?1, auto_apply=?2, join_mode=?3, state=?4",
                rusqlite::params![access, auto_apply, join_mode, state],
            )
            .unwrap();
        assert!(matches!(
            StoredShare::load(&connection, "test"),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
    }
}

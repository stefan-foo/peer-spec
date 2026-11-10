//! Side chats in the core (SPEC-033 REQ-253, REQ-256, REQ-258, D9, D10, D11, D21): the empty
//! composer boundary, the link's persistence and posting, visibility, the links on the parent
//! message, deletion, independence and the parent's change notices.
use super::*;
use crate::conversations::{DiscussionOwner, Submission};
use crate::preferences::InlineChatDefaults;
use crate::{ChangeKind, agent::ModelRef, agent::ProviderKind};
use std::path::PathBuf;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A specification with one posted parent discussion; the workbench is dropped before the
/// directory is removed.
struct Fixture {
    root: PathBuf,
    app: Option<Workbench>,
    specification_id: String,
}

impl Fixture {
    fn new() -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-spec-side-chats-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Side chats\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        Self {
            root,
            app: Some(app),
            specification_id,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }

    /// Posts `body` as a new discussion; returns its submission.
    fn discussion(&self, body: &str) -> Submission {
        let app = self.app();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&self.specification_id),
                &id(),
            )
            .unwrap();
        post(app, &draft, body)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.app.take());
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn post(app: &Workbench, draft: &Draft, body: &str) -> Submission {
    let saved = app
        .save_draft(&draft.id, draft.revision, &draft.title, body)
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
}

fn side_chat(app: &Workbench, parent: &Submission) -> Draft {
    app.start_side_chat_draft(&parent.conversation_id, &parent.message_id, "the excerpt")
        .unwrap()
}

/// The device's own person as a parent message's author.
fn own_author() -> SideChatParentAuthor {
    SideChatParentAuthor {
        author: crate::conversations::Actor::LocalHuman,
        person: crate::people::PersonRef {
            id: crate::people::SELF_PERSON_ID.into(),
            label: String::new(),
            is_self: true,
            pin: None,
        },
    }
}

fn links(app: &Workbench, parent: &Submission) -> Vec<SideChatLink> {
    app.list_messages(&parent.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == parent.message_id)
        .unwrap()
        .side_chats
}

fn summary_parent(
    app: &Workbench,
    fixture: &Fixture,
    conversation_id: &str,
) -> Option<SideChatParent> {
    app.discussion_summaries(
        &fixture.specification_id,
        None,
        crate::conversations::DiscussionFilter::All,
        crate::conversations::DiscussionSort::LatestActivity,
        None,
    )
    .unwrap()
    .items
    .into_iter()
    .find(|summary| summary.id == conversation_id)
    .unwrap()
    .side_chat_parent
}

fn count(fixture: &Fixture, sql: &str, id: &str) -> i64 {
    fixture
        .database()
        .query_row(sql, [id], |row| row.get(0))
        .unwrap()
}

fn version(fixture: &Fixture, conversation_id: &str) -> i64 {
    count(
        fixture,
        "SELECT version FROM conversations WHERE id=?1",
        conversation_id,
    )
}

#[test]
fn side_chats_use_the_last_model_choice_even_from_an_older_parent() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let reply = app
        .start_reply_draft(&parent.conversation_id, &id())
        .unwrap();
    let parent_model = InlineChatDefaults {
        model: ModelRef::codex("parent-model"),
        reasoning_effort: "high".into(),
    };
    app.save_composer_preferences(
        &reply.id,
        ComposerPreferences {
            model: Some(parent_model.clone()),
            mode: Some(crate::agent::AgentMode::AutoReview),
            ..reply.composer_preferences
        },
    )
    .unwrap();
    let earlier = side_chat(app, &parent);
    let another = fixture.discussion("Another question");
    let reply = app
        .start_reply_draft(&another.conversation_id, &id())
        .unwrap();
    let last_model = InlineChatDefaults {
        model: ModelRef::codex("last-model"),
        reasoning_effort: "low".into(),
    };
    app.save_composer_preferences(
        &reply.id,
        ComposerPreferences {
            model: Some(last_model.clone()),
            ..reply.composer_preferences
        },
    )
    .unwrap();
    let latest = side_chat(app, &parent);
    assert_eq!(latest.composer_preferences.model, Some(last_model));
    assert_eq!(
        latest.composer_preferences.mode,
        Some(crate::agent::AgentMode::AutoReview)
    );
    assert_eq!(
        app.read_draft(&earlier.id)
            .unwrap()
            .composer_preferences
            .model,
        Some(parent_model.clone())
    );
    // An older store may have a parent's explicit model without a discussion seed yet.
    std::fs::remove_file(fixture.root.join("state/inline-chat-defaults.json")).unwrap();
    assert_eq!(
        side_chat(app, &parent).composer_preferences.model,
        Some(parent_model)
    );
}

/// REQ-253.2–4, D21: a side chat starts as a live composer of the parent's specification with
/// your agent and the parent's model and automatic-apply choice; while empty it is stored
/// nowhere; the first non-blank save keeps its link, a blank save forgets it again and the next
/// save keeps it again.
#[test]
fn side_chats_empty_draft_is_forgotten_and_the_first_save_keeps_the_link() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let reply = app
        .start_reply_draft(&parent.conversation_id, &id())
        .unwrap();
    let model = InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Codex,
            model_id: "gpt-test".into(),
        },
        reasoning_effort: "high".into(),
    };
    app.save_composer_preferences(
        &reply.id,
        ComposerPreferences {
            to: ComposerRecipient::Chat,
            model: Some(model.clone()),
            mode: Some(crate::agent::AgentMode::AutoReview),
            specification_changes: Some(crate::agent::SpecificationChanges::Review),
            commands_allowed: false,
            app_screenshots_allowed: false,
        },
    )
    .unwrap();

    let live = side_chat(app, &parent);
    assert_eq!(live.conversation_id, None);
    assert_eq!(live.scope, DiscussionScope::Global);
    assert_eq!(
        live.specification_id.as_deref(),
        Some(fixture.specification_id.as_str())
    );
    assert_eq!(live.visibility, DiscussionVisibility::Everyone);
    assert_eq!(
        live.composer_preferences,
        ComposerPreferences {
            to: ComposerRecipient::OwnAgent,
            model: Some(model),
            mode: Some(crate::agent::AgentMode::AutoReview),
            specification_changes: Some(crate::agent::SpecificationChanges::Review),
            commands_allowed: false,
            app_screenshots_allowed: false,
        }
    );
    let link = SideChatParent {
        conversation_id: parent.conversation_id.clone(),
        message_id: parent.message_id.clone(),
        excerpt: "the excerpt".into(),
        parent_title: Some("Parent question".into()),
        parent_author: Some(own_author()),
    };
    assert_eq!(live.side_chat_parent.as_ref(), Some(&link));
    assert_eq!(
        app.read_draft(&live.id).unwrap().side_chat_parent.as_ref(),
        Some(&link)
    );
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let listed = |app: &Workbench| {
        app.list_drafts(&owner, "")
            .unwrap()
            .into_iter()
            .any(|draft| draft.id == live.id)
    };
    assert!(!listed(app));
    let stored = "SELECT COUNT(*) FROM draft_side_chats WHERE draft_id=?1";
    assert_eq!(count(&fixture, stored, &live.id), 0);

    let blank = app.save_draft(&live.id, live.revision, "", "  ").unwrap();
    assert_eq!(count(&fixture, stored, &live.id), 0);
    let saved = app
        .save_draft(&blank.id, blank.revision, "", "Why this?")
        .unwrap();
    assert_eq!(saved.side_chat_parent.as_ref(), Some(&link));
    assert_eq!(count(&fixture, stored, &live.id), 1);
    assert!(listed(app));

    let cleared = app.save_draft(&saved.id, saved.revision, "", "").unwrap();
    assert_eq!(count(&fixture, stored, &live.id), 0);
    assert!(!listed(app));
    assert_eq!(cleared.side_chat_parent.as_ref(), Some(&link));
    let again = app
        .add_draft_attachment(&cleared.id, cleared.revision, "notes.txt", b"Notes")
        .unwrap();
    assert_eq!(again.side_chat_parent.as_ref(), Some(&link));
    assert_eq!(count(&fixture, stored, &live.id), 1);
}

/// REQ-253.1, REQ-256.1, .3: posting links the side chat to the parent message, keeps the
/// draft's link as evidence and lists the parent in the side chat's summary; the parent message
/// shows the link, an unposted side chat shows none, and other messages none.
#[test]
fn side_chats_posting_links_the_parent_message() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let unposted = side_chat(app, &parent);
    app.save_draft(&unposted.id, unposted.revision, "", "Not sent")
        .unwrap();
    assert!(links(app, &parent).is_empty());

    let posted = post(app, &side_chat(app, &parent), "Side question");
    assert_eq!(
        links(app, &parent),
        [SideChatLink {
            conversation_id: posted.conversation_id.clone(),
            title: "Side question".into(),
            needs_you: false,
        }]
    );
    assert_eq!(
        count(
            &fixture,
            "SELECT COUNT(*) FROM side_chats WHERE conversation_id=?1",
            &posted.conversation_id
        ),
        1
    );
    assert_eq!(
        count(
            &fixture,
            "SELECT COUNT(*) FROM draft_side_chats WHERE draft_id=?1",
            &posted.draft_id
        ),
        1
    );
    let summary = summary_parent(app, &fixture, &posted.conversation_id).unwrap();
    assert_eq!(summary.parent_title.as_deref(), Some("Parent question"));
    assert_eq!(summary.message_id, parent.message_id);
    assert_eq!(summary_parent(app, &fixture, &parent.conversation_id), None);
    let reply = app
        .start_reply_draft(&posted.conversation_id, &id())
        .unwrap();
    assert_eq!(reply.side_chat_parent, Some(summary));
    // A second message of the parent has no links.
    let parent_reply = app
        .start_reply_draft(&parent.conversation_id, &id())
        .unwrap();
    post(app, &parent_reply, "More");
    let messages = app.list_messages(&parent.conversation_id, 0).unwrap();
    assert!(messages[1].side_chats.is_empty());
}

/// D9, REQ-253.6: a side chat has no side chats; a message outside the parent and a blank or
/// too long excerpt are refused.
#[test]
fn side_chats_of_a_side_chat_and_foreign_messages_are_refused() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let other = fixture.discussion("Other question");
    let posted = post(app, &side_chat(app, &parent), "Side question");
    assert!(matches!(
        app.start_side_chat_draft(&posted.conversation_id, &posted.message_id, "nested"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.start_side_chat_draft(&parent.conversation_id, &other.message_id, "elsewhere"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.start_side_chat_draft(&parent.conversation_id, &parent.message_id, " "),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        app.start_side_chat_draft(
            &parent.conversation_id,
            &parent.message_id,
            &"x".repeat(excerpt_replies::MAX_EXCERPT_CHARACTERS + 1)
        ),
        Err(WorkbenchError::Limit(_))
    ));
}

/// D10, REQ-253.6: in a shared specification a side chat starts as Only me with your agent and
/// may become Everyone, keeping its choices; a side chat of an Only me discussion is refused
/// Everyone.
#[test]
fn side_chats_everyone_is_refused_under_an_only_me_parent() {
    use crate::collaboration::hosting::{GeneralAccess, ShareOptions};
    let fixture = Fixture::new();
    let app = fixture.app();
    let everyone = fixture.discussion("Shared parent");
    app.set_collaboration_enabled(true).unwrap();
    app.core
        .shares
        .use_for_tests(crate::collaboration::identity::DeviceIdentity::ephemeral());
    app.share_specification(
        &fixture.specification_id,
        ShareOptions {
            general_access: GeneralAccess::PeopleWithAccess,
            join_mode: crate::collaboration::pairing::JoinMode::Secured,
            auto_apply: true,
            host_label: "Alex".into(),
            include_existing_discussions: true,
        },
    )
    .unwrap();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let private_draft = app.start_chat_draft(&owner, &id()).unwrap();
    let private_draft = app
        .set_draft_visibility(&private_draft.id, DiscussionVisibility::OnlyMe)
        .unwrap();
    let only_me = post(app, &private_draft, "Private parent");

    let open = side_chat(app, &everyone);
    assert_eq!(open.visibility, DiscussionVisibility::OnlyMe);
    assert_eq!(open.composer_preferences.to, ComposerRecipient::OwnAgent);
    let public = app
        .set_draft_visibility(&open.id, DiscussionVisibility::Everyone)
        .unwrap();
    assert_eq!(public.visibility, DiscussionVisibility::Everyone);
    assert_eq!(public.composer_preferences, open.composer_preferences);

    let private = side_chat(app, &only_me);
    assert_eq!(private.visibility, DiscussionVisibility::OnlyMe);
    assert!(matches!(
        app.set_draft_visibility(&private.id, DiscussionVisibility::Everyone),
        Err(WorkbenchError::InvalidInput(_))
    ));
    let saved = app
        .save_draft(&private.id, private.revision, "", "Kept")
        .unwrap();
    assert!(matches!(
        app.set_draft_visibility(&saved.id, DiscussionVisibility::Everyone),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert_eq!(
        app.read_draft(&saved.id).unwrap().visibility,
        DiscussionVisibility::OnlyMe
    );
}

/// REQ-256.3, D10: outside a shared specification a side chat of an Only me discussion is Only
/// me; its link shows for its owner only (an owner-only discussion started by another person is
/// not listed), while a side chat visible to everyone shows whoever started it.
#[test]
fn side_chats_only_me_links_are_hidden_from_others() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let everyone = post(app, &side_chat(app, &parent), "Everyone side chat");
    fixture
        .database()
        .execute(
            "UPDATE conversations SET visibility='only_me' WHERE id=?1",
            [&parent.conversation_id],
        )
        .unwrap();
    let draft = side_chat(app, &parent);
    assert_eq!(draft.visibility, DiscussionVisibility::OnlyMe);
    let private = post(app, &draft, "Private side chat");
    let shown = |app: &Workbench| {
        links(app, &parent)
            .into_iter()
            .map(|link| link.conversation_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown(app),
        [
            private.conversation_id.clone(),
            everyone.conversation_id.clone()
        ]
    );
    // Written by another person: the owner-only side chat is not this reader's.
    let database = fixture.database();
    database
        .execute(
            "INSERT INTO people(id,pin,label,is_self) VALUES('anna',?1,'Anna',0)",
            ["a".repeat(64)],
        )
        .unwrap();
    for conversation_id in [&private.conversation_id, &everyone.conversation_id] {
        database
            .execute(
                "UPDATE message_versions SET person_id='anna'
                 WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
                [conversation_id],
            )
            .unwrap();
    }
    assert_eq!(shown(app), [everyone.conversation_id.clone()]);
}

/// REQ-258.2, D11: deleting the parent keeps its side chats with their link, and the side chat
/// names no parent title; the delete preview counts the side chats it keeps.
#[test]
fn side_chats_deleting_the_parent_keeps_its_side_chats() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let first = post(app, &side_chat(app, &parent), "First side chat");
    post(app, &side_chat(app, &parent), "Second side chat");
    let unposted = side_chat(app, &parent);
    app.save_draft(&unposted.id, unposted.revision, "", "Unposted")
        .unwrap();
    assert_eq!(
        app.preview_discussion_deletion(&first.conversation_id)
            .unwrap()
            .side_chats_kept,
        0
    );
    let preview = app
        .preview_discussion_deletion(&parent.conversation_id)
        .unwrap();
    assert_eq!(preview.side_chats_kept, 2);
    app.delete_discussion(&parent.conversation_id, &preview.revision_token)
        .unwrap();

    let kept = summary_parent(app, &fixture, &first.conversation_id).unwrap();
    assert_eq!(kept.parent_title, None);
    assert_eq!(kept.conversation_id, parent.conversation_id);
    assert_eq!(kept.message_id, parent.message_id);
    assert_eq!(kept.excerpt, "the excerpt");
    assert_eq!(
        count(
            &fixture,
            "SELECT COUNT(*) FROM side_chats WHERE parent_conversation_id=?1",
            &parent.conversation_id
        ),
        2
    );
    assert_eq!(
        app.read_draft(&unposted.id)
            .unwrap()
            .side_chat_parent
            .unwrap()
            .parent_title,
        None
    );
    // The side chat stays usable.
    let reply = app
        .start_reply_draft(&first.conversation_id, &id())
        .unwrap();
    post(app, &reply, "Still here");
}

/// REQ-258.3, REQ-256.4: deleting a side chat removes its link from the parent message, leaves
/// the parent otherwise unchanged and announces the parent.
#[test]
fn side_chats_deleting_a_side_chat_removes_the_parent_link() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let posted = post(app, &side_chat(app, &parent), "Side question");
    let before = app.read_conversation(&parent.conversation_id).unwrap();
    let preview = app
        .preview_discussion_deletion(&posted.conversation_id)
        .unwrap();
    let sequence = app.latest_change_sequence();
    app.delete_discussion(&posted.conversation_id, &preview.revision_token)
        .unwrap();
    assert!(links(app, &parent).is_empty());
    assert_eq!(
        count(
            &fixture,
            "SELECT COUNT(*) FROM side_chats WHERE conversation_id=?1",
            &posted.conversation_id
        ),
        0
    );
    assert_eq!(
        app.read_conversation(&parent.conversation_id).unwrap(),
        before
    );
    assert!(parent_announced(app, sequence, &parent.conversation_id));
}

/// D11, REQ-258.1: resolving or reopening the parent leaves its side chats as they are, and
/// resolving a side chat leaves the parent unresolved.
#[test]
fn side_chats_resolve_does_not_cascade() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let posted = post(app, &side_chat(app, &parent), "Side question");
    let resolve = |conversation_id: &str, resolved: bool| {
        let conversation = app.read_conversation(conversation_id).unwrap();
        app.set_conversation_resolved(
            conversation_id,
            conversation.message_version,
            conversation.resolution_version,
            resolved,
        )
        .unwrap();
    };
    resolve(&parent.conversation_id, true);
    assert!(
        !app.read_conversation(&posted.conversation_id)
            .unwrap()
            .resolved
    );
    resolve(&parent.conversation_id, false);
    resolve(&posted.conversation_id, true);
    assert!(
        !app.read_conversation(&parent.conversation_id)
            .unwrap()
            .resolved
    );
    assert_eq!(links(app, &parent).len(), 1);
}

/// Whether a `ConversationChanged` of `conversation_id` was published after `sequence`.
fn parent_announced(app: &Workbench, sequence: u64, conversation_id: &str) -> bool {
    crate::execution::tests::block_on(app.wait_for_changes(sequence, std::time::Duration::ZERO))
        .unwrap()
        .iter()
        .any(|notice| {
            matches!(&notice.kind, ChangeKind::ConversationChanged { conversation_id: changed, .. }
                if changed == conversation_id)
        })
}

/// REQ-256.4: posting, renaming, resolving and reopening a side chat advance the parent's change
/// version and announce it; a plain reply in the side chat does not.
#[test]
fn side_chats_parent_change_notice_is_published() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let draft = side_chat(app, &parent);
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "Side question")
        .unwrap();
    let mut observed = version(&fixture, &parent.conversation_id);
    let mut sequence = app.latest_change_sequence();
    let mut announced = |what: &str| {
        let now = version(&fixture, &parent.conversation_id);
        assert!(now > observed, "{what} advances the parent's version");
        assert!(
            parent_announced(app, sequence, &parent.conversation_id),
            "{what} announces the parent"
        );
        observed = now;
        sequence = app.latest_change_sequence();
    };
    let posted = app
        .submit_message(&saved.id, saved.revision, &id())
        .unwrap();
    announced("posting");
    let conversation = app.read_conversation(&posted.conversation_id).unwrap();
    app.rename_conversation(&posted.conversation_id, &conversation.title, "Renamed")
        .unwrap();
    announced("renaming");
    assert_eq!(links(app, &parent)[0].title, "Renamed");
    let conversation = app.read_conversation(&posted.conversation_id).unwrap();
    app.set_conversation_resolved(
        &posted.conversation_id,
        conversation.message_version,
        conversation.resolution_version,
        true,
    )
    .unwrap();
    announced("resolving");
    let conversation = app.read_conversation(&posted.conversation_id).unwrap();
    app.set_conversation_resolved(
        &posted.conversation_id,
        conversation.message_version,
        conversation.resolution_version,
        false,
    )
    .unwrap();
    announced("reopening");

    let before = version(&fixture, &parent.conversation_id);
    let reply = app
        .start_reply_draft(&posted.conversation_id, &id())
        .unwrap();
    post(app, &reply, "A plain reply");
    assert_eq!(version(&fixture, &parent.conversation_id), before);
}

/// REQ-254.2, .5: a posted side chat's snapshot names its parent with the parent's current title
/// and message author; renaming the parent advances the side chat's version and announces it, so
/// the snapshot reads the new title, and deleting the parent does the same and the snapshot shows
/// the parent deleted. Other discussions' snapshots name no parent.
#[test]
fn side_chats_snapshot_follows_the_parent_rename_and_deletion() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let parent = fixture.discussion("Parent question");
    let posted = post(app, &side_chat(app, &parent), "Side question");
    let snapshot_parent = |app: &Workbench| {
        app.conversation_snapshot(&posted.conversation_id)
            .unwrap()
            .side_chat_parent
    };
    let read = snapshot_parent(app).unwrap();
    assert_eq!(read.conversation_id, parent.conversation_id);
    assert_eq!(read.message_id, parent.message_id);
    assert_eq!(read.parent_title.as_deref(), Some("Parent question"));
    assert_eq!(read.parent_author, Some(own_author()));
    assert_eq!(
        summary_parent(app, &fixture, &posted.conversation_id),
        Some(read)
    );
    assert_eq!(
        app.conversation_snapshot(&parent.conversation_id)
            .unwrap()
            .side_chat_parent,
        None
    );

    let before = version(&fixture, &posted.conversation_id);
    let sequence = app.latest_change_sequence();
    app.rename_conversation(&parent.conversation_id, "Parent question", "Renamed parent")
        .unwrap();
    assert!(version(&fixture, &posted.conversation_id) > before);
    assert!(parent_announced(app, sequence, &posted.conversation_id));
    assert_eq!(
        snapshot_parent(app).unwrap().parent_title.as_deref(),
        Some("Renamed parent")
    );

    // A plain reply in the parent leaves the side chat as it was.
    let before = version(&fixture, &posted.conversation_id);
    let reply = app
        .start_reply_draft(&parent.conversation_id, &id())
        .unwrap();
    post(app, &reply, "A plain reply");
    assert_eq!(version(&fixture, &posted.conversation_id), before);

    let sequence = app.latest_change_sequence();
    let preview = app
        .preview_discussion_deletion(&parent.conversation_id)
        .unwrap();
    app.delete_discussion(&parent.conversation_id, &preview.revision_token)
        .unwrap();
    assert!(version(&fixture, &posted.conversation_id) > before);
    assert!(parent_announced(app, sequence, &posted.conversation_id));
    let deleted = snapshot_parent(app).unwrap();
    assert_eq!(deleted.parent_title, None);
    assert_eq!(deleted.parent_author, None);
    assert_eq!(deleted.excerpt, "the excerpt");
}

/// REQ-253.3: a side chat of a project discussion belongs to the project, like its parent, and
/// posting links it to the parent message.
#[test]
fn side_chats_of_a_project_discussion_belong_to_the_project() {
    let fixture = Fixture::new();
    let app = fixture.app();
    std::fs::create_dir_all(fixture.root.join("project")).unwrap();
    let project_id = app
        .add_project(
            fixture.root.join("project").to_str().unwrap(),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap()
        .project_id;
    let draft = app
        .start_chat_draft(&DiscussionOwner::project(&project_id), &id())
        .unwrap();
    let parent = post(app, &draft, "Project question");

    let live = side_chat(app, &parent);
    assert_eq!(live.project_id.as_deref(), Some(project_id.as_str()));
    assert_eq!(live.specification_id, None);
    let posted = post(app, &live, "Side question");
    let conversation = app.read_conversation(&posted.conversation_id).unwrap();
    assert_eq!(
        conversation.project_id.as_deref(),
        Some(project_id.as_str())
    );
    assert_eq!(conversation.specification_id, None);
    assert_eq!(
        app.conversation_snapshot(&posted.conversation_id)
            .unwrap()
            .side_chat_parent
            .unwrap()
            .parent_title
            .as_deref(),
        Some("Project question")
    );
    assert_eq!(links(app, &parent).len(), 1);
}

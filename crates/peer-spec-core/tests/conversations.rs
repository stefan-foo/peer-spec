//! Public human-message workflows exercise durable state with real SQLite transactions.
use peer_spec_core::conversations::{ComposerRecipient, DiscussionOwner};
use peer_spec_core::{Workbench, WorkbenchError, discussions::ReattachmentRequest};
use std::path::PathBuf;

struct Fixture {
    root: PathBuf,
    specification_id: String,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-chat-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Unchanged\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap();
        Self {
            root,
            specification_id: spec.id,
        }
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn resolution_target(
    conversation: &peer_spec_core::conversations::Conversation,
) -> peer_spec_core::conversations::ResolutionTarget {
    peer_spec_core::conversations::ResolutionTarget {
        conversation_id: conversation.id.clone(),
        message_version: conversation.message_version,
        resolution_version: conversation.resolution_version,
    }
}

#[test]
fn bulk_resolution_preserves_scope_drafts_history_and_reopens_on_reply() {
    use peer_spec_core::{anchors::Utf16Range, conversations::DiscussionScope};
    let fixture = Fixture::new();
    let app = fixture.app();
    let snapshot = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let mut conversations = Vec::new();
    for inline in [false, false, true] {
        let draft = if inline {
            app.start_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &snapshot.revision,
                Utf16Range::new(0, 5),
            )
            .unwrap()
        } else {
            app.start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &id(),
            )
            .unwrap()
        };
        let saved = app
            .save_draft(&draft.id, draft.revision, "Review", "Original")
            .unwrap();
        let receipt = app
            .submit_message(&saved.id, saved.revision, &id())
            .unwrap();
        conversations.push(app.read_conversation(&receipt.conversation_id).unwrap());
    }
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Unposted", "Retain input")
        .unwrap();
    let targets = conversations[..2]
        .iter()
        .map(resolution_target)
        .collect::<Vec<_>>();
    let resolved = app
        .resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &targets,
        )
        .unwrap();
    assert_eq!(resolved.len(), 2);
    for (before, after) in conversations.iter().zip(&resolved) {
        assert!(after.resolved);
        assert_eq!(after.message_version, before.message_version);
        assert_eq!(after.resolution_version, before.resolution_version + 1);
        assert_eq!(after.read_message_version, before.read_message_version);
        assert_eq!(app.list_messages(&after.id, 0).unwrap()[0].body, "Original");
    }
    assert!(
        !app.read_conversation(&conversations[2].id)
            .unwrap()
            .resolved
    );
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    let events: i64 = fixture
        .database()
        .query_row(
            "SELECT COUNT(*) FROM resolution_events WHERE actor='local-human' AND resolved=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(events, 2);
    drop(app);
    let app = fixture.app();
    assert!(app.read_conversation(&resolved[0].id).unwrap().resolved);
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &[]
        )
        .unwrap()
        .is_empty()
    );
    let reply = app.start_reply_draft(&resolved[0].id, &id()).unwrap();
    let saved = app
        .save_draft(&reply.id, reply.revision, &reply.title, "New concern")
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap();
    assert!(!app.read_conversation(&resolved[0].id).unwrap().resolved);
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Unchanged\n"
    );
}

#[test]
fn bulk_resolution_refuses_stale_membership_duplicates_deletion_and_rolls_back_storage_failure() {
    use peer_spec_core::conversations::DiscussionScope;
    let fixture = Fixture::new();
    let app = fixture.app();
    let mut conversations = Vec::new();
    for _ in 0..2 {
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &id(),
            )
            .unwrap();
        let saved = app
            .save_draft(&draft.id, draft.revision, "Review", "Original")
            .unwrap();
        let receipt = app
            .submit_message(&saved.id, saved.revision, &id())
            .unwrap();
        conversations.push(app.read_conversation(&receipt.conversation_id).unwrap());
    }
    let targets = conversations
        .iter()
        .map(resolution_target)
        .collect::<Vec<_>>();
    let mut stale = targets.clone();
    stale[1].message_version -= 1;
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &stale
        )
        .is_err()
    );
    stale = targets.clone();
    stale[1].resolution_version += 1;
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &stale
        )
        .is_err()
    );
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Inline.into(),
            &targets
        )
        .is_err()
    );
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &[targets[0].clone(), targets[0].clone()]
        )
        .is_err()
    );
    let other = Fixture::new();
    let other_spec = app
        .open_specification(other.root.join("spec").to_str().unwrap())
        .unwrap();
    assert!(
        app.resolve_discussions(&other_spec.id, DiscussionScope::Global.into(), &targets)
            .is_err()
    );
    let database = fixture.database();
    database.execute_batch(&format!("CREATE TRIGGER refuse_resolution BEFORE INSERT ON resolution_events WHEN NEW.conversation_id='{}' BEGIN SELECT RAISE(ABORT,'fixture failure'); END;", conversations[1].id)).unwrap();
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &targets
        )
        .is_err()
    );
    for conversation in &conversations {
        assert_eq!(
            app.read_conversation(&conversation.id).unwrap(),
            *conversation
        );
    }
    assert_eq!(
        database
            .query_row("SELECT COUNT(*) FROM resolution_events", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    database
        .execute_batch("DROP TRIGGER refuse_resolution;")
        .unwrap();
    let preview = app
        .preview_discussion_deletion(&conversations[1].id)
        .unwrap();
    app.delete_discussion(&conversations[1].id, &preview.revision_token)
        .unwrap();
    assert!(
        app.resolve_discussions(
            &fixture.specification_id,
            DiscussionScope::Global.into(),
            &targets
        )
        .is_err()
    );
    assert_eq!(
        app.read_conversation(&conversations[0].id).unwrap(),
        conversations[0]
    );
}

#[test]
fn drafts_page_by_latest_message_across_restart_and_replies() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let mut created = Vec::new();
    for index in 0..55 {
        // UUID order deliberately differs from creation order.
        let draft_id = uuid::Uuid::from_u128(((index * 17) % 55 + 1) as u128).to_string();
        let draft = app
            .start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &draft_id,
            )
            .unwrap();
        let saved = app
            .save_draft(&draft.id, draft.revision, "Discussion", "Comment")
            .unwrap();
        app.submit_message(&saved.id, saved.revision, &id())
            .unwrap();
        created.push(saved.id);
    }
    let oldest = app.read_draft(&created[0]).unwrap();
    let edited = app
        .save_draft(&oldest.id, oldest.revision, "Older discussion", "New reply")
        .unwrap();
    app.submit_message(&edited.id, edited.revision, &id())
        .unwrap();
    drop(app);
    let app = fixture.app();
    let first = app
        .list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            "",
        )
        .unwrap();
    assert_eq!(first.len(), 50);
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let newest = app
        .save_draft(&draft.id, draft.revision, "Newest", "Comment")
        .unwrap();
    let second = app
        .list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            &first.last().unwrap().id,
        )
        .unwrap();
    let actual: Vec<_> = first
        .iter()
        .chain(&second)
        .map(|draft| draft.id.clone())
        .collect();
    let expected = std::iter::once(created[0].clone())
        .chain(created[1..].iter().rev().cloned())
        .collect::<Vec<_>>();
    assert_eq!(actual, expected);
    assert!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            &second.last().unwrap().id
        )
        .unwrap()
        .is_empty()
    );
    // A persisted agent response participates in the same global message order.
    let conversation_id = app
        .read_draft(&created[1])
        .unwrap()
        .conversation_id
        .unwrap();
    let database = fixture.database();
    let message_id = id();
    database.execute("INSERT INTO messages(id,conversation_id,version,actor) VALUES(?1,?2,1,'codex:fixture')",
        rusqlite::params![message_id, conversation_id]).unwrap();
    database.execute("INSERT INTO message_versions(message_id,version,body,actor) VALUES(?1,1,'Answer','codex:fixture')", [&message_id]).unwrap();
    database
        .execute(
            "UPDATE conversations SET message_version=message_version+1 WHERE id=?1",
            [&conversation_id],
        )
        .unwrap();
    let conversation = app.read_conversation(&conversation_id).unwrap();
    assert_eq!(conversation.latest_message_ordinal, Some(57));
    assert_eq!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            ""
        )
        .unwrap()[1]
            .id,
        created[1]
    );
    app.mark_conversation_read(&conversation_id, conversation.message_version)
        .unwrap();
    assert_eq!(
        app.read_conversation(&conversation_id)
            .unwrap()
            .latest_message_ordinal,
        Some(57)
    );
    assert_eq!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            ""
        )
        .unwrap()[0]
            .id,
        newest.id
    );
    assert!(matches!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id()
        ),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn unnamed_global_submission_gets_a_durable_provider_replaceable_title() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let body = format!("  Review\n{}  ", "🚀".repeat(100));
    let draft = app
        .save_draft(&draft.id, draft.revision, "  ", &body)
        .unwrap();
    let submission_id = id();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &submission_id)
        .unwrap();
    let conversation = app.read_conversation(&receipt.conversation_id).unwrap();
    assert_eq!(conversation.title.chars().count(), 80);
    assert!(conversation.title.starts_with("Review 🚀"));
    assert_eq!(app.read_draft(&draft.id).unwrap().title, conversation.title);
    assert_eq!(
        app.list_messages(&conversation.id, 0).unwrap()[0].body,
        body
    );
    assert_eq!(
        app.submit_message(&draft.id, draft.revision, &submission_id)
            .unwrap(),
        receipt
    );
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT title_origin FROM conversations WHERE id=?1",
                [&conversation.id],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        "fallback"
    );
    drop(app);
    assert_eq!(
        fixture
            .app()
            .read_conversation(&conversation.id)
            .unwrap()
            .title,
        conversation.title
    );
}

#[test]
fn inline_title_uses_first_sentence_and_replaces_the_legacy_placeholder() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let body = "  Review\nthis passage? More detail follows.";
    for legacy in [false, true] {
        let draft = app
            .start_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &source.revision,
                Utf16Range::new(2, 11),
            )
            .unwrap();
        assert!(draft.title.is_empty());
        let draft = app
            .save_draft(
                &draft.id,
                draft.revision,
                if legacy {
                    "Source discussion"
                } else {
                    &draft.title
                },
                body,
            )
            .unwrap();
        let receipt = app
            .submit_message(&draft.id, draft.revision, &id())
            .unwrap();
        let conversation = app.read_conversation(&receipt.conversation_id).unwrap();
        assert_eq!(conversation.title, "Review this passage?");
        assert_eq!(app.read_draft(&draft.id).unwrap().title, conversation.title);
    }
}

#[test]
fn empty_global_and_inline_composers_are_live_only() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let global = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let inline = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    assert!(
        app.read_discussion_anchor(&inline.id, None)
            .unwrap()
            .is_some()
    );
    assert!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            ""
        )
        .unwrap()
        .is_empty()
    );
    let database = fixture.database();
    for table in ["drafts", "draft_versions", "discussion_anchors"] {
        assert_eq!(
            database
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
    }
    drop(app);
    let restarted = fixture.app();
    assert!(restarted.read_draft(&global.id).is_err());
    assert!(restarted.read_draft(&inline.id).is_err());
}

#[test]
fn a_new_specification_draft_reopens_the_global_composer_and_preserves_other_work() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let other_path = fixture.root.join("other");
    std::fs::create_dir(&other_path).unwrap();
    std::fs::write(other_path.join("README.md"), "# Other\n").unwrap();
    let other = app
        .open_specification(other_path.to_str().unwrap())
        .unwrap();
    let other_owner = DiscussionOwner::specification(&other.id);
    let unrelated = app.start_chat_draft(&other_owner, &id()).unwrap();
    let unrelated = app
        .save_draft(&unrelated.id, unrelated.revision, "", "Other draft")
        .unwrap();

    let posted = app.start_chat_draft(&owner, &id()).unwrap();
    let posted = app
        .save_draft(&posted.id, posted.revision, "", "Posted")
        .unwrap();
    let receipt = app
        .submit_message(&posted.id, posted.revision, &id())
        .unwrap();
    let reply = app
        .start_reply_draft(&receipt.conversation_id, &id())
        .unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, "", "Unsent reply")
        .unwrap();

    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    // The app's windows share this Workbench. Both requests get the same composer ID.
    let global = std::thread::scope(|scope| {
        let first = scope.spawn(|| app.start_chat_draft(&owner, &id()).unwrap());
        let second = app.start_chat_draft(&owner, &id()).unwrap();
        assert_eq!(first.join().unwrap(), second);
        second
    });
    let global = app
        .save_draft(
            &global.id,
            global.revision,
            "Work in progress",
            "Keep this text",
        )
        .unwrap();
    let global = app
        .add_draft_attachment(
            &global.id,
            global.revision,
            "notes.md",
            b"Keep the attachment",
        )
        .unwrap();
    let inline = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let inline = app
        .save_draft(&inline.id, inline.revision, "", "Separate inline draft")
        .unwrap();
    assert_eq!(app.start_chat_draft(&owner, &id()).unwrap(), global);
    drop(app);
    let app = fixture.app();
    assert_eq!(app.start_chat_draft(&owner, &id()).unwrap(), global);
    assert_eq!(app.start_chat_draft(&owner, &global.id).unwrap(), global);
    assert_eq!(app.read_draft(&inline.id).unwrap(), inline);
    assert!(
        app.read_discussion_anchor(&inline.id, None)
            .unwrap()
            .is_some()
    );
    let global_receipt = app
        .submit_message(&global.id, global.revision, &id())
        .unwrap();
    let fresh = app.start_chat_draft(&owner, &id()).unwrap();
    assert_ne!(fresh.id, global.id);
    assert_eq!(fresh.body, "");
    assert_eq!(
        app.list_messages(&global_receipt.conversation_id, 0)
            .unwrap()[0]
            .attachments,
        global.attachments
    );
    assert_eq!(app.read_draft(&unrelated.id).unwrap(), unrelated);
    assert_eq!(app.read_draft(&reply.id).unwrap().body, "Unsent reply");
    assert_eq!(
        app.list_messages(&receipt.conversation_id, 0).unwrap()[0].body,
        "Posted"
    );
}

#[test]
fn a_new_specification_draft_uses_the_latest_legacy_global_without_deleting_older_work() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let owner = DiscussionOwner::specification(&fixture.specification_id);
    let older = app.start_chat_draft(&owner, &id()).unwrap();
    let older = app
        .save_draft(&older.id, older.revision, "", "Older draft")
        .unwrap();
    drop(app);
    // Previous stores can contain several unsent global drafts. Their row order is the same
    // creation order used by list_drafts.
    let newer = id();
    {
        let db = fixture.database();
        let transaction = db.unchecked_transaction().unwrap();
        transaction.execute(
            "INSERT INTO drafts(id,specification_id,revision,scope,composer_preferences)
             SELECT ?2,specification_id,revision,scope,composer_preferences FROM drafts WHERE id=?1",
            rusqlite::params![older.id, newer],
        ).unwrap();
        transaction.execute(
            "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,'','Newer draft')",
            rusqlite::params![newer, older.revision],
        ).unwrap();
        transaction.commit().unwrap();
    }
    let app = fixture.app();
    let reopened = app.start_chat_draft(&owner, &id()).unwrap();
    assert_eq!(reopened.id, newer);
    assert_eq!(reopened.body, "Newer draft");
    assert_eq!(app.read_draft(&older.id).unwrap(), older);
    app.submit_message(&reopened.id, reopened.revision, &id())
        .unwrap();
    assert_eq!(app.start_chat_draft(&owner, &id()).unwrap(), older);
}

#[test]
fn clearing_unposted_drafts_removes_storage_and_keeps_live_anchor_and_cas() {
    use peer_spec_core::anchors::Utf16Range;
    for inline in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let draft = if inline {
            let source = app
                .read_document(&fixture.specification_id, "README.md")
                .unwrap();
            app.start_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &source.revision,
                Utf16Range::new(2, 11),
            )
            .unwrap()
        } else {
            app.start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &id(),
            )
            .unwrap()
        };
        let saved = app
            .save_draft(&draft.id, draft.revision, "Draft title", "Saved text")
            .unwrap();
        let cleared = app
            .save_draft(&saved.id, saved.revision, "Draft title", "  \n\t")
            .unwrap();
        assert_eq!(cleared.revision, saved.revision + 1);
        assert_eq!(cleared.body, "  \n\t");
        assert_eq!(app.read_draft(&cleared.id).unwrap(), cleared);
        assert!(matches!(
            app.save_draft(&cleared.id, saved.revision, "Stale", "Late"),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(
            app.list_drafts(
                &DiscussionOwner::specification(&fixture.specification_id),
                ""
            )
            .unwrap()
            .is_empty()
        );
        let database = fixture.database();
        for table in ["drafts", "draft_versions", "discussion_anchors"] {
            assert_eq!(
                database
                    .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .unwrap(),
                0
            );
        }
        assert!(matches!(
            app.submit_message(&saved.id, saved.revision, &id()),
            Err(WorkbenchError::Unavailable(_))
        ));
        if inline {
            assert!(
                app.read_discussion_anchor(&cleared.id, None)
                    .unwrap()
                    .is_some()
            );
        }
        let retyped = app
            .save_draft(&cleared.id, cleared.revision, "Draft title", "Retyped")
            .unwrap();
        assert_eq!(retyped.revision, cleared.revision + 1);
        let cleared_again = app
            .save_draft(&retyped.id, retyped.revision, "Draft title", "")
            .unwrap();
        drop(app);
        let restarted = fixture.app();
        assert!(restarted.read_draft(&cleared_again.id).is_err());
        assert!(
            restarted
                .list_drafts(
                    &DiscussionOwner::specification(&fixture.specification_id),
                    ""
                )
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn clearing_reply_discards_unsubmitted_versions_without_erasing_history() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let first = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let first = app
        .save_draft(&first.id, first.revision, "Thread", "Original")
        .unwrap();
    let original = app
        .submit_message(&first.id, first.revision, &id())
        .unwrap();
    let reply = app
        .start_reply_draft(&original.conversation_id, &id())
        .unwrap();
    let saved_reply = app
        .save_draft(&reply.id, reply.revision, &reply.title, "Reply to discard")
        .unwrap();
    let cleared = app
        .save_draft(&saved_reply.id, saved_reply.revision, &reply.title, " \t")
        .unwrap();
    assert_eq!(app.read_draft(&cleared.id).unwrap().body, " \t");
    let database = fixture.database();
    assert_eq!(
        database
            .query_row(
                "SELECT COUNT(*) FROM drafts WHERE id=?1",
                [&reply.id],
                |row| { row.get::<_, i64>(0) }
            )
            .unwrap(),
        0
    );
    assert!(matches!(
        app.submit_message(&saved_reply.id, saved_reply.revision, &id()),
        Err(WorkbenchError::Unavailable(_))
    ));
    let posted_reply = app
        .save_draft(&cleared.id, cleared.revision, &reply.title, "Retyped reply")
        .unwrap();
    let receipt = app
        .submit_message(&posted_reply.id, posted_reply.revision, &id())
        .unwrap();
    let after_post = app.read_draft(&reply.id).unwrap();
    let unsaved = app
        .save_draft(&reply.id, after_post.revision, &reply.title, "Later draft")
        .unwrap();
    let cleared_again = app
        .save_draft(&reply.id, unsaved.revision, &reply.title, "")
        .unwrap();
    assert_eq!(
        database
            .query_row(
                "SELECT body FROM draft_versions WHERE draft_id=?1 AND revision=?2",
                rusqlite::params![reply.id, posted_reply.revision],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        "Retyped reply"
    );
    assert_eq!(
        database
            .query_row(
                "SELECT body FROM draft_versions WHERE draft_id=?1 AND revision=?2",
                rusqlite::params![reply.id, cleared_again.revision],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
        ""
    );
    assert_eq!(
        database
            .query_row(
                "SELECT COUNT(*) FROM draft_versions WHERE draft_id=?1 AND revision=?2",
                rusqlite::params![reply.id, unsaved.revision],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        0
    );
    assert_eq!(
        app.list_messages(&original.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        app.submit_message(&reply.id, posted_reply.revision, &receipt.id)
            .unwrap(),
        receipt
    );
}

#[test]
fn first_submit_reconciles_after_restart_and_preserves_a_newer_draft() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft_id = id();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &draft_id,
        )
        .unwrap();
    assert!(
        app.list_conversations(&fixture.specification_id, 0)
            .unwrap()
            .is_empty()
    );
    let submitted = app
        .save_draft(&draft.id, draft.revision, "Retry policy", "First message")
        .unwrap();
    let newer = app
        .save_draft(
            &draft.id,
            submitted.revision,
            "Retry policy",
            "Still typing 🚀",
        )
        .unwrap();
    assert!(matches!(
        app.save_draft(&draft.id, submitted.revision, "Stale", "Overwrite"),
        Err(WorkbenchError::Conflict(_))
    ));
    let request = id();
    let receipt = app
        .submit_message(&draft.id, submitted.revision, &request)
        .unwrap();
    let saved = app.read_draft(&draft.id).unwrap();
    assert_eq!(saved.body, newer.body);
    assert_eq!(saved.revision, newer.revision);
    assert_eq!(
        saved.conversation_id.as_deref(),
        Some(receipt.conversation_id.as_str())
    );
    drop(app);

    let restarted = fixture.app();
    assert_eq!(
        restarted
            .submit_message(&draft.id, submitted.revision, &request)
            .unwrap(),
        receipt
    );
    assert_eq!(
        restarted
            .start_chat_draft(
                &DiscussionOwner::specification(&fixture.specification_id),
                &draft_id
            )
            .unwrap()
            .body,
        newer.body
    );
    assert_eq!(
        restarted
            .list_conversations(&fixture.specification_id, 0)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        restarted
            .list_messages(&receipt.conversation_id, 0)
            .unwrap()[0]
            .body,
        "First message"
    );
    assert!(matches!(
        restarted.submit_message(&draft.id, submitted.revision, &id()),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        restarted.submit_message(&draft.id, newer.revision, &request),
        Err(WorkbenchError::Conflict(_))
    ));
    let second = restarted
        .submit_message(&draft.id, newer.revision, &id())
        .unwrap();
    assert_eq!(second.conversation_id, receipt.conversation_id);
    assert!(restarted.read_draft(&draft.id).unwrap().body.is_empty());
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Unchanged\n"
    );
}

#[test]
fn failed_first_commit_preserves_input_and_retry_cannot_duplicate_a_message() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Failure", "Keep my input")
        .unwrap();
    let connection = fixture.database();
    connection.execute_batch("CREATE TABLE commit_failure(project_id TEXT REFERENCES projects(id) DEFERRABLE INITIALLY DEFERRED); CREATE TRIGGER fail_submission AFTER INSERT ON submissions BEGIN INSERT INTO commit_failure VALUES('missing-project'); END;").unwrap();
    let request = id();
    assert!(matches!(
        app.submit_message(&draft.id, draft.revision, &request),
        Err(WorkbenchError::Storage(_))
    ));
    assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
    assert!(
        app.list_conversations(&fixture.specification_id, 0)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    connection
        .execute_batch("DROP TRIGGER fail_submission;")
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &request)
        .unwrap();
    assert_eq!(
        app.submit_message(&draft.id, draft.revision, &request)
            .unwrap(),
        receipt
    );
    assert_eq!(
        app.list_messages(&receipt.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn corrections_retain_history_and_resolution_cannot_hide_newer_human_work() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Review", "Original")
        .unwrap();
    let first = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let before = app.read_conversation(&first.conversation_id).unwrap();
    let corrected = app
        .correct_message(&first.message_id, 1, "Corrected")
        .unwrap();
    assert_eq!(corrected.version, 2);
    assert!(matches!(
        app.correct_message(&first.message_id, 1, "Stale correction"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.set_conversation_resolved(
            &before.id,
            before.message_version,
            before.resolution_version,
            true
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let history = app.message_history(&first.message_id, 0).unwrap();
    assert_eq!(
        history.iter().map(|m| m.body.as_str()).collect::<Vec<_>>(),
        ["Original", "Corrected"]
    );
    assert!(history.iter().all(|m| m.actor == "local-human"));

    let current = app.read_conversation(&before.id).unwrap();
    let resolved = app
        .set_conversation_resolved(
            &current.id,
            current.message_version,
            current.resolution_version,
            true,
        )
        .unwrap();
    assert!(resolved.resolved);
    let reply = app.start_reply_draft(&current.id, &id()).unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, &reply.title, "New concern")
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    let reopened = app.read_conversation(&current.id).unwrap();
    assert!(!reopened.resolved);
    assert_eq!(reopened.resolution_version, resolved.resolution_version + 1);
    assert!(matches!(
        app.set_conversation_resolved(
            &resolved.id,
            resolved.message_version,
            resolved.resolution_version,
            true
        ),
        Err(WorkbenchError::Conflict(_))
    ));
}

#[test]
fn transcript_pages_keep_submission_order_across_correction_and_restart() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let mut draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let mut conversation_id = String::new();
    for index in 0..53 {
        draft = app
            .save_draft(
                &draft.id,
                draft.revision,
                "Paged",
                &format!("Message {index}"),
            )
            .unwrap();
        conversation_id = app
            .submit_message(&draft.id, draft.revision, &id())
            .unwrap()
            .conversation_id;
        draft = app.read_draft(&draft.id).unwrap();
    }
    let first = app.list_messages(&conversation_id, 0).unwrap();
    assert_eq!(first.len(), 50);
    app.correct_message(&first[0].id, 1, "Corrected first")
        .unwrap();
    drop(app);
    let restarted = fixture.app();
    let second = restarted
        .list_messages(&conversation_id, first.last().unwrap().ordinal)
        .unwrap();
    assert_eq!(second.len(), 3);
    assert_eq!(second[0].body, "Message 50");
    assert!(
        restarted
            .list_messages(&conversation_id, second.last().unwrap().ordinal)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        restarted.list_messages(&conversation_id, 0).unwrap()[0].body,
        "Corrected first"
    );
}

#[test]
fn message_rendering_preserves_source_without_activating_markup_links_or_commands() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = "@ask stays human text\n\n<script>alert('unsafe')</script>\n\n[remote](https://example.com) ![image](../secret.png)\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n```mermaid\nflowchart LR\n A --> B\n```\n";
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Formatting", source)
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let messages = app.list_messages(&receipt.conversation_id, 0).unwrap();
    let message = &messages[0];
    assert_eq!(message.body, source);
    assert!(message.html.contains("<table>"));
    assert!(message.html.contains("language-mermaid"));
    assert!(message.html.contains("&lt;script&gt;"));
    assert!(!message.html.contains("<script>"));
    assert!(!message.html.contains("href="));
    assert!(!message.html.contains("src="));
    assert_eq!(message.actor, "local-human");
    assert!(matches!(
        app.save_draft(
            &draft.id,
            draft.revision + 1,
            "Formatting",
            &"x".repeat(64 * 1024 + 1)
        ),
        Err(WorkbenchError::Limit(_))
    ));
}

#[test]
fn anchored_draft_retains_original_source_across_restart_changes_and_missing_files() {
    use peer_spec_core::anchors::{AnchorResolution, Utf16Range};
    use peer_spec_core::discussions::DiscussionAttachment;
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft_id = id();
    let draft = app
        .start_discussion_draft(
            &fixture.specification_id,
            &draft_id,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Original passage",
            "Discuss this",
        )
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    drop(app);
    let restarted = fixture.app();
    let retained = restarted
        .read_discussion_anchor(&draft_id, None)
        .unwrap()
        .unwrap();
    assert_eq!(retained.original.selected_source(), "Unchanged");
    assert!(matches!(
        retained.current,
        DiscussionAttachment::Located(AnchorResolution::Attached(_))
    ));
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Unchanged\n\nUnchanged\n",
    )
    .unwrap();
    let duplicate = restarted
        .read_discussion_anchor(&draft_id, None)
        .unwrap()
        .unwrap();
    assert!(matches!(
        duplicate.current,
        DiscussionAttachment::Located(AnchorResolution::Attached(attachment))
            if attachment.range().start() == 2
    ));
    let retry = restarted
        .start_discussion_draft(
            &fixture.specification_id,
            &draft_id,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    assert_eq!(
        retry.conversation_id.as_deref(),
        Some(receipt.conversation_id.as_str())
    );
    assert!(
        restarted
            .start_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &source.revision,
                Utf16Range::new(2, 11)
            )
            .is_err()
    );
    std::fs::remove_file(fixture.root.join("spec/README.md")).unwrap();
    let missing = restarted
        .read_discussion_anchor(&draft_id, None)
        .unwrap()
        .unwrap();
    assert_eq!(missing.original, retained.original);
    assert!(matches!(
        missing.current,
        DiscussionAttachment::SourceUnavailable(_)
    ));
    assert_eq!(
        restarted
            .list_messages(&receipt.conversation_id, 0)
            .unwrap()[0]
            .body,
        "Discuss this"
    );
}

#[test]
fn edited_diagram_keeps_thread_and_replies_across_atomic_saves_and_restart() {
    use peer_spec_core::anchors::{AnchorKind, AnchorResolution, Utf16Range};
    use peer_spec_core::discussions::DiscussionAttachment;
    let fixture = Fixture::new();
    let original = "# Flow\n\n```mermaid\nflowchart TD\nA-->B\n```\n\n# Notes\n";
    let source_path = fixture.root.join("spec/README.md");
    std::fs::write(&source_path, original).unwrap();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let range = pulldown_cmark::Parser::new(original)
        .into_offset_iter()
        .find_map(|(event, range)| {
            matches!(
                event,
                pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
            )
            .then_some(range)
        })
        .unwrap();
    let draft = app
        .start_inline_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(range.start as u64, range.end as u64),
            AnchorKind::WholeDiagram,
            None,
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Flow", "Add the retry path.")
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    drop(app);

    for (index, edge) in ["A-->C\nC-->D", "A-->E\nE-->F\nF-->A"].iter().enumerate() {
        let changed = original.replace("A-->B", edge);
        let temporary = fixture.root.join("spec/saved.md");
        std::fs::write(&temporary, &changed).unwrap();
        std::fs::rename(&temporary, &source_path).unwrap();
        let app = fixture.app();
        let anchor = app
            .read_conversation_anchor(&receipt.conversation_id, None)
            .unwrap()
            .unwrap();
        assert_eq!(anchor.original.selected_source(), &original[range.clone()]);
        assert_eq!(anchor.attachment_version, 1);
        let DiscussionAttachment::Located(AnchorResolution::Attached(attachment)) = anchor.current
        else {
            panic!("edited diagram lost its discussion after reopening");
        };
        let selected =
            &changed[attachment.range().start() as usize..attachment.range().end() as usize];
        assert!(selected.starts_with("```mermaid"));
        assert!(selected.contains(edge));
        assert_eq!(
            attachment.revision(),
            app.read_document(&fixture.specification_id, "README.md")
                .unwrap()
                .revision
        );
        let reply = app
            .start_reply_draft(&receipt.conversation_id, &id())
            .unwrap();
        let reply = app
            .save_draft(
                &reply.id,
                reply.revision,
                "Flow",
                "Continue reviewing this diagram.",
            )
            .unwrap();
        let posted = app
            .submit_message(&reply.id, reply.revision, &id())
            .unwrap();
        assert_eq!(posted.conversation_id, receipt.conversation_id);
        assert_eq!(
            app.list_messages(&receipt.conversation_id, 0)
                .unwrap()
                .len(),
            index + 2
        );
        assert!(
            app.list_reattachments(&receipt.conversation_id, 0)
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn reattachment_preserves_original_and_reconciles_retry_while_read_cursor_is_monotonic() {
    use peer_spec_core::{
        anchors::{AnchorKind, AnchorResolution, Utf16Range},
        discussions::DiscussionAttachment,
    };
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Inline", "First")
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let thread = &receipt.conversation_id;
    app.mark_conversation_read(thread, 1).unwrap();
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Replacement 🚀
",
    )
    .unwrap();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let request = id();
    let attached = app
        .reattach_discussion(
            thread,
            &request,
            ReattachmentRequest {
                expected_anchor_version: 1,
                relative_path: "README.md",
                expected_revision: &source.revision,
                selection: Utf16Range::new(2, 16),
                kind: AnchorKind::Passage,
            },
        )
        .unwrap();
    assert_eq!(attached.original.selected_source(), "Unchanged");
    assert_eq!(attached.attachment_version, 2);
    assert!(matches!(
        attached.current,
        DiscussionAttachment::Located(AnchorResolution::Attached(_))
    ));
    assert!(matches!(
        app.reattach_discussion(
            thread,
            &id(),
            ReattachmentRequest {
                expected_anchor_version: 1,
                relative_path: "README.md",
                expected_revision: &source.revision,
                selection: Utf16Range::new(2, 16),
                kind: AnchorKind::Passage,
            }
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let reply = app.start_reply_draft(thread, &id()).unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, "Inline", "Second")
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    // The author's own reply is read at post time; an older acknowledgement never moves it back.
    assert_eq!(
        app.mark_conversation_read(thread, 0)
            .unwrap()
            .read_message_version,
        2
    );
    assert!(matches!(
        app.mark_conversation_read(thread, 3),
        Err(WorkbenchError::Conflict(_))
    ));
    drop(app);
    let app = fixture.app();
    let retry = app
        .reattach_discussion(
            thread,
            &request,
            ReattachmentRequest {
                expected_anchor_version: 1,
                relative_path: "README.md",
                expected_revision: &source.revision,
                selection: Utf16Range::new(2, 16),
                kind: AnchorKind::Passage,
            },
        )
        .unwrap();
    assert_eq!(retry.attachment_version, 2);
    assert_eq!(
        app.read_discussion_anchor(&reply.id, None)
            .unwrap()
            .unwrap()
            .attachment_version,
        2
    );
    let events = app.list_reattachments(thread, 0).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].actor, "local-human");
    assert_eq!(events[0].anchor.selected_source(), "Replacement 🚀");
    assert!(app.list_reattachments(thread, 2).unwrap().is_empty());
    assert_eq!(
        app.read_conversation(thread).unwrap().read_message_version,
        2
    );
}

#[test]
fn whole_diagram_requires_exact_closed_mermaid_fence() {
    use peer_spec_core::anchors::{AnchorKind, Utf16Range};
    let fixture = Fixture::new();
    let app = fixture.app();
    let text = "# Intro\n\n```mermaid\ngraph TD; A-->B\n```\n";
    std::fs::write(fixture.root.join("spec/README.md"), text).unwrap();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let start = text.find("```mermaid").unwrap() as u64;
    let draft = app
        .start_inline_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(start, (text.len() - 1) as u64),
            AnchorKind::WholeDiagram,
            None,
        )
        .unwrap();
    assert_eq!(
        app.read_discussion_anchor(&draft.id, None)
            .unwrap()
            .unwrap()
            .original
            .kind(),
        AnchorKind::WholeDiagram
    );
    assert!(
        app.start_inline_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(start + 3, text.len() as u64),
            AnchorKind::WholeDiagram,
            None
        )
        .is_err()
    );
    for incomplete in [
        "```mermaid\ngraph TD; A-->B\n",
        "````mermaid\ngraph TD; A-->B\n```\n",
    ] {
        std::fs::write(fixture.root.join("spec/README.md"), incomplete).unwrap();
        let source = app
            .read_document(&fixture.specification_id, "README.md")
            .unwrap();
        assert!(
            app.start_inline_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &source.revision,
                Utf16Range::new(0, incomplete.len() as u64),
                AnchorKind::WholeDiagram,
                None
            )
            .is_err()
        );
    }
}

#[test]
fn composer_choices_follow_drafts_and_posted_discussions_across_restart() {
    use peer_spec_core::conversations::ComposerPreferences;
    use peer_spec_core::preferences::InlineChatDefaults;
    let fixture = Fixture::new();
    let app = fixture.app();
    let first = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    // An unshared specification's new discussion starts on your agent (SPEC-020 D3).
    assert_eq!(
        first.composer_preferences,
        ComposerPreferences {
            to: ComposerRecipient::OwnAgent,
            ..ComposerPreferences::default()
        }
    );
    let choices = ComposerPreferences {
        to: ComposerRecipient::OwnAgent,
        mode: None,
        commands_allowed: false,
        app_screenshots_allowed: false,
        model: Some(InlineChatDefaults {
            model: peer_spec_core::agent::ModelRef::codex("retained-model"),
            reasoning_effort: "high".into(),
        }),
    };
    app.save_composer_preferences(&first.id, choices.clone())
        .unwrap();
    assert!(
        app.list_drafts(
            &DiscussionOwner::specification(&fixture.specification_id),
            ""
        )
        .unwrap()
        .is_empty()
    );
    assert_eq!(app.read_draft(&first.id).unwrap().revision, first.revision);
    let first = app
        .save_draft(&first.id, first.revision, "Thread", "Comment")
        .unwrap();
    assert_eq!(first.composer_preferences, choices);
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        choices
    );
    let receipt = app
        .submit_message(&first.id, first.revision, &id())
        .unwrap();
    let before = app.read_conversation(&receipt.conversation_id).unwrap();
    let reply = app.start_reply_draft(&before.id, &id()).unwrap();
    assert_eq!(reply.composer_preferences, choices);
    let sibling = app.start_reply_draft(&before.id, &id()).unwrap();
    let changed = ComposerPreferences {
        to: ComposerRecipient::Chat,
        mode: None,
        commands_allowed: false,
        ..choices
    };
    app.save_composer_preferences(&reply.id, changed.clone())
        .unwrap();
    assert_eq!(
        app.read_draft(&sibling.id).unwrap().composer_preferences,
        changed
    );
    assert_eq!(
        app.start_reply_draft(&before.id, &sibling.id)
            .unwrap()
            .composer_preferences,
        changed
    );
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        changed
    );
    app.save_provider_mode(
        peer_spec_core::agent::ProviderKind::Codex,
        peer_spec_core::agent::AgentMode::AutoReview,
    )
    .unwrap();
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        changed
    );
    let reply = app
        .save_draft(&reply.id, reply.revision, "Thread", "Unsent reply")
        .unwrap();
    app.save_draft(&reply.id, reply.revision, "Thread", "")
        .unwrap();
    assert_eq!(app.read_conversation(&before.id).unwrap(), before);
    assert!(app.list_agent_runs(&before.id).unwrap().is_empty());
    drop(app);
    let app = fixture.app();
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        changed
    );
    assert_eq!(
        app.start_reply_draft(&before.id, &id())
            .unwrap()
            .composer_preferences,
        changed
    );
    let invalid = ComposerPreferences {
        model: Some(InlineChatDefaults {
            model: peer_spec_core::agent::ModelRef::codex(" "),
            reasoning_effort: "high".into(),
        }),
        ..changed.clone()
    };
    assert!(app.save_composer_preferences(&first.id, invalid).is_err());
    // Another person's agent must name a person this device knows (REQ-128.3).
    let stranger = ComposerPreferences {
        to: ComposerRecipient::PersonAgent {
            person_id: "nobody".into(),
        },
        ..changed.clone()
    };
    assert!(app.save_composer_preferences(&first.id, stranger).is_err());
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        changed
    );
    fixture.database().execute_batch("CREATE TRIGGER refuse_choices BEFORE UPDATE OF composer_preferences ON conversations BEGIN SELECT RAISE(ABORT,'fixture save failure'); END;").unwrap();
    assert!(
        app.save_composer_preferences(&first.id, ComposerPreferences::default())
            .is_err()
    );
    assert_eq!(
        app.read_draft(&first.id).unwrap().composer_preferences,
        changed
    );
}

/// A registered project with one specification folder and a disposable data directory.
struct ProjectFixture {
    root: PathBuf,
}
impl ProjectFixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-spec-project-chat-{}", id()));
        std::fs::create_dir_all(root.join("project/specs/A")).unwrap();
        std::fs::write(root.join("project/specs/A/README.md"), "# A\n").unwrap();
        Self { root }
    }
    fn app(&self) -> Workbench {
        Workbench::new(self.root.join("state").to_str().unwrap()).unwrap()
    }
    fn add(&self, app: &Workbench, trust: peer_spec_core::ProjectTrust) -> String {
        app.add_project(
            self.root.join("project").to_str().unwrap(),
            "Peer project",
            trust,
        )
        .unwrap()
        .project_id
    }
    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("state/workbench.sqlite")).unwrap()
    }
}
impl Drop for ProjectFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// An Ask or Agent submission of `draft`.
fn turn_request(
    draft: &peer_spec_core::conversations::Draft,
    to: ComposerRecipient,
    answer_only: bool,
) -> peer_spec_core::agent::SubmitRequest {
    peer_spec_core::agent::SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: id(),
        content_digest: "fixture-digest".into(),
        to,
        answer_only,
        choice: None,
        refinement_id: None,
    }
}

/// SPEC-014 REQ-079.1, 079.2 and 079.6 (T4a): a discussion owned by a project is drafted,
/// posted, replied to, corrected, renamed, read, resolved, exported and deleted through the same
/// commands as a specification discussion; it is never listed as one of a specification's; its
/// Agent mode is refused before anything is posted until T6 (T4b); and it hides and reappears
/// with its project.
#[test]
fn project_discussions_support_discussion_commands_and_follow_their_project() {
    use peer_spec_core::ProjectTrust;
    use peer_spec_core::conversations::DiscussionScope;
    let fixture = ProjectFixture::new();
    let app = fixture.app();
    let project_id = fixture.add(&app, ProjectTrust::Trusted);
    let owner = DiscussionOwner::project(&project_id);
    let specification_id = app.list_catalog().unwrap().projects[0].specifications[0]
        .id
        .clone();

    // An unknown project owns nothing.
    assert!(matches!(
        app.start_chat_draft(&DiscussionOwner::project("missing"), &id()),
        Err(WorkbenchError::Unavailable(_))
    ));
    let draft = app.start_chat_draft(&owner, &id()).unwrap();
    assert_eq!(draft.owner().unwrap(), owner);
    assert_eq!(
        (draft.specification_id.as_deref(), draft.scope),
        (None, DiscussionScope::Global)
    );
    // The same identity cannot be reused for a specification.
    assert!(matches!(
        app.start_chat_draft(
            &DiscussionOwner::specification(&specification_id),
            &draft.id
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "What should SPEC-014 cover?")
        .unwrap();
    assert_eq!(
        app.list_drafts(&owner, "")
            .unwrap()
            .iter()
            .map(|draft| draft.id.as_str())
            .collect::<Vec<_>>(),
        [saved.id.as_str()]
    );
    assert!(
        app.list_drafts(&DiscussionOwner::specification(&specification_id), "")
            .unwrap()
            .is_empty()
    );

    // Posting creates the discussion with the draft's owner.
    let submission = app
        .submit_message(&saved.id, saved.revision, &id())
        .unwrap();
    let conversation_id = submission.conversation_id;
    let conversation = app.read_conversation(&conversation_id).unwrap();
    assert_eq!(conversation.owner().unwrap(), owner);
    assert_eq!(conversation.scope, DiscussionScope::Global);
    assert!(
        app.list_conversations(&specification_id, 0)
            .unwrap()
            .is_empty()
    );

    let renamed = app
        .rename_conversation(&conversation_id, &conversation.title, "Scope of SPEC-014")
        .unwrap();
    let message = app.latest_human_message(&conversation_id).unwrap().unwrap();
    app.correct_message(
        &message.id,
        message.version,
        "What should SPEC-014 cover first?",
    )
    .unwrap();
    let reply = app.start_reply_draft(&conversation_id, &id()).unwrap();
    assert_eq!(reply.owner().unwrap(), owner);
    let reply = app
        .save_draft(
            &reply.id,
            reply.revision,
            &reply.title,
            "A follow-up thought",
        )
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    let current = app.read_conversation(&conversation_id).unwrap();
    assert!(current.message_version > renamed.message_version);
    let read = app
        .mark_conversation_read(&conversation_id, current.message_version)
        .unwrap();
    assert_eq!(read.read_message_version, current.message_version);
    let resolved = app
        .set_conversation_resolved(
            &conversation_id,
            read.message_version,
            read.resolution_version,
            true,
        )
        .unwrap();
    assert!(resolved.resolved);
    let export = app.export_discussion(&conversation_id).unwrap();
    assert!(export.starts_with("# Scope of SPEC-014\n\nProject: Peer project\n\n"));
    assert!(export.contains("What should SPEC-014 cover first?"));
    assert!(export.contains("A follow-up thought"));

    // A run of the project's own discussion holding a reservation keeps the project open.
    let database = fixture.database();
    database
        .execute_batch(&format!(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES('fixture-run','{conversation_id}','{{}}');
             INSERT INTO agent_reservations(run_id,conversation_id,project_id,owner_id)
                 VALUES('fixture-run','{conversation_id}','{project_id}','fixture-owner');"
        ))
        .unwrap();
    let generation = app.list_catalog().unwrap().projects[0].catalog_generation;
    assert!(matches!(
        app.remove_project(&project_id, generation),
        Err(WorkbenchError::Conflict(_))
    ));
    database
        .execute_batch(
            "DELETE FROM agent_reservations WHERE run_id='fixture-run';
             DELETE FROM agent_runs WHERE id='fixture-run';",
        )
        .unwrap();

    // Removing the project hides its discussions; adding the same folder shows them again.
    app.remove_project(&project_id, generation).unwrap();
    assert!(matches!(
        app.list_drafts(&owner, ""),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(matches!(
        app.start_chat_draft(&owner, &id()),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert_eq!(fixture.add(&app, ProjectTrust::Trusted), project_id);
    assert!(
        app.list_drafts(&owner, "")
            .unwrap()
            .iter()
            .any(|draft| draft.conversation_id.as_deref() == Some(conversation_id.as_str()))
    );

    let preview = app.preview_discussion_deletion(&conversation_id).unwrap();
    assert_eq!(
        (preview.specification_id, preview.project_id),
        (None, Some(project_id.clone()))
    );
    app.delete_discussion(&conversation_id, &preview.revision_token)
        .unwrap();
    assert!(app.read_conversation(&conversation_id).is_err());
}

/// SPEC-014 REQ-077.1 and 079.6 (T4c): a project discussion is listed in the inbox beside its
/// project's specification discussions, the project filter returns both owners, Resolved lists
/// it once resolved, and it leaves the inbox and the bell when its project is removed and returns
/// when the same folder is added again.
#[test]
fn project_discussions_join_the_inbox_and_follow_their_project() {
    use peer_spec_core::ProjectTrust;
    use peer_spec_core::conversations::DiscussionInboxFilter;
    let fixture = ProjectFixture::new();
    let app = fixture.app();
    let project_id = fixture.add(&app, ProjectTrust::Trusted);
    let specification_id = app.list_catalog().unwrap().projects[0].specifications[0]
        .id
        .clone();
    let post = |owner: &DiscussionOwner, body: &str| {
        let draft = app.start_chat_draft(owner, &id()).unwrap();
        let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
        app.submit_message(&draft.id, draft.revision, &id())
            .unwrap()
            .conversation_id
    };
    let project_discussion = post(&DiscussionOwner::project(&project_id), "Project scope");
    let specification_discussion = post(
        &DiscussionOwner::specification(&specification_id),
        "Specification scope",
    );
    let listed = |project: Option<&str>, filter| {
        let page = app.discussion_inbox(project, filter, None).unwrap();
        let mut ids: Vec<_> = page
            .items
            .iter()
            .map(|row| row.discussion.id.clone())
            .collect();
        ids.sort();
        (ids, page)
    };
    let mut both = vec![project_discussion.clone(), specification_discussion.clone()];
    both.sort();
    let (ids, page) = listed(Some(&project_id), DiscussionInboxFilter::Open);
    assert_eq!(ids, both);
    let row = page
        .items
        .iter()
        .find(|row| row.discussion.id == project_discussion)
        .unwrap();
    assert_eq!(row.project_id.as_deref(), Some(project_id.as_str()));
    assert_eq!(row.project_title.as_deref(), Some("Peer project"));
    assert_eq!(row.specification_id, None);
    assert_eq!(row.specification_title, None);
    assert_eq!(listed(None, DiscussionInboxFilter::Open).0, both);
    assert!(
        listed(Some("another-project"), DiscussionInboxFilter::Open)
            .0
            .is_empty()
    );

    // Resolved project discussions are listed only under Resolved.
    let conversation = app.read_conversation(&project_discussion).unwrap();
    let resolved = app
        .set_conversation_resolved(
            &conversation.id,
            conversation.message_version,
            conversation.resolution_version,
            true,
        )
        .unwrap();
    assert_eq!(
        listed(None, DiscussionInboxFilter::Open).0,
        [specification_discussion.clone()]
    );
    assert_eq!(
        listed(None, DiscussionInboxFilter::Resolved).0,
        [project_discussion.clone()]
    );
    app.set_conversation_resolved(
        &resolved.id,
        resolved.message_version,
        resolved.resolution_version,
        false,
    )
    .unwrap();

    // Removing the project hides both owners from the inbox; adding the same folder again shows
    // them.
    let generation = app.list_catalog().unwrap().projects[0].catalog_generation;
    app.remove_project(&project_id, generation).unwrap();
    let (ids, page) = listed(None, DiscussionInboxFilter::Open);
    assert!(ids.is_empty());
    assert_eq!(page.counts.unread + page.counts.recent, 0);
    assert_eq!(fixture.add(&app, ProjectTrust::Trusted), project_id);
    assert_eq!(listed(None, DiscussionInboxFilter::Open).0, both);
}

/// Drafting in an untrusted project is allowed (trust governs agents, D39); its turns are refused
/// with `ProjectNotTrusted` before any provider or posting (SCN-273).
#[test]
fn an_untrusted_project_takes_project_drafts_but_no_turns() {
    use peer_spec_core::ProjectTrust;
    let fixture = ProjectFixture::new();
    let app = fixture.app();
    let project_id = fixture.add(&app, ProjectTrust::Untrusted);
    let draft = app
        .start_chat_draft(&DiscussionOwner::project(&project_id), &id())
        .unwrap();
    let saved = app
        .save_draft(&draft.id, draft.revision, "", "An idea")
        .unwrap();
    let refused = app
        .submit_and_act(turn_request(&saved, ComposerRecipient::OwnAgent, true))
        .unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::ProjectNotTrusted(_)),
        "{refused:?}"
    );
    assert_eq!(app.read_draft(&saved.id).unwrap().conversation_id, None);
}

#[test]
fn extension_commands_keep_their_source_in_history_and_compact_labels_in_titles() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(
            &DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    let body = "[/event-demo:design](peer-command:event-demo/design) Check retries";
    let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    assert_eq!(
        app.read_conversation(&posted.conversation_id)
            .unwrap()
            .title,
        "/event-demo:design Check retries"
    );
    assert_eq!(
        app.list_messages(&posted.conversation_id, 0).unwrap()[0].body,
        body
    );
}

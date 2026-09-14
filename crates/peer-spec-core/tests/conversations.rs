//! Public human-message workflows exercise durable state with real SQLite transactions.
use peer_spec_core::{Workbench, WorkbenchError};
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

#[test]
fn first_submit_reconciles_after_restart_and_preserves_a_newer_draft() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft_id = id();
    let draft = app
        .start_chat_draft(&fixture.specification_id, &draft_id)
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
            .start_chat_draft(&fixture.specification_id, &draft_id)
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
        .start_chat_draft(&fixture.specification_id, &id())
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
        .start_chat_draft(&fixture.specification_id, &id())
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
        .start_chat_draft(&fixture.specification_id, &id())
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
fn v2_upgrade_keeps_catalog_and_a_consistent_database_object_backup() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    drop(app);
    let connection = fixture.database();
    connection.execute_batch("DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; DROP TABLE discussion_anchors; DROP TABLE resolution_events; DROP TABLE submissions; DROP TABLE message_versions; DROP TABLE messages; DROP TABLE draft_versions; DROP TABLE drafts; DROP TABLE conversations; ALTER TABLE projects DROP COLUMN opened; ALTER TABLE projects DROP COLUMN catalog_generation; PRAGMA user_version=2;").unwrap();
    drop(connection);
    let upgraded = fixture.app();
    assert_eq!(
        upgraded.list_catalog().unwrap().standalone_specs[0].id,
        fixture.specification_id
    );
    let backup = std::fs::read_dir(fixture.root.join("state/migration-backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let connection = rusqlite::Connection::open(backup.join("workbench.sqlite")).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        std::fs::read(backup.join("objects").join(source.revision)).unwrap(),
        source.source.as_bytes()
    );
    assert_eq!(
        fixture
            .database()
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        6
    );
}

#[test]
fn message_rendering_preserves_source_without_activating_markup_links_or_commands() {
    let fixture = Fixture::new();
    let app = fixture.app();
    let source = "@ask stays human text\n\n<script>alert('unsafe')</script>\n\n[remote](https://example.com) ![image](../secret.png)\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n```mermaid\nflowchart LR\n A --> B\n```\n";
    let draft = app
        .start_chat_draft(&fixture.specification_id, &id())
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
    use peer_spec_core::anchors::{AnchorResolution, UnattachedReason, Utf16Range};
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
        DiscussionAttachment::Located(AnchorResolution::Unattached(
            UnattachedReason::DuplicateMatch { .. }
        ))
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
fn anchor_migration_preserves_existing_chats_and_rejects_corrupt_evidence() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let draft = app
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Existing chat", "Keep me")
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    drop(app);
    let db = fixture.database();
    db.execute_batch("DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; DROP TABLE discussion_anchors; ALTER TABLE projects DROP COLUMN opened; ALTER TABLE projects DROP COLUMN catalog_generation; PRAGMA user_version=3;")
        .unwrap();
    drop(db);
    let upgraded = fixture.app();
    assert_eq!(
        upgraded.list_messages(&receipt.conversation_id, 0).unwrap()[0].body,
        "Keep me"
    );
    let source = upgraded
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let anchored = upgraded
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    fixture.database().execute("UPDATE discussion_anchors SET original_evidence=replace(original_evidence,'Unchanged','Corrupted') WHERE draft_id=?1",[&anchored.id]).unwrap();
    assert!(matches!(
        upgraded.read_discussion_anchor(&anchored.id, None),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
}

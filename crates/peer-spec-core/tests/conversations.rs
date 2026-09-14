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
fn live_reply_revisions_cannot_impersonate_another_instances_durable_revision() {
    let fixture = Fixture::new();
    let first = fixture.app();
    let draft = first
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let draft = first
        .save_draft(&draft.id, draft.revision, "Thread", "Posted comment")
        .unwrap();
    let receipt = first
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap();
    let second = fixture.app();
    let reply_id = id();
    let local = first
        .start_reply_draft(&receipt.conversation_id, &reply_id)
        .unwrap();
    let local = first
        .save_draft(&local.id, local.revision, "Thread", " ")
        .unwrap();
    let remote = second
        .start_reply_draft(&receipt.conversation_id, &reply_id)
        .unwrap();
    let remote = second
        .save_draft(
            &remote.id,
            remote.revision,
            "Thread",
            "Other instance's reply",
        )
        .unwrap();
    assert_eq!(local.revision, remote.revision);
    assert!(matches!(
        first.save_draft(&local.id, local.revision, "Thread", ""),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(first.read_draft(&reply_id).unwrap(), remote);
    assert_eq!(
        second.read_draft(&reply_id).unwrap().body,
        "Other instance's reply"
    );
}

#[test]
fn empty_global_and_inline_composers_are_live_only() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let global = app
        .start_chat_draft(&fixture.specification_id, &id())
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
        app.list_drafts(&fixture.specification_id, "")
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
fn durable_drafts_win_over_same_uuid_transients_across_workbenches() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let first = fixture.app();
    let second = fixture.app();

    let global_id = id();
    let local = first
        .start_chat_draft(&fixture.specification_id, &global_id)
        .unwrap();
    let remote = second
        .start_chat_draft(&fixture.specification_id, &global_id)
        .unwrap();
    let remote = second
        .save_draft(&remote.id, remote.revision, "Remote", "Durable remote text")
        .unwrap();
    assert!(matches!(
        first.save_draft(&local.id, local.revision, "Local", " \t"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(first.read_draft(&global_id).unwrap(), remote);
    assert_eq!(
        first
            .start_chat_draft(&fixture.specification_id, &global_id)
            .unwrap(),
        remote
    );
    let cleared = first
        .save_draft(&global_id, remote.revision, "Remote", "")
        .unwrap();
    assert_eq!(cleared.revision, remote.revision + 1);
    assert!(
        first
            .list_drafts(&fixture.specification_id, "")
            .unwrap()
            .is_empty()
    );

    let source = first
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let inline_id = id();
    first
        .start_discussion_draft(
            &fixture.specification_id,
            &inline_id,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let remote_inline = second
        .start_discussion_draft(
            &fixture.specification_id,
            &inline_id,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let remote_inline = second
        .save_draft(
            &remote_inline.id,
            remote_inline.revision,
            "Inline",
            "Remote inline text",
        )
        .unwrap();
    assert_eq!(
        first
            .start_discussion_draft(
                &fixture.specification_id,
                &inline_id,
                "README.md",
                &source.revision,
                Utf16Range::new(2, 11),
            )
            .unwrap(),
        remote_inline
    );

    let deletion_id = id();
    let local = first
        .start_chat_draft(&fixture.specification_id, &deletion_id)
        .unwrap();
    let stale_preview = first.preview_draft_deletion(&local.id).unwrap();
    let remote = second
        .start_chat_draft(&fixture.specification_id, &deletion_id)
        .unwrap();
    let remote = second
        .save_draft(&remote.id, remote.revision, "Remote", "Do not hide this")
        .unwrap();
    assert!(
        first
            .delete_draft(&deletion_id, &stale_preview.revision_token)
            .is_err()
    );
    assert_eq!(second.read_draft(&deletion_id).unwrap(), remote);
    assert_eq!(first.read_draft(&deletion_id).unwrap(), remote);
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT COUNT(*) FROM deleted_drafts WHERE id=?1",
                [&deletion_id],
                |row| { row.get::<_, i64>(0) }
            )
            .unwrap(),
        0
    );
}

#[test]
fn v13_upgrade_removes_only_legacy_unposted_blank_drafts() {
    use peer_spec_core::anchors::Utf16Range;
    let fixture = Fixture::new();
    let app = fixture.app();
    let empty_global = app
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let empty_global = app
        .save_draft(
            &empty_global.id,
            empty_global.revision,
            "Title alone",
            "Legacy text",
        )
        .unwrap();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let empty_inline = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let empty_inline = app
        .save_draft(
            &empty_inline.id,
            empty_inline.revision,
            "Inline title",
            "Legacy inline",
        )
        .unwrap();
    let retained = app
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let retained = app
        .save_draft(
            &retained.id,
            retained.revision,
            "Retain",
            "Meaningful draft",
        )
        .unwrap();
    let posted = app
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let posted = app
        .save_draft(&posted.id, posted.revision, "Posted", "Retain this history")
        .unwrap();
    let receipt = app
        .submit_message(&posted.id, posted.revision, &id())
        .unwrap();
    drop(app);

    let database = fixture.database();
    for id in [&empty_global.id, &empty_inline.id] {
        database
            .execute(
                "UPDATE draft_versions SET title='Legacy title',body=' \n\t' WHERE draft_id=?1",
                [id],
            )
            .unwrap();
    }
    database
        .execute_batch("DROP TABLE agent_continuity")
        .unwrap();
    database.pragma_update(None, "user_version", 12).unwrap();
    drop(database);

    let upgraded = fixture.app();
    assert!(upgraded.read_draft(&empty_global.id).is_err());
    assert!(upgraded.read_draft(&empty_inline.id).is_err());
    assert_eq!(upgraded.read_draft(&retained.id).unwrap(), retained);
    assert_eq!(
        upgraded.list_messages(&receipt.conversation_id, 0).unwrap()[0].body,
        "Retain this history"
    );
    let database = fixture.database();
    assert_eq!(
        database
            .query_row(
                "SELECT COUNT(*) FROM drafts WHERE id IN (?1,?2)",
                rusqlite::params![empty_global.id, empty_inline.id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        0
    );
    for table in ["draft_versions", "discussion_anchors"] {
        assert_eq!(
            database
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE draft_id IN (?1,?2)"),
                    rusqlite::params![empty_global.id, empty_inline.id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap(),
            0
        );
    }
    assert_eq!(
        database
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        14
    );
    let backup = std::fs::read_dir(fixture.root.join("state/migration-backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let backup_database = rusqlite::Connection::open(backup.join("workbench.sqlite")).unwrap();
    assert_eq!(
        backup_database
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        12
    );
    assert_eq!(
        backup_database
            .query_row(
                "SELECT COUNT(*) FROM drafts WHERE id IN (?1,?2)",
                rusqlite::params![empty_global.id, empty_inline.id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        2
    );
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
            app.start_chat_draft(&fixture.specification_id, &id())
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
            app.list_drafts(&fixture.specification_id, "")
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
                .list_drafts(&fixture.specification_id, "")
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
        .start_chat_draft(&fixture.specification_id, &id())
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
    connection.execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; DROP TABLE discussion_anchors; DROP TABLE resolution_events; DROP TABLE submissions; DROP TABLE message_versions; DROP TABLE messages; DROP TABLE draft_versions; DROP TABLE drafts; DROP TABLE conversations; ALTER TABLE projects DROP COLUMN opened; ALTER TABLE projects DROP COLUMN catalog_generation; PRAGMA user_version=2;").unwrap();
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
        14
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
    db.execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; DROP TABLE source_identity_bindings; DROP TABLE creation_identity_bindings; DROP TABLE discussion_anchors; ALTER TABLE drafts DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN read_message_version; ALTER TABLE projects DROP COLUMN opened; ALTER TABLE projects DROP COLUMN catalog_generation; PRAGMA user_version=3;")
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
    let anchored = upgraded
        .save_draft(
            &anchored.id,
            anchored.revision,
            "Anchored",
            "Persist anchor",
        )
        .unwrap();
    fixture.database().execute("UPDATE discussion_anchors SET original_evidence=replace(original_evidence,'Unchanged','Corrupted') WHERE draft_id=?1",[&anchored.id]).unwrap();
    assert!(matches!(
        upgraded.read_discussion_anchor(&anchored.id, None),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
}

fn downgrade_scope(fixture: &Fixture) {
    fixture.database().execute_batch("DROP TABLE deleted_drafts; DROP TABLE discussion_deletions; DROP TABLE agent_reservations; DROP TABLE agent_admissions; DROP TABLE source_reservations; DROP TABLE source_operations; DROP TABLE proposal_conflicts; DROP TABLE agent_result_receipts; DROP TABLE proposals; DROP TABLE agent_question_drafts; DROP TABLE agent_answers; DROP TABLE agent_runs; DROP TABLE agent_captures; DROP TABLE agent_continuity; DROP TABLE agent_contexts; DROP TABLE agent_settings; DROP TABLE discussion_reattachments; DROP TABLE conversation_anchors; ALTER TABLE drafts DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN scope; ALTER TABLE conversations DROP COLUMN read_message_version; PRAGMA user_version=6;").unwrap();
}

#[test]
fn scope_migration_preserves_threads_reply_drafts_and_original_evidence() {
    use peer_spec_core::{anchors::Utf16Range, conversations::DiscussionScope};
    let fixture = Fixture::new();
    let app = fixture.app();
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
    let inline = app
        .save_draft(&inline.id, inline.revision, "Inline", "Original")
        .unwrap();
    let receipt = app
        .submit_message(&inline.id, inline.revision, &id())
        .unwrap();
    let reply = app
        .start_reply_draft(&receipt.conversation_id, &id())
        .unwrap();
    let reply = app
        .save_draft(
            &reply.id,
            reply.revision,
            &reply.title,
            "Reply for scope migration",
        )
        .unwrap();
    let unsubmitted = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &source.revision,
            Utf16Range::new(2, 11),
        )
        .unwrap();
    let unsubmitted = app
        .save_draft(
            &unsubmitted.id,
            unsubmitted.revision,
            "Unsubmitted",
            "Keep for scope migration",
        )
        .unwrap();
    let global = app
        .start_chat_draft(&fixture.specification_id, &id())
        .unwrap();
    let global = app
        .save_draft(&global.id, global.revision, "Global", "Question")
        .unwrap();
    let global_receipt = app
        .submit_message(&global.id, global.revision, &id())
        .unwrap();
    let evidence: String = fixture
        .database()
        .query_row(
            "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?1",
            [&inline.id],
            |r| r.get(0),
        )
        .unwrap();
    drop(app);
    downgrade_scope(&fixture);
    let app = fixture.app();
    assert_eq!(
        app.read_draft(&reply.id).unwrap().scope,
        DiscussionScope::Inline
    );
    assert_eq!(
        app.read_draft(&unsubmitted.id).unwrap().scope,
        DiscussionScope::Inline
    );
    assert_eq!(
        app.list_discussions(&fixture.specification_id, DiscussionScope::Inline, 0)
            .unwrap()[0]
            .id,
        receipt.conversation_id
    );
    assert_eq!(
        app.list_discussions(&fixture.specification_id, DiscussionScope::Global, 0)
            .unwrap()[0]
            .id,
        global_receipt.conversation_id
    );
    assert!(
        app.read_discussion_anchor(&reply.id, None)
            .unwrap()
            .is_some()
    );
    assert!(
        app.read_conversation_anchor(&global_receipt.conversation_id, None)
            .unwrap()
            .is_none()
    );
    let retained: String = fixture
        .database()
        .query_row(
            "SELECT original_evidence FROM discussion_anchors WHERE draft_id=?1",
            [&inline.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(retained, evidence);
    assert_eq!(
        app.list_messages(&receipt.conversation_id, 0).unwrap()[0].id,
        receipt.message_id
    );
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
            1,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 16),
            AnchorKind::Passage,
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
            1,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 16),
            AnchorKind::Passage
        ),
        Err(WorkbenchError::Conflict(_))
    ));
    let reply = app.start_reply_draft(thread, &id()).unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, "Inline", "Second")
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    assert_eq!(
        app.mark_conversation_read(thread, 0)
            .unwrap()
            .read_message_version,
        1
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
            1,
            "README.md",
            &source.revision,
            Utf16Range::new(2, 16),
            AnchorKind::Passage,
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
        1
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
            AnchorKind::WholeDiagram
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
                AnchorKind::WholeDiagram
            )
            .is_err()
        );
    }
}

#[test]
fn scope_migration_refuses_conflicting_anchors_and_corrupt_retained_objects() {
    use peer_spec_core::anchors::Utf16Range;
    for corrupt_object in [false, true] {
        let fixture = Fixture::new();
        let app = fixture.app();
        let source = app
            .read_document(&fixture.specification_id, "README.md")
            .unwrap();
        let first = app
            .start_discussion_draft(
                &fixture.specification_id,
                &id(),
                "README.md",
                &source.revision,
                Utf16Range::new(2, 11),
            )
            .unwrap();
        let first = app
            .save_draft(&first.id, first.revision, "Inline", "Original")
            .unwrap();
        let receipt = app
            .submit_message(&first.id, first.revision, &id())
            .unwrap();
        if corrupt_object {
            std::fs::write(
                fixture.root.join("state/objects").join(&source.revision),
                "bad bytes",
            )
            .unwrap();
        } else {
            let second = app
                .start_discussion_draft(
                    &fixture.specification_id,
                    &id(),
                    "README.md",
                    &source.revision,
                    Utf16Range::new(2, 5),
                )
                .unwrap();
            let second = app
                .save_draft(
                    &second.id,
                    second.revision,
                    "Second",
                    "Persist conflicting anchor",
                )
                .unwrap();
            fixture
                .database()
                .execute(
                    "UPDATE drafts SET conversation_id=?2 WHERE id=?1",
                    rusqlite::params![second.id, receipt.conversation_id],
                )
                .unwrap();
        }
        drop(app);
        downgrade_scope(&fixture);
        assert!(matches!(
            Workbench::new(fixture.root.join("state").to_str().unwrap()),
            Err(WorkbenchError::RecoveryRequired(_))
        ));
        assert_eq!(
            fixture
                .database()
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            6
        );
        assert_eq!(
            fixture
                .database()
                .query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}

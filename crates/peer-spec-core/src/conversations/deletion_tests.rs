//! Scoped deletion tests use real disposable conversation/source persistence, never a live provider.
use super::*;
use crate::{
    anchors::Utf16Range,
    review::{ProposalStatus, test_support::ProposalFixture},
};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn new_draft(app: &Workbench, specification: &str, inline: bool, draft_id: &str) -> Draft {
    if inline {
        let document = app.read_document(specification, "README.md").unwrap();
        app.start_discussion_draft(
            specification,
            draft_id,
            "README.md",
            &document.revision,
            Utf16Range::new(0, 10),
        )
        .unwrap()
    } else {
        app.start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification),
            draft_id,
        )
        .unwrap()
    }
}
fn post(app: &Workbench, draft: &Draft, body: &str) -> Submission {
    let saved = app
        .save_draft(&draft.id, draft.revision, "Retained other discussion", body)
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
}

#[test]
fn discussion_deletion_removes_live_data_without_source_or_provenance_loss_and_never_resurrects() {
    for inline in [false, true] {
        let fixture = if inline {
            ProposalFixture::new_inline()
        } else {
            ProposalFixture::new()
        };
        let app = fixture.app();
        let original = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        app.correct_message(&original.id, 1, "Corrected text to remove")
            .unwrap();
        let pending = fixture.propose(&app);
        let accepted = fixture.propose(&app);
        fixture.accept(&app, &accepted).unwrap();
        let source = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
        let other = post(
            &app,
            &new_draft(&app, &fixture.specification_id, inline, &id()),
            "Other discussion stays intact",
        );
        let reply = app
            .start_reply_draft(&fixture.conversation_id, &id())
            .unwrap();
        let reply = app
            .save_draft(&reply.id, reply.revision, "Draft", "Saved draft to remove")
            .unwrap();
        let database = fixture.database();
        let receipt: (String, i64) = database
            .query_row(
                "SELECT id,draft_revision FROM submissions WHERE draft_id=?1",
                [&fixture.draft_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let retained: (String,String,String) = database.query_row("SELECT snapshot,manifest,input FROM agent_runs LEFT JOIN agent_captures ON agent_captures.run_id=agent_runs.id LEFT JOIN agent_admissions ON agent_admissions.run_id=agent_runs.id WHERE agent_runs.id=?1", [&fixture.run_id], |r|Ok((r.get(0)?,r.get(1)?,r.get::<_,Option<String>>(2)?.unwrap_or_default()))).unwrap();
        let preview = app
            .preview_discussion_deletion(&fixture.conversation_id)
            .unwrap();
        assert_eq!(
            (
                preview.message_count,
                preview.draft_count,
                preview.retained_run_count,
                preview.retained_proposal_count,
                preview.retained_source_operation_count
            ),
            (1, 2, 1, 2, 1)
        );
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .unwrap();
        assert_eq!(
            std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
            source
        );
        assert_eq!(
            app.list_conversations(&fixture.specification_id, 0)
                .unwrap()
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec![other.conversation_id.as_str()]
        );
        assert_eq!(
            app.list_discussions(&fixture.specification_id, preview.scope, 0)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            app.list_messages(&other.conversation_id, 0).unwrap()[0].body,
            "Other discussion stays intact"
        );
        assert!(app.read_conversation(&fixture.conversation_id).is_err());
        assert!(app.message_history(&original.id, 0).is_err());
        assert!(
            app.read_conversation_anchor(&fixture.conversation_id, None)
                .is_err()
        );
        assert!(app.read_draft(&reply.id).is_err());
        assert!(
            app.save_draft(&reply.id, reply.revision, "Late", "Late autosave")
                .is_err()
        );
        assert!(
            app.submit_message(&fixture.draft_id, receipt.1, &receipt.0)
                .is_err()
        );
        assert!(
            app.start_chat_draft(
                &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
                &fixture.draft_id
            )
            .is_err()
        );
        assert!(
            app.start_reply_draft(&fixture.conversation_id, &id())
                .is_err()
        );
        assert!(
            app.begin_agent_action(
                &fixture.conversation_id,
                &fixture.run_id,
                1,
                &original.id,
                crate::agent::AgentActionIntent::Answer,
                None,
            )
            .is_err()
        );
        assert!(
            crate::review::test_support::publish_edits(
                &app,
                &fixture.run_id,
                &id(),
                None,
                "Late proposal",
                fixture.edits()
            )
            .is_err()
        );
        assert!(fixture.accept(&app, &pending).is_err());
        assert!(
            app.reject_proposal(
                &pending.summary.proposal_id,
                &pending.summary.group_digest,
                &pending.summary.base_revision
            )
            .is_err()
        );
        assert_eq!(
            app.read_proposal(&accepted.summary.proposal_id)
                .unwrap()
                .summary
                .status,
            ProposalStatus::Accepted
        );
        assert_eq!(
            app.read_proposal(&pending.summary.proposal_id)
                .unwrap()
                .files[0]
                .before_source,
            pending.files[0].before_source
        );
        assert_eq!(database.query_row("SELECT snapshot,manifest,COALESCE(input,'') FROM agent_runs LEFT JOIN agent_captures ON agent_captures.run_id=agent_runs.id LEFT JOIN agent_admissions ON agent_admissions.run_id=agent_runs.id WHERE agent_runs.id=?1", [&fixture.run_id], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).unwrap(),retained);
        for sql in [
            "SELECT COUNT(*) FROM messages WHERE conversation_id=?1",
            "SELECT COUNT(*) FROM drafts WHERE conversation_id=?1",
            "SELECT COUNT(*) FROM conversation_anchors WHERE conversation_id=?1",
        ] {
            assert_eq!(
                database
                    .query_row(sql, [&fixture.conversation_id], |r| r.get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        drop(app);
        let reopened = fixture.app();
        reopened
            .delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .unwrap();
        assert!(
            reopened
                .delete_discussion(&fixture.conversation_id, "different preview")
                .is_err()
        );
        assert!(
            reopened
                .start_chat_draft(
                    &crate::conversations::DiscussionOwner::specification(
                        &fixture.specification_id
                    ),
                    &reply.id
                )
                .is_err()
        );
        assert!(
            append_agent_message(
                &reopened.writer().unwrap().store.connection,
                &fixture.conversation_id,
                &id(),
                "Late provider callback",
                "codex:fixture",
                &reply.id,
                &[],
            )
            .is_err()
        );
    }
}

/// SPEC-016 DD-12: the discussion's agent context ends with it, so its workspace record goes in
/// the deletion transaction although it names the discussion's retained proposal.
#[test]
fn deleting_a_discussion_forgets_its_agent_workspace() {
    use crate::agent::workspace::{self, SettledState, WorkspaceOwner, WorkspaceRecord};
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let pending = fixture.propose(&app);
    let context_id = id();
    {
        let state = app.writer().unwrap();
        let connection = &state.store.connection;
        connection
            .execute(
                "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)
                 ON CONFLICT(conversation_id) DO UPDATE SET context_id=excluded.context_id",
                params![fixture.conversation_id, context_id],
            )
            .unwrap();
        workspace::store(
            connection,
            &WorkspaceRecord {
                context_id: context_id.clone(),
                owner: WorkspaceOwner::Conversation(fixture.conversation_id.clone()),
                specification_id: fixture.specification_id.clone(),
                settled: SettledState::Collected,
                running_run_id: None,
                carried: false,
                root_identity: "root".into(),
                base: Vec::new(),
                base_stamps: Default::default(),
                base_revision: "revision".into(),
                proposal_id: Some(pending.summary.proposal_id.clone()),
                notes: Vec::new(),
                synced_at: "2026-01-01T00:00:00Z".into(),
                copy: Vec::new(),
            },
        )
        .unwrap();
    }
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
    assert!(
        workspace::load(&fixture.database(), &context_id)
            .unwrap()
            .is_none()
    );
}

/// SPEC-024 §8: deleting a discussion deletes its messages' design requests, places, checks and
/// pictures with the pictures' attachment links in the same transaction; a design draft and its
/// places belong to the design and are kept.
#[test]
fn deleting_a_discussion_deletes_its_design_requests_and_pictures() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap()
        .id;
    let digest = "a".repeat(64);
    fixture
        .database()
        .execute_batch(&format!(
            "INSERT INTO design_drafts(id,specification_id,relative_path,revision,body,preferences,
                visibility,viewport_width,viewport_height)
             VALUES('draft','{spec}','home.html',1,'','{{}}','everyone',393,852);
             INSERT INTO design_requests(message_id,relative_path,action,viewport_width,
                viewport_height,blocked,loaded_paths)
             VALUES('{message}','home.html','Polish',393,852,'[]','[]');
             INSERT INTO design_places(owner_kind,owner_id,number,kind,specification_id,
                screen_path,source_revision,evidence,evidence_digest,words,details)
             VALUES('Message','{message}',1,'Screen','{spec}','home.html','r','{{}}','d','','{{}}'),
                   ('Draft','draft',1,'Screen','{spec}','home.html','r','{{}}','d','','{{}}');
             INSERT INTO attachments(id,digest,name,media_type,bytes)
                VALUES('picture','{digest}','screen-1.png','image/png',1);
             INSERT INTO message_attachments(message_id,ordinal,attachment_id) VALUES('{message}',0,'picture');
             INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
                VALUES('{message}',1,'Request','home.html',0);",
            spec = fixture.specification_id,
        ))
        .unwrap();
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
    let database = fixture.database();
    let count = |table: &str| -> i64 {
        database
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    for table in [
        "design_requests",
        "design_pictures",
        "message_attachments",
        "attachments",
    ] {
        assert_eq!(count(table), 0, "{table}");
    }
    assert_eq!((count("design_drafts"), count("design_places")), (1, 1));
}

#[test]
fn draft_deletion_is_exact_atomic_and_cannot_expand_to_a_posted_discussion() {
    for inline in [false, true] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let draft = new_draft(&app, &fixture.specification_id, inline, &id());
        if !inline {
            assert!(app.discard_inline_draft(&draft.id, draft.revision).is_err());
            assert_eq!(app.read_draft(&draft.id).unwrap(), draft);
        }
        assert!(!app.is_draft_deleted(&id()).unwrap());
        assert!(!app.is_draft_deleted(&draft.id).unwrap());
        let preview = app.preview_draft_deletion(&draft.id).unwrap();
        let saved = app
            .save_draft(
                &draft.id,
                draft.revision,
                "Draft title",
                "Newer saved input",
            )
            .unwrap();
        assert!(
            app.delete_draft(&draft.id, &preview.revision_token)
                .is_err()
        );
        let preview = app.preview_draft_deletion(&draft.id).unwrap();
        let db = fixture.database();
        db.execute_batch("CREATE TRIGGER fail_draft_delete BEFORE DELETE ON drafts BEGIN SELECT RAISE(ABORT,'injected draft deletion failure'); END;").unwrap();
        assert!(
            app.delete_draft(&draft.id, &preview.revision_token)
                .is_err()
        );
        assert_eq!(app.read_draft(&draft.id).unwrap(), saved);
        assert!(!app.is_draft_deleted(&draft.id).unwrap());
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM deleted_drafts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        db.execute_batch("DROP TRIGGER fail_draft_delete").unwrap();
        app.delete_draft(&draft.id, &preview.revision_token)
            .unwrap();
        assert!(app.is_draft_deleted(&draft.id).unwrap());
        drop(app);
        let app = fixture.app();
        assert!(app.is_draft_deleted(&draft.id).unwrap());
        app.delete_draft(&draft.id, &preview.revision_token)
            .unwrap();
        assert!(
            app.save_draft(&draft.id, saved.revision, "Late", "Late text")
                .is_err()
        );
        assert!(
            app.submit_message(&draft.id, saved.revision, &id())
                .is_err()
        );
        if inline {
            let doc = app
                .read_document(&fixture.specification_id, "README.md")
                .unwrap();
            assert!(
                app.start_discussion_draft(
                    &fixture.specification_id,
                    &draft.id,
                    "README.md",
                    &doc.revision,
                    Utf16Range::new(0, 10)
                )
                .is_err()
            );
        } else {
            assert!(
                app.start_chat_draft(
                    &crate::conversations::DiscussionOwner::specification(
                        &fixture.specification_id
                    ),
                    &draft.id
                )
                .is_err()
            );
        }
        let posted = new_draft(&app, &fixture.specification_id, inline, &id());
        let preview = app.preview_draft_deletion(&posted.id).unwrap();
        let receipt = post(&app, &posted, "Posted after preview");
        assert!(
            app.delete_draft(&posted.id, &preview.revision_token)
                .is_err()
        );
        assert!(app.preview_draft_deletion(&posted.id).is_err());
        assert_eq!(
            app.list_messages(&receipt.conversation_id, 0)
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn discussion_preview_refuses_new_input_changed_proposal_recovery_and_partial_database_deletion() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    let reply = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    let saved = app
        .save_draft(&reply.id, reply.revision, "New draft", "New draft content")
        .unwrap();
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap();
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    let proposal = fixture.propose(&app);
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.reject_proposal(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
    )
    .unwrap();
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    let accepted = fixture.propose(&app);
    fixture.accept(&app, &accepted).unwrap();
    let db = fixture.database();
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    // An explicit retained source reservation must block deletion even if its journal appears terminal.
    db.execute("INSERT INTO source_reservations(specification_id,operation_id) SELECT specification_id,id FROM source_operations WHERE proposal_id=?1",[&accepted.summary.proposal_id]).unwrap();
    assert!(
        app.preview_discussion_deletion(&fixture.conversation_id)
            .is_err()
    );
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    db.execute(
        "DELETE FROM source_reservations WHERE specification_id=?1",
        [&fixture.specification_id],
    )
    .unwrap();
    db.execute_batch("CREATE TRIGGER fail_discussion_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT,'injected discussion deletion failure'); END;").unwrap();
    assert!(
        app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
            .is_err()
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM discussion_deletions", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM deleted_drafts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER fail_discussion_delete")
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
}

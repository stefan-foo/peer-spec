//! Real SQLite/capture regressions; these tests do not claim that a model obeyed lookup instructions.
use super::*;
use crate::{
    Cancellation, Workbench,
    agent::{AgentActionIntent, AgentConfiguration, capture},
    anchors::Utf16Range,
    review::test_support::ProposalFixture,
};
use serde_json::{Value, json};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn post(app: &Workbench, specification: &str, body: &str) -> String {
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification),
            &id(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Review note", body)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

fn snapshot(app: &Workbench, specification: &str) -> Snapshot {
    freeze_for(
        app,
        specification,
        conversations::DiscussionVisibility::Everyone,
    )
}

fn freeze_for(
    app: &Workbench,
    specification: &str,
    asking: conversations::DiscussionVisibility,
) -> Snapshot {
    freeze(
        &app.writer().unwrap().store.connection,
        specification,
        asking,
    )
    .unwrap()
}

fn frozen_ids(snapshot: &Snapshot) -> Vec<String> {
    match snapshot {
        Snapshot::Available { discussions, .. } => discussions
            .iter()
            .map(|discussion| discussion.conversation_id.clone())
            .collect(),
        Snapshot::Unavailable { reason, .. } => panic!("unavailable: {reason}"),
    }
}

/// SPEC-009 REQ-044.2: a turn of a discussion visible to everyone does not read owner-only
/// discussions, so its answer cannot carry them to others; an owner-only discussion's turn does.
#[test]
fn a_shared_turn_leaves_only_me_discussions_out_of_its_lookup() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let shared = post(&app, &fixture.specification_id, "Shared note");
    let private = post(&app, &fixture.specification_id, "PRIVATE_SECRET");
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE conversations SET visibility='only_me' WHERE id=?1",
            [&private],
        )
        .unwrap();
    let everyone = frozen_ids(&snapshot(&app, &fixture.specification_id));
    assert!(everyone.contains(&shared) && !everyone.contains(&private));
    let only_me = frozen_ids(&freeze_for(
        &app,
        &fixture.specification_id,
        conversations::DiscussionVisibility::OnlyMe,
    ));
    assert!(only_me.contains(&shared) && only_me.contains(&private));
}

fn configuration() -> AgentConfiguration {
    AgentConfiguration {
        executable_path: "/unused".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    }
}

#[test]
fn lookup_freezes_only_unresolved_posted_threads_and_retains_historical_anchors() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let note = post(&app, &fixture.specification_id, "Unresolved note");
    let resolved = post(&app, &fixture.specification_id, "RESOLVED_SECRET");
    app.set_conversation_resolved(&resolved, 1, 0, true)
        .unwrap();
    let deleted = post(&app, &fixture.specification_id, "DELETED_SECRET");
    let preview = app.preview_discussion_deletion(&deleted).unwrap();
    app.delete_discussion(&deleted, &preview.revision_token)
        .unwrap();
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
            &id(),
        )
        .unwrap();
    app.save_draft(&draft.id, draft.revision, "Private", "DRAFT_SECRET")
        .unwrap();
    std::fs::create_dir(fixture.root.join("other")).unwrap();
    std::fs::write(fixture.root.join("other/README.md"), "Other spec").unwrap();
    let other = app
        .open_specification(fixture.root.join("other").to_str().unwrap())
        .unwrap();
    post(&app, &other.id, "FOREIGN_SECRET");
    let document = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft = app
        .start_discussion_draft(
            &fixture.specification_id,
            &id(),
            "README.md",
            &document.revision,
            Utf16Range::new(12, 19),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Inline", "Clarify this passage")
        .unwrap();
    let inline = app
        .submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id;
    let frozen = snapshot(&app, &fixture.specification_id);
    let original = serde_json::to_string(&frozen).unwrap();
    for excluded in [
        "RESOLVED_SECRET",
        "DELETED_SECRET",
        "DRAFT_SECRET",
        "FOREIGN_SECRET",
    ] {
        assert!(!original.contains(excluded));
    }
    app.set_conversation_resolved(&note, 1, 0, true).unwrap();
    let reply = app.start_reply_draft(&inline, &id()).unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, &reply.title, "LATER_REPLY")
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    let directory = fixture.root.join("lookup");
    std::fs::create_dir(&directory).unwrap();
    let lookup = frozen.write(&directory, &|| Ok(())).unwrap();
    let index_bytes = std::fs::read(directory.join(&lookup.index_path)).unwrap();
    assert_eq!(files::digest(&index_bytes), lookup.digest);
    let index: Value = serde_json::from_slice(&index_bytes).unwrap();
    let entries = index["discussions"].as_array().unwrap();
    assert_eq!(entries.len(), 3);
    assert!(entries.iter().any(|entry| entry["conversation_id"] == note));
    let entry = entries
        .iter()
        .find(|entry| entry["conversation_id"] == inline)
        .unwrap();
    assert_eq!(entry["historical_relative_path"], "README.md");
    let path = directory
        .join("review-comments")
        .join(entry["path"].as_str().unwrap());
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(files::digest(&bytes), entry["digest"].as_str().unwrap());
    let discussion: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(discussion["message_version"], 1);
    assert_eq!(discussion["original_anchor"]["selected_source"], "Café 🚀");
    assert!(!String::from_utf8(bytes).unwrap().contains("LATER_REPLY"));
    assert_eq!(
        crate::platform::fixtures::access_mode(&path),
        crate::platform::AccessMode::OWNER_READ
    );
    let fresh = serde_json::to_value(snapshot(&app, &fixture.specification_id)).unwrap();
    assert_eq!(fresh["discussions"].as_array().unwrap().len(), 2);
    assert!(fresh.to_string().contains("LATER_REPLY"));
}

/// A discussion whose only message was taken back holds nothing to review: it is left out
/// instead of refusing every other discussion's turn.
#[test]
fn a_discussion_without_posted_messages_is_left_out() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let note = post(&app, &fixture.specification_id, "Unresolved note");
    let emptied = post(&app, &fixture.specification_id, "Taken back");
    let message = app.latest_human_message(&emptied).unwrap().unwrap();
    let state = app.writer().unwrap();
    let retractable =
        conversations::retraction::retractable(&state.store.connection, &message.id, "").unwrap();
    conversations::retraction::retract(&state.store.connection, retractable).unwrap();
    drop(state);
    let frozen = frozen_ids(&snapshot(&app, &fixture.specification_id));
    assert!(frozen.contains(&note) && !frozen.contains(&emptied));
}

#[test]
fn global_capture_advertises_lookup_without_injecting_comments_and_old_admissions_still_decode() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let note = post(&app, &fixture.specification_id, "OTHER_THREAD_SENTINEL");
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let frozen = capture::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        1,
        &configuration(),
        None,
        (AgentActionIntent::RequestEdit, &trigger.id),
    )
    .unwrap();
    let mut legacy = serde_json::to_value(&frozen).unwrap();
    legacy.as_object_mut().unwrap().remove("review_comments");
    legacy["manifest"]
        .as_object_mut()
        .unwrap()
        .remove("review_comments");
    let run_id = id();
    let capture = capture::build(
        &fixture.root.join("state"),
        &run_id,
        frozen,
        Some(capture::WorkspaceContext {
            path: fixture.root.join("workspace"),
            notes: Vec::new(),
            base: Vec::new(),
        }),
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap();
    capture
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            false,
            true,
            &[],
            crate::agent::InputSupport::Supported,
        )
        .unwrap();
    let context = capture
        .additional_context(
            crate::agent::providers::EditingMeans::ConfinedCommands,
            None,
        )
        .unwrap();
    assert!(
        context["peerspec_review_comments"]["value"]
            .as_str()
            .unwrap()
            .contains("review-comments/index.json")
    );
    assert!(!context.to_string().contains("OTHER_THREAD_SENTINEL"));
    assert!(!capture.manifest.contains("OTHER_THREAD_SENTINEL"));
    assert!(
        !std::fs::read_to_string(capture.directory.join("turn-context.json"))
            .unwrap()
            .contains("OTHER_THREAD_SENTINEL")
    );
    assert!(
        !capture
            .turn_prompt()
            .unwrap()
            .contains("OTHER_THREAD_SENTINEL")
    );
    let index: Value =
        serde_json::from_slice(&std::fs::read(capture.directory.join(INDEX_PATH)).unwrap())
            .unwrap();
    assert_eq!(index["discussions"].as_array().unwrap().len(), 2);
    app.set_conversation_resolved(&note, 1, 0, true).unwrap();
    let fresh = capture::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        1,
        &configuration(),
        None,
        (AgentActionIntent::RequestEdit, &trigger.id),
    )
    .unwrap();
    let resumed = capture::build(
        &fixture.root.join("state"),
        &id(),
        fresh,
        Some(capture::WorkspaceContext {
            path: fixture.root.join("workspace"),
            notes: Vec::new(),
            base: Vec::new(),
        }),
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap();
    resumed
        .write_turn_context(
            &crate::agent::continuity::Continuation {
                sent_messages: json!([[trigger.id, 1]]),
                ..crate::agent::continuity::Continuation::new_context()
            },
            true,
            true,
            &[],
            crate::agent::InputSupport::Supported,
        )
        .unwrap();
    let instructions = resumed
        .additional_context(
            crate::agent::providers::EditingMeans::ConfinedCommands,
            None,
        )
        .unwrap()["peerspec_review_comments"]["value"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(instructions.contains(&resumed.directory.to_string_lossy().to_string()));
    assert!(!instructions.contains(&capture.directory.to_string_lossy().to_string()));
    let refreshed: Value =
        serde_json::from_slice(&std::fs::read(resumed.directory.join(INDEX_PATH)).unwrap())
            .unwrap();
    assert_eq!(refreshed["discussions"].as_array().unwrap().len(), 1);
    let legacy = capture::build(
        &fixture.root.join("state"),
        &id(),
        serde_json::from_value(legacy).unwrap(),
        Some(capture::WorkspaceContext {
            path: fixture.root.join("workspace"),
            notes: Vec::new(),
            base: Vec::new(),
        }),
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap();
    legacy
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            true,
            true,
            &[],
            crate::agent::InputSupport::Supported,
        )
        .unwrap();
    assert!(
        legacy
            .additional_context(
                crate::agent::providers::EditingMeans::ConfinedCommands,
                None
            )
            .unwrap()
            .get("peerspec_review_comments")
            .is_none()
    );
    assert!(!legacy.directory.join(INDEX_PATH).exists());
}

#[test]
fn inline_actions_keep_their_existing_scope() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    post(&app, &fixture.specification_id, "OTHER_THREAD_SENTINEL");
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let frozen = capture::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        1,
        &configuration(),
        None,
        (AgentActionIntent::Answer, &trigger.id),
    )
    .unwrap();
    assert!(
        serde_json::to_value(&frozen)
            .unwrap()
            .get("review_comments")
            .is_none()
    );
}

#[test]
fn lookup_limits_never_export_a_partial_set_or_block_an_unrelated_capture() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    for _ in 0..100 {
        post(&app, &fixture.specification_id, "A note");
    }
    let frozen = snapshot(&app, &fixture.specification_id);
    assert!(matches!(frozen, Snapshot::Unavailable { .. }));
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let input = capture::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        1,
        &configuration(),
        None,
        (AgentActionIntent::Answer, &trigger.id),
    )
    .unwrap();
    let capture = capture::build(
        &fixture.root.join("state"),
        &id(),
        input,
        None,
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap();
    let index: Value =
        serde_json::from_slice(&std::fs::read(capture.directory.join(INDEX_PATH)).unwrap())
            .unwrap();
    assert_eq!(index["status"], "unavailable");
    assert!(index.get("discussions").is_none());
    assert_eq!(
        std::fs::read_dir(capture.directory.join("review-comments"))
            .unwrap()
            .count(),
        1
    );
    assert_eq!(
        app.read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version,
        1
    );
}

#[test]
fn aggregate_message_and_byte_limits_fail_closed_at_the_boundary() {
    for (count, body) in [(1_999, "x".to_owned()), (127, "x".repeat(64 * 1024))] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let mut db = fixture.database();
        let transaction = db.transaction().unwrap();
        for ordinal in 0..count {
            let message = format!("bounded-{ordinal}");
            transaction.execute("INSERT INTO messages(id,conversation_id,version,actor) VALUES(?1,?2,1,'local-human')",
                rusqlite::params![message, fixture.conversation_id]).unwrap();
            transaction.execute("INSERT INTO message_versions(message_id,version,body,actor) VALUES(?1,1,?2,'local-human')",
                rusqlite::params![message, body]).unwrap();
        }
        transaction
            .execute(
                "UPDATE conversations SET message_version=?2 WHERE id=?1",
                rusqlite::params![fixture.conversation_id, count + 1],
            )
            .unwrap();
        transaction.commit().unwrap();
        assert!(matches!(
            snapshot(&app, &fixture.specification_id),
            Snapshot::Available { .. }
        ));
        db.execute("INSERT INTO messages(id,conversation_id,version,actor) VALUES('over-limit',?1,1,'local-human')", [&fixture.conversation_id]).unwrap();
        db.execute("INSERT INTO message_versions(message_id,version,body,actor) VALUES('over-limit',1,?1,'local-human')", [&body]).unwrap();
        db.execute(
            "UPDATE conversations SET message_version=message_version+1 WHERE id=?1",
            [&fixture.conversation_id],
        )
        .unwrap();
        assert!(matches!(
            snapshot(&app, &fixture.specification_id),
            Snapshot::Unavailable { .. }
        ));
    }
}

#[test]
fn cross_thread_capture_retains_versions_without_locking_edits_and_deletion_reports_retention() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let note = post(&app, &fixture.specification_id, "Original review note");
    let before = app.preview_discussion_deletion(&note).unwrap();
    assert_eq!(before.retained_run_count, 0);
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let input = capture::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        1,
        &configuration(),
        None,
        (AgentActionIntent::RequestEdit, &trigger.id),
    )
    .unwrap();
    let serialized = serde_json::to_string(&input).unwrap();
    fixture
        .database()
        .execute(
            "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
            rusqlite::params![
                fixture.run_id,
                serialized,
                files::digest(serialized.as_bytes())
            ],
        )
        .unwrap();
    let message = app.latest_human_message(&note).unwrap().unwrap();
    app.correct_message(&message.id, 1, "Corrected for the next review")
        .unwrap();
    assert!(serialized.contains("Original review note"));
    assert!(!serialized.contains("Corrected for the next review"));
    assert!(
        app.delete_discussion(&note, &before.revision_token)
            .is_err()
    );
    let preview = app.preview_discussion_deletion(&note).unwrap();
    assert_eq!(preview.retained_run_count, 1);
    app.delete_discussion(&note, &preview.revision_token)
        .unwrap();
    let retained: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&fixture.run_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(retained, serialized);
}

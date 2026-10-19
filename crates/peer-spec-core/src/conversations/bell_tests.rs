//! Durable bell and atomic read acknowledgements (SPEC-014 T3, SCN-271).
use super::*;
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn post(app: &Workbench, spec: &str, body: &str) -> String {
    let draft = app
        .start_chat_draft(&DiscussionOwner::specification(spec), &id())
        .unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

fn reply(app: &Workbench, conversation: &str) {
    let state = app.writer().unwrap();
    let transaction = state.store.connection.unchecked_transaction().unwrap();
    append_agent_message(
        &transaction,
        conversation,
        &id(),
        "An agent reply",
        "codex:fixture",
        &crate::conversations::newest_message_id(&transaction, conversation),
        &[],
    )
    .unwrap();
    transaction.commit().unwrap();
    publish_changed(&state, conversation).unwrap();
}

fn target(app: &Workbench, conversation: &str) -> ReadTarget {
    ReadTarget {
        conversation_id: conversation.into(),
        message_version: app.read_conversation(conversation).unwrap().message_version,
    }
}

#[test]
fn scn_271_bell_survives_reopen_from_same_data_directory_and_empties_after_review_and_read() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let conversation = post(&app, &fixture.specification_id, "Another discussion");
    reply(&app, &conversation);
    let before = app.bell(20).unwrap();
    assert_eq!(before.attention_count, 0);
    assert_eq!(before.items.len(), 2);
    assert_eq!(
        before.items[0].discussion.group,
        Some(DiscussionGroup::ReadyForReview)
    );
    assert_eq!(before.items[1].discussion.id, conversation);
    assert!(before.items[1].discussion.has_unread_agent_reply);
    drop(app);
    let app = fixture.app();
    assert_eq!(app.bell(20).unwrap(), before);
    app.reject_proposal(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
    )
    .unwrap();
    app.mark_discussions_read(vec![target(&app, &conversation)])
        .unwrap();
    assert_eq!(
        app.bell(20).unwrap(),
        BellPage {
            items: vec![],
            attention_count: 0
        }
    );
}

#[test]
fn bell_orders_needs_input_review_then_replies_without_duplicates_and_counts_beyond_limit() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    fixture.propose(&app);
    reply(&app, &fixture.conversation_id);
    let failed = post(&app, &fixture.specification_id, "Failed");
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot)
            SELECT ?2,?3,json_set(snapshot,'$.status','Failed','$.run_id',?2,'$.conversation_id',?3)
            FROM agent_runs WHERE id=?1",
                params![fixture.run_id, id(), failed],
            )
            .unwrap();
    }
    let first = post(&app, &fixture.specification_id, "First reply");
    reply(&app, &first);
    let second = post(&app, &fixture.specification_id, "Second reply");
    reply(&app, &second);
    let rows = app.bell(20).unwrap();
    assert_eq!(
        rows.items
            .iter()
            .map(|row| row.discussion.id.as_str())
            .collect::<Vec<_>>(),
        [
            failed.as_str(),
            fixture.conversation_id.as_str(),
            second.as_str(),
            first.as_str()
        ]
    );
    assert_eq!(app.bell(1).unwrap().attention_count, 1);
    assert!(app.bell(0).unwrap().items.is_empty());
    assert_eq!(app.bell(0).unwrap().attention_count, 1);
}

#[test]
fn bell_excludes_resolved_discussions_and_unread_human_messages() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let human = post(&app, &fixture.specification_id, "Human unread");
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "UPDATE conversations SET read_message_version=0 WHERE id=?1",
                [&human],
            )
            .unwrap();
    }
    assert!(app.bell(20).unwrap().items.is_empty());
    let rows = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, None)
        .unwrap();
    let row = rows
        .items
        .iter()
        .find(|row| row.discussion.id == human)
        .unwrap();
    assert!(row.discussion.is_unread);
    assert!(!row.discussion.has_unread_agent_reply);
    fixture.propose(&app);
    reply(&app, &fixture.conversation_id);
    let c = app.read_conversation(&fixture.conversation_id).unwrap();
    app.set_conversation_resolved(&c.id, c.message_version, c.resolution_version, true)
        .unwrap();
    assert!(app.bell(20).unwrap().items.is_empty());
}

#[test]
fn bulk_read_keeps_newer_replies_unread_and_publishes_committed_notices_only_for_changes() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    reply(&app, &fixture.conversation_id);
    let observed = target(&app, &fixture.conversation_id);
    reply(&app, &fixture.conversation_id);
    app.mark_discussions_read(vec![observed]).unwrap();
    assert!(
        app.bell(20).unwrap().items[0]
            .discussion
            .has_unread_agent_reply
    );
    let sequence = app.latest_change_sequence();
    let current = target(&app, &fixture.conversation_id);
    app.mark_discussions_read(vec![current.clone()]).unwrap();
    let notices = crate::execution::tests::block_on(
        app.wait_for_changes(sequence, std::time::Duration::ZERO),
    )
    .unwrap();
    assert!(notices.iter().any(|notice| matches!(&notice.kind, ChangeKind::ConversationChanged { conversation_id, .. } if conversation_id == &fixture.conversation_id)));
    assert!(
        notices
            .iter()
            .any(|notice| matches!(&notice.kind, ChangeKind::DiscussionGroupChanged { .. }))
    );
    let sequence = app.latest_change_sequence();
    app.mark_discussions_read(vec![current]).unwrap();
    assert_eq!(app.latest_change_sequence(), sequence);
    assert!(app.bell(20).unwrap().items.is_empty());
}

#[test]
fn bulk_read_unknown_deleted_invalid_or_duplicate_target_rolls_back_every_acknowledgement() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    reply(&app, &fixture.conversation_id);
    let observed = target(&app, &fixture.conversation_id);
    let unknown = ReadTarget {
        conversation_id: id(),
        message_version: 1,
    };
    assert!(matches!(
        app.mark_discussions_read(vec![observed.clone(), unknown]),
        Err(WorkbenchError::NotFound(_))
    ));
    let deleted = post(&app, &fixture.specification_id, "Deleted");
    let preview = app.preview_discussion_deletion(&deleted).unwrap();
    app.delete_discussion(&deleted, &preview.revision_token)
        .unwrap();
    assert!(matches!(
        app.mark_discussions_read(vec![
            observed.clone(),
            ReadTarget {
                conversation_id: deleted,
                message_version: 1
            }
        ]),
        Err(WorkbenchError::NotFound(_))
    ));
    let other = post(&app, &fixture.specification_id, "Invalid observation");
    for version in [-1, 2] {
        assert!(
            app.mark_discussions_read(vec![
                observed.clone(),
                ReadTarget {
                    conversation_id: other.clone(),
                    message_version: version
                }
            ])
            .is_err()
        );
    }
    assert!(
        app.mark_discussions_read(vec![observed.clone(), observed])
            .is_err()
    );
    assert!(
        app.bell(20).unwrap().items[0]
            .discussion
            .has_unread_agent_reply
    );
}

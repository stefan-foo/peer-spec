//! Startup isolation: one unrecoverable record becomes one blocker and never prevents opening
//! (REQ-049.4, REQ-072.3; SCN-161, SCN-214). Source and creation records are covered beside
//! their modules (`review::recovery_tests`, `creation::tests`).
use super::*;
use crate::review::test_support::ProposalFixture;

#[test]
fn an_unrecoverable_agent_run_opens_with_a_discussion_blocker() {
    let fixture = ProposalFixture::new();
    drop(fixture.app());
    fixture
        .database()
        .execute(
            "UPDATE agent_runs SET snapshot='{\"status\":\"Running\"' WHERE id=?1",
            [&fixture.run_id],
        )
        .unwrap();
    // SCN-214: the app opens and other discussions and reads keep working.
    let app = fixture.app();
    assert!(app.list_catalog().is_ok());
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(
        blockers[0].scope,
        RecoveryScope::Discussion {
            conversation_id: fixture.conversation_id.clone()
        }
    );
    assert_eq!(
        blockers[0].kind,
        RecoveryBlockerKind::AgentRun {
            run_id: fixture.run_id.clone()
        }
    );
    assert!(blockers[0].actions.is_empty());
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    assert!(
        app.save_draft(&draft.id, draft.revision, "Other", "Still works")
            .is_ok()
    );
}

#[test]
fn a_failing_queue_activation_opens_with_a_specification_blocker() {
    let fixture = ProposalFixture::new();
    drop(fixture.app());
    fixture
        .database()
        .execute(
            "UPDATE editing_specs SET selected_mode='Unknown mode' WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    let app = fixture.app();
    let blockers = app.recovery_blockers().unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(
        blockers[0].scope,
        RecoveryScope::Specification {
            specification_id: fixture.specification_id.clone()
        }
    );
    assert_eq!(blockers[0].kind, RecoveryBlockerKind::QueueActivation);
    // Nothing is dispatched: the queue stays paused with the reason.
    let (paused, reason): (bool, Option<String>) = fixture
        .database()
        .query_row(
            "SELECT paused,reason FROM editing_specs WHERE specification_id=?1",
            [&fixture.specification_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(paused);
    assert_eq!(
        reason.as_deref(),
        Some("Queue activation failed after restart")
    );
    // Proposals of the specification remain reviewable.
    let proposal = fixture.propose(&app);
    assert!(app.preview_proposal(&proposal.summary.proposal_id).is_ok());
}

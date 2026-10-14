//! Posting side effects on a discussion's proposals (SPEC-016 D11).
use crate::review::ProposalStatus;
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// SPEC-016 D11, REQ-102.3: a person's follow-up keeps the discussion's pending proposal pending
/// and acceptable; the next turn revises it, and Reject stays an explicit action.
#[test]
fn posting_keeps_the_pending_proposal() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "One more thing")
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap();

    let kept = app.read_proposal(&proposal.summary.proposal_id).unwrap();
    assert_eq!(kept.summary.status, ProposalStatus::Pending);
    assert_eq!(
        fixture.accept(&app, &kept).unwrap().summary.status,
        ProposalStatus::Accepted
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Revised\r\nCafé 🚀\r\n"
    );
}

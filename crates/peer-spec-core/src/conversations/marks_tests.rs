//! Specification state marks: one exclusive mark by priority, the same groups as the inbox.
use super::*;
use crate::review::test_support::ProposalFixture;

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn execute(app: &Workbench, sql: &str, values: impl rusqlite::Params) {
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(sql, values)
        .unwrap();
}

fn post(app: &Workbench, spec: &str, text: &str) -> String {
    let draft = app
        .start_chat_draft(&DiscussionOwner::specification(spec), &id())
        .unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", text).unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

/// Copies the fixture's run into `conversation` with `status`.
fn run(app: &Workbench, fixture: &ProposalFixture, conversation: &str, status: &str) {
    execute(
        app,
        "INSERT INTO agent_runs(id,conversation_id,snapshot)
         SELECT ?2,?3,json_set(snapshot,'$.status',?4,'$.run_id',?2,'$.conversation_id',?3)
         FROM agent_runs WHERE id=?1",
        params![fixture.run_id, id(), conversation, status],
    );
}

fn only(app: &Workbench, fixture: &ProposalFixture) -> Option<SpecificationMarks> {
    let marks = app.specification_marks(None).unwrap();
    assert!(
        marks
            .iter()
            .all(|marks| marks.specification_id == fixture.specification_id)
    );
    marks.into_iter().next()
}

#[test]
fn marks_follow_needs_you_then_review_then_working_and_agree_with_the_bell() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    assert_eq!(only(&app, &fixture), None);

    fixture.propose(&app);
    let review = only(&app, &fixture).unwrap();
    assert_eq!(review.mark, SpecificationMark::ChangesToReview);
    assert_eq!((review.needs_you, review.changes_to_review), (0, 1));
    assert_eq!(app.bell(10).unwrap().attention_count, 0);
    assert_eq!(
        app.discussion_inbox(None, DiscussionInboxFilter::Open, None)
            .unwrap()
            .waiting_for_you_count,
        0
    );

    let working = post(&app, &fixture.specification_id, "Working");
    run(&app, &fixture, &working, "Running");
    let marks = only(&app, &fixture).unwrap();
    assert_eq!(marks.mark, SpecificationMark::ChangesToReview);
    assert_eq!((marks.changes_to_review, marks.working), (1, 1));

    // A failed run of the reviewed discussion needs the person and takes the mark; the
    // discussion counts once, as needs you.
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Failed') WHERE id=?1",
        [&fixture.run_id],
    );
    let marks = only(&app, &fixture).unwrap();
    assert_eq!(marks.mark, SpecificationMark::NeedsYou);
    assert_eq!(
        (marks.needs_you, marks.changes_to_review, marks.working),
        (1, 0, 1)
    );
    assert_eq!(app.bell(10).unwrap().attention_count, marks.needs_you);
}

#[test]
fn marks_ignore_resolved_discussions_and_other_projects() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let conversation = post(&app, &fixture.specification_id, "Working");
    run(&app, &fixture, &conversation, "Running");
    let marks = only(&app, &fixture).unwrap();
    assert_eq!(marks.mark, SpecificationMark::AgentWorking);
    assert!(
        app.specification_marks(Some("another-project"))
            .unwrap()
            .is_empty()
    );

    execute(
        &app,
        "UPDATE conversations SET resolved=1 WHERE id=?1",
        [&conversation],
    );
    assert_eq!(only(&app, &fixture), None);
}

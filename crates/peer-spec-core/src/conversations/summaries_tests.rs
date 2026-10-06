//! Discussion row derivations: attention priority, the Needs attention filter's paging, previews
//! and the attention notice. Real disposable stores; runs, jobs and questions are written as rows.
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

fn set_run_status(app: &Workbench, run_id: &str, status: &str) {
    execute(
        app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status',?2) WHERE id=?1",
        params![run_id, status],
    );
}

fn row(app: &Workbench, specification_id: &str, conversation_id: &str) -> DiscussionSummary {
    app.discussion_summaries(
        specification_id,
        DiscussionScope::Global,
        DiscussionFilter::All,
        DiscussionSort::LatestActivity,
        None,
    )
    .unwrap()
    .items
    .into_iter()
    .find(|summary| summary.id == conversation_id)
    .unwrap()
}

fn attention(app: &Workbench, fixture: &ProposalFixture) -> Option<DiscussionAttention> {
    row(app, &fixture.specification_id, &fixture.conversation_id).attention
}

/// Posts a new global discussion and returns its identity.
fn post(app: &Workbench, specification_id: &str, body: &str) -> String {
    let draft = app.start_chat_draft(specification_id, &id()).unwrap();
    let saved = app.save_draft(&draft.id, draft.revision, "", body).unwrap();
    app.submit_message(&saved.id, saved.revision, &id())
        .unwrap()
        .conversation_id
}

/// Gives `conversation_id` a personal run with `status`, copied from the fixture's run.
fn add_run(app: &Workbench, fixture: &ProposalFixture, conversation_id: &str, status: &str) {
    execute(
        app,
        "INSERT INTO agent_runs(id,conversation_id,snapshot)
         SELECT ?2,?3,json_set(snapshot,'$.status',?4,'$.run_id',?2,'$.conversation_id',?3)
         FROM agent_runs WHERE id=?1",
        params![fixture.run_id, id(), conversation_id, status],
    );
}

#[test]
fn attention_reports_the_most_urgent_need_and_only_needs_the_person_must_act_on() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    // A completed run with nothing outstanding needs nothing.
    assert_eq!(attention(&app, &fixture), None);

    // The person's own Pause holds nothing of this discussion.
    execute(
        &app,
        "UPDATE editing_specs SET paused=1,effective_mode='SequentialSessions',selected_mode='SequentialSessions' WHERE specification_id=?1",
        [&fixture.specification_id],
    );
    assert_eq!(attention(&app, &fixture), None);
    execute(
        &app,
        "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,state,input,digest)
         VALUES(?1,?2,?3,'SequentialSessions',0,1,'Failed','{}','digest')",
        params![fixture.run_id, fixture.specification_id, fixture.conversation_id],
    );
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::QueuePaused)
    );

    set_run_status(&app, &fixture.run_id, "Failed");
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::RunFailed)
    );
    set_run_status(&app, &fixture.run_id, "Interrupted");
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::RunFailed)
    );
    // A run the person stopped is not a failure.
    set_run_status(&app, &fixture.run_id, "Stopped");
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::QueuePaused)
    );

    set_run_status(&app, &fixture.run_id, "Completed");
    let proposal = fixture.propose(&app);
    set_run_status(&app, &fixture.run_id, "Failed");
    assert_eq!(attention(&app, &fixture), Some(DiscussionAttention::Review));

    // A live question outranks everything; an answered or ended one does not count.
    set_run_status(&app, &fixture.run_id, "WaitingForAnswers");
    execute(
        &app,
        "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,'q','{}','[]')",
        [&fixture.run_id],
    );
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::Question)
    );
    set_run_status(&app, &fixture.run_id, "Completed");
    assert_eq!(attention(&app, &fixture), Some(DiscussionAttention::Review));
    set_run_status(&app, &fixture.run_id, "Running");
    execute(
        &app,
        "INSERT INTO agent_answers(run_id,request_id,answers) VALUES(?1,'q','[]')",
        [&fixture.run_id],
    );
    assert_eq!(attention(&app, &fixture), Some(DiscussionAttention::Review));

    // Rejecting the suggestion leaves the queue's hold.
    set_run_status(&app, &fixture.run_id, "Completed");
    app.reject_proposal(
        &proposal.summary.proposal_id,
        &proposal.summary.group_digest,
        &proposal.summary.base_revision,
    )
    .unwrap();
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::QueuePaused)
    );
}

#[test]
fn needs_attention_pages_only_discussions_that_need_the_person_in_activity_order() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut expected = Vec::new();
    for index in 0..(DISCUSSION_PAGE_SIZE + 6) {
        let conversation_id = post(&app, &fixture.specification_id, &format!("Item {index}"));
        let failed = index % 3 != 0;
        add_run(
            &app,
            &fixture,
            &conversation_id,
            if failed { "Failed" } else { "Completed" },
        );
        if failed {
            expected.push(conversation_id);
        }
    }
    expected.reverse();
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = app
            .discussion_summaries(
                &fixture.specification_id,
                DiscussionScope::Global,
                DiscussionFilter::NeedsAttention,
                DiscussionSort::LatestActivity,
                cursor.as_ref(),
            )
            .unwrap();
        assert!(page.items.len() <= DISCUSSION_PAGE_SIZE);
        assert!(
            page.items
                .iter()
                .all(|item| item.attention == Some(DiscussionAttention::RunFailed))
        );
        // A discussion that gains a message moves to the front and is not repeated.
        if seen.is_empty() {
            let moved = page.items.last().unwrap().id.clone();
            let draft = app.start_reply_draft(&moved, &id()).unwrap();
            let saved = app
                .save_draft(&draft.id, draft.revision, &draft.title, "Moved on")
                .unwrap();
            app.submit_message(&saved.id, saved.revision, &id())
                .unwrap();
        }
        seen.extend(page.items.into_iter().map(|item| item.id));
        if !page.has_more {
            break;
        }
        cursor = page.next_cursor;
    }
    assert_eq!(seen, expected);
}

#[test]
fn rows_carry_a_bounded_preview_of_the_newest_message_and_its_commit_time() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let long = format!("First   line\n\n**bold**\t{}", "é".repeat(200));
    let conversation_id = post(&app, &fixture.specification_id, &long);
    let summary = row(&app, &fixture.specification_id, &conversation_id);
    let preview = summary.preview.unwrap();
    assert_eq!(preview.author, Actor::LocalHuman);
    assert!(preview.text.starts_with("First line **bold** é"));
    assert!(preview.text.ends_with('…'));
    assert_eq!(
        preview.text.chars().count(),
        DISCUSSION_PREVIEW_CHARACTERS + 1
    );
    let recorded: String = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT v.recorded_at FROM messages m JOIN message_versions v ON v.message_id=m.id AND v.version=1
             WHERE m.conversation_id=?1",
            [&conversation_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(summary.last_activity_at, Some(recorded));
}

#[test]
fn preview_text_collapses_whitespace_and_cuts_on_character_boundaries() {
    assert_eq!(preview_text("  a \n\t b  ", 10), "a b");
    assert_eq!(preview_text("abcdef", 6), "abcdef");
    assert_eq!(preview_text("abc def", 4), "abc…");
    assert_eq!(preview_text("🚀🚀🚀", 2), "🚀🚀…");
    // A cut never ends on a joiner of an emoji sequence.
    assert_eq!(preview_text("ab\u{200d}cd", 3), "ab…");
}

#[test]
fn attention_notices_are_published_only_when_the_derived_value_changes() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let publish = |app: &Workbench| {
        let state = app.writer().unwrap();
        publish_attention(&state, &fixture.specification_id, None).unwrap();
    };
    let before = app.latest_change_sequence();
    publish(&app);
    // The first derivation in a session is announced; an unchanged one is not.
    assert_eq!(app.latest_change_sequence(), before + 1);
    publish(&app);
    assert_eq!(app.latest_change_sequence(), before + 1);
    set_run_status(&app, &fixture.run_id, "Failed");
    publish(&app);
    assert_eq!(app.latest_change_sequence(), before + 2);
}

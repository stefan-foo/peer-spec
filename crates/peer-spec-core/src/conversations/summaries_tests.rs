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
        DiscussionScope::Global.into(),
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
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification_id),
            &id(),
        )
        .unwrap();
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
fn a_dismissed_failure_no_longer_needs_the_person_and_keeps_the_run() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let group =
        |app: &Workbench| row(app, &fixture.specification_id, &fixture.conversation_id).group;
    // A completed run cannot be dismissed, nor an unknown one.
    assert!(matches!(
        app.dismiss_run_failure(&fixture.run_id),
        Err(WorkbenchError::Conflict(_))
    ));
    assert!(matches!(
        app.dismiss_run_failure(&id()),
        Err(WorkbenchError::NotFound(_))
    ));

    let first = fixture.run_id.clone();
    set_run_status(&app, &first, "Failed");
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::RunFailed)
    );
    assert_eq!(group(&app), Some(DiscussionGroup::NeedsInput));
    let run_before = serde_json::to_value(app.agent_run(&first).unwrap()).unwrap();
    let sequence = app.latest_change_sequence();

    app.dismiss_run_failure(&first).unwrap();
    assert_eq!(attention(&app, &fixture), None);
    assert_ne!(group(&app), Some(DiscussionGroup::NeedsInput));
    assert!(
        app.conversation_snapshot(&fixture.conversation_id)
            .unwrap()
            .latest_run_failure_dismissed
    );
    // The run and its evidence are unchanged; every window hears of the discussion.
    assert_eq!(
        serde_json::to_value(app.agent_run(&first).unwrap()).unwrap(),
        run_before
    );
    assert!(app.latest_change_sequence() > sequence);
    // Dismissing again changes and announces nothing.
    let sequence = app.latest_change_sequence();
    app.dismiss_run_failure(&first).unwrap();
    assert_eq!(app.latest_change_sequence(), sequence);

    // A newer failed run needs the person again: the older dismissal does not cover it.
    add_run(&app, &fixture, &fixture.conversation_id, "Failed");
    assert_eq!(
        attention(&app, &fixture),
        Some(DiscussionAttention::RunFailed)
    );
    assert!(
        !app.conversation_snapshot(&fixture.conversation_id)
            .unwrap()
            .latest_run_failure_dismissed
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
                DiscussionScope::Global.into(),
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
fn rows_name_the_person_who_started_the_discussion() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let conversation_id = post(&app, &fixture.specification_id, "Why paging?");
    let starter = row(&app, &fixture.specification_id, &conversation_id).starter;
    assert!(starter.is_some_and(|person| person.is_self));

    // A discussion a peer started names the peer.
    execute(
        &app,
        "INSERT INTO people(id,pin,label,is_self) VALUES('ana',?1,'Ana Petrović',0)",
        [&"a".repeat(64)],
    );
    execute(
        &app,
        "UPDATE message_versions SET person_id='ana'
         WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
        [&conversation_id],
    );
    let starter = row(&app, &fixture.specification_id, &conversation_id).starter;
    assert_eq!(
        starter,
        Some(crate::people::PersonRef {
            id: "ana".into(),
            label: "Ana Petrović".into(),
            is_self: false,
            pin: Some("a".repeat(64)),
        })
    );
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
        publish_groups(
            &state,
            &DiscussionOwner::specification(&fixture.specification_id),
            None,
        )
        .unwrap();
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

#[test]
fn all_scopes_lists_global_and_inline_discussions_in_one_order_and_filters_them() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    let specification_id = fixture.specification_id.as_str();
    let inline = fixture.conversation_id.clone();
    let older = post(&app, specification_id, "Older global");
    let newer = post(&app, specification_id, "Newer global");
    let list = |scope: Option<DiscussionScope>, filter: DiscussionFilter| -> Vec<String> {
        app.discussion_summaries(
            specification_id,
            scope,
            filter,
            DiscussionSort::LatestActivity,
            None,
        )
        .unwrap()
        .items
        .into_iter()
        .map(|summary| summary.id)
        .collect()
    };

    // One order across scopes: the newest activity first, whatever the scope.
    assert_eq!(
        list(None, DiscussionFilter::All),
        [newer.clone(), older.clone(), inline.clone()]
    );
    let reply = app.start_reply_draft(&inline, &id()).unwrap();
    let reply = app
        .save_draft(&reply.id, reply.revision, "", "Reply")
        .unwrap();
    app.submit_message(&reply.id, reply.revision, &id())
        .unwrap();
    assert_eq!(
        list(None, DiscussionFilter::All),
        [inline.clone(), newer.clone(), older.clone()]
    );
    // A single scope still lists only its own discussions.
    assert_eq!(
        list(Some(DiscussionScope::Global), DiscussionFilter::All),
        [newer.clone(), older.clone()]
    );
    assert_eq!(
        list(Some(DiscussionScope::Inline), DiscussionFilter::All),
        [inline.clone()]
    );

    // Resolve all covers both scopes together; a single scope still refuses the other one.
    let target = |conversation_id: &str| {
        let conversation = app.read_conversation(conversation_id).unwrap();
        ResolutionTarget {
            conversation_id: conversation.id,
            message_version: conversation.message_version,
            resolution_version: conversation.resolution_version,
        }
    };
    assert!(
        app.resolve_discussions(
            specification_id,
            Some(DiscussionScope::Global),
            &[target(&inline)]
        )
        .is_err()
    );
    app.resolve_discussions(specification_id, None, &[target(&older), target(&inline)])
        .unwrap();
    // The status filters apply across both scopes.
    assert_eq!(list(None, DiscussionFilter::Open), [newer.clone()]);
    assert_eq!(
        list(None, DiscussionFilter::Resolved),
        [inline.clone(), older.clone()]
    );

    // The inline passage is located with its lines; once its text is gone it is the only
    // unattached discussion of the list.
    let Some(DiscussionAttachment::Located(AnchorResolution::Attached(attachment))) = app
        .read_conversation_anchor(&inline, None)
        .unwrap()
        .map(|anchor| anchor.current)
    else {
        panic!("the inline passage should be attached");
    };
    assert_eq!(
        attachment.lines(),
        crate::anchors::SourceLines { first: 2, last: 2 }
    );
    assert!(list(None, DiscussionFilter::Unattached).is_empty());
    assert!(list(Some(DiscussionScope::Global), DiscussionFilter::Unattached).is_empty());
    std::fs::write(fixture.root.join("spec/README.md"), "Entirely different\n").unwrap();
    assert_eq!(list(None, DiscussionFilter::Unattached), [inline.clone()]);
    assert_eq!(
        list(Some(DiscussionScope::Inline), DiscussionFilter::Unattached),
        [inline]
    );
    assert!(list(Some(DiscussionScope::Global), DiscussionFilter::Unattached).is_empty());
}

#[test]
fn source_lines_cover_the_selected_bytes() {
    use crate::anchors::SourceLines;
    let text = "one\ntwo\nthree\n";
    assert_eq!(
        SourceLines::of(text, 0, 3),
        SourceLines { first: 1, last: 1 }
    );
    // A selection that ends with its line break stays on that line.
    assert_eq!(
        SourceLines::of(text, 4, 8),
        SourceLines { first: 2, last: 2 }
    );
    assert_eq!(
        SourceLines::of(text, 2, 10),
        SourceLines { first: 1, last: 3 }
    );
    // A multi-byte last character is counted by its bytes, never split.
    assert_eq!(
        SourceLines::of("a\n🚀", 2, 6),
        SourceLines { first: 2, last: 2 }
    );
}

//! Inbox grouping, catalog membership, snapshot counts, paging and indexed query regression.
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
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(spec),
            &id(),
        )
        .unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", text).unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

fn run(app: &Workbench, fixture: &ProposalFixture, conversation: &str, status: &str) -> String {
    let run_id = id();
    execute(
        app,
        "INSERT INTO agent_runs(id,conversation_id,snapshot)
        SELECT ?2,?3,json_set(snapshot,'$.status',?4,'$.run_id',?2,'$.conversation_id',?3)
        FROM agent_runs WHERE id=?1",
        params![fixture.run_id, run_id, conversation, status],
    );
    run_id
}

fn group(app: &Workbench, fixture: &ProposalFixture) -> Option<DiscussionGroup> {
    app.discussion_summaries(
        &fixture.specification_id,
        None,
        DiscussionFilter::All,
        DiscussionSort::LatestActivity,
        None,
    )
    .unwrap()
    .items
    .into_iter()
    .find(|row| row.id == fixture.conversation_id)
    .unwrap()
    .group
}

#[test]
fn group_precedence_keeps_needs_input_above_review_and_working_above_unread() {
    let fixture = ProposalFixture::new_inline();
    let app = fixture.app();
    fixture.propose(&app);
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::ReadyForReview));
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','WaitingForAnswers') WHERE id=?1",
        [&fixture.run_id],
    );
    execute(
        &app,
        "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,'q','{}','[]')",
        [&fixture.run_id],
    );
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::NeedsInput));
    // A Review attention still explains the pending proposal, but must not hide a failed run.
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Failed') WHERE id=?1",
        [&fixture.run_id],
    );
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::NeedsInput));
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Running') WHERE id=?1",
        [&fixture.run_id],
    );
    execute(
        &app,
        "INSERT INTO agent_answers(run_id,request_id,answers) VALUES(?1,'q','[]')",
        [&fixture.run_id],
    );
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::ReadyForReview));

    let conversation = post(&app, &fixture.specification_id, "Working and unread");
    run(&app, &fixture, &conversation, "Running");
    execute(
        &app,
        "UPDATE conversations SET read_message_version=0 WHERE id=?1",
        [&conversation],
    );
    let inbox = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, None)
        .unwrap();
    let row = inbox
        .items
        .iter()
        .find(|row| row.discussion.id == conversation)
        .unwrap();
    assert!(row.discussion.is_unread);
    assert_eq!(row.discussion.group, Some(DiscussionGroup::Working));
    assert_eq!(inbox.counts.working, 1);
    assert_eq!(inbox.counts.ready_for_review, 1);
}

#[test]
fn inbox_pages_across_specs_projects_and_unavailable_sources_with_snapshot_counts() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    fixture.propose(&app);
    let projects = [id(), id()];
    for (index, project) in projects.iter().enumerate() {
        execute(
            &app,
            "INSERT INTO projects(id,identity,path,label,roots,ordinal,trust)
            VALUES(?1,?1,?2,?3,'[]',?4,'Untrusted')",
            params![
                project,
                fixture.root.to_str().unwrap(),
                format!("Project {index}"),
                index as i64
            ],
        );
    }
    let mut specs = vec![fixture.specification_id.clone()];
    for index in 1..4 {
        let path = fixture.root.join(format!("spec-{index}"));
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("README.md"), "# Inbox\n").unwrap();
        specs.push(app.open_specification(path.to_str().unwrap()).unwrap().id);
    }
    for (index, spec) in specs.iter().enumerate() {
        execute(
            &app,
            "UPDATE specifications SET project_id=?2 WHERE id=?1",
            params![spec, projects[index % 2]],
        );
    }
    app.writer().unwrap().publish_catalog().unwrap();
    let mut expected = vec![(
        1,
        app.read_conversation(&fixture.conversation_id)
            .unwrap()
            .latest_message_ordinal
            .unwrap(),
        fixture.conversation_id.clone(),
    )];
    for index in 0..120 {
        let spec = &specs[index % 4];
        let conversation = post(&app, spec, &format!("Item {index}"));
        let rank = match index % 4 {
            0 => {
                run(&app, &fixture, &conversation, "Failed");
                0
            }
            1 => {
                run(&app, &fixture, &conversation, "Running");
                2
            }
            2 => {
                execute(
                    &app,
                    "UPDATE conversations SET read_message_version=0 WHERE id=?1",
                    [&conversation],
                );
                3
            }
            _ => {
                let stored = app.read_conversation(&conversation).unwrap();
                app.mark_conversation_read(&conversation, stored.message_version)
                    .unwrap();
                4
            }
        };
        expected.push((
            rank,
            app.read_conversation(&conversation)
                .unwrap()
                .latest_message_ordinal
                .unwrap(),
            conversation,
        ));
    }
    expected.sort_by_key(|(rank, activity, _)| (*rank, std::cmp::Reverse(*activity)));
    // Source availability is deliberately not an inbox membership condition.
    execute(
        &app,
        "UPDATE specifications SET available=0 WHERE id=?1",
        [&specs[2]],
    );
    app.writer().unwrap().publish_catalog().unwrap();
    std::fs::rename(fixture.root.join("spec"), fixture.root.join("missing-spec")).unwrap();
    let mut seen = Vec::new();
    let mut cursor = None;
    let expected_counts = DiscussionGroupCounts {
        needs_input: 30,
        ready_for_review: 1,
        working: 30,
        unread: 30,
        recent: 30,
    };
    loop {
        let page = app
            .discussion_inbox(None, DiscussionInboxFilter::Open, cursor.as_ref())
            .unwrap();
        assert_eq!(page.counts, expected_counts);
        assert_eq!(page.waiting_for_you_count, 31);
        for row in &page.items {
            assert!(projects.contains(row.project_id.as_ref().unwrap()));
            assert!(row.project_title.as_ref().unwrap().starts_with("Project "));
            assert_eq!(
                row.specification_id.as_ref(),
                row.discussion.specification_id.as_ref()
            );
            assert!(row.specification_title.is_some());
        }
        seen.extend(page.items.into_iter().map(|row| row.discussion.id));
        if !page.has_more {
            break;
        }
        cursor = page.next_cursor;
    }
    assert_eq!(
        seen,
        expected
            .into_iter()
            .map(|(_, _, id)| id)
            .collect::<Vec<_>>()
    );
    let limited = app
        .discussion_inbox(Some(&projects[1]), DiscussionInboxFilter::Open, None)
        .unwrap();
    assert_eq!(limited.items.len(), 50);
    assert!(
        limited
            .items
            .iter()
            .all(|row| row.project_id.as_ref() == Some(&projects[1]))
    );
    assert_eq!(
        limited.counts,
        DiscussionGroupCounts {
            working: 30,
            recent: 30,
            ..Default::default()
        }
    );
    let conversation = app.read_conversation(&fixture.conversation_id).unwrap();
    app.set_conversation_resolved(
        &conversation.id,
        conversation.message_version,
        conversation.resolution_version,
        true,
    )
    .unwrap();
    let resolved = app
        .discussion_inbox(None, DiscussionInboxFilter::Resolved, None)
        .unwrap();
    assert_eq!(resolved.items.len(), 1);
    assert_eq!(resolved.items[0].discussion.group, None);
    assert_eq!(resolved.counts.ready_for_review, 0);
    assert_eq!(resolved.waiting_for_you_count, 30);
    // Closing a project removes its discussions from published membership, regardless of source.
    execute(
        &app,
        "UPDATE projects SET opened=0 WHERE id=?1",
        [&projects[1]],
    );
    app.writer().unwrap().publish_catalog().unwrap();
    let closed = app
        .discussion_inbox(Some(&projects[1]), DiscussionInboxFilter::Open, None)
        .unwrap();
    assert!(closed.items.is_empty());
    assert_eq!(closed.counts, DiscussionGroupCounts::default());
    assert_eq!(closed.waiting_for_you_count, 0);
}

#[test]
fn inbox_cursor_rejects_other_scope_filter_version_and_malformed_keys() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let row = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, None)
        .unwrap()
        .items
        .remove(0);
    let cursor = InboxKey::of(&row)
        .cursor(None, DiscussionInboxFilter::Open)
        .unwrap();
    assert!(
        app.discussion_inbox(Some("other"), DiscussionInboxFilter::Open, Some(&cursor))
            .is_err()
    );
    assert!(
        app.discussion_inbox(None, DiscussionInboxFilter::Resolved, Some(&cursor))
            .is_err()
    );
    for token in [
        "garbage",
        "i2.[null,\"Open\",4,1,1]",
        "i1.[null,\"Open\",9,1,1]",
        "i1.[null,\"Open\",4,-2,1]",
        "i1.[null,\"Open\",4,1,0]",
    ] {
        assert!(
            app.discussion_inbox(
                None,
                DiscussionInboxFilter::Open,
                Some(&DiscussionInboxCursor::new(token.into()))
            )
            .is_err()
        );
    }
    // Beyond the last row still returns counts from the same scope.
    let last = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, Some(&cursor))
        .unwrap();
    assert!(last.items.is_empty());
    assert_eq!(last.counts.recent + last.counts.unread, 1);
    assert!(last.next_cursor.is_none());
}

#[test]
fn run_waiting_for_a_question_publishes_group_notice_without_polling() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Running') WHERE id=?1",
        [&fixture.run_id],
    );
    crate::agent::publish_run(&app.writer().unwrap(), &fixture.run_id).unwrap();
    let before = app.latest_change_sequence();
    execute(
        &app,
        "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','WaitingForAnswers') WHERE id=?1",
        [&fixture.run_id],
    );
    execute(
        &app,
        "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,'q','{}','[]')",
        [&fixture.run_id],
    );
    crate::agent::publish_run(&app.writer().unwrap(), &fixture.run_id).unwrap();
    let notices =
        crate::execution::tests::block_on(app.wait_for_changes(before, std::time::Duration::ZERO))
            .unwrap();
    assert!(notices.iter().any(|notice| matches!(&notice.kind,ChangeKind::DiscussionGroupChanged { specification_id:Some(spec),project_id:None } if spec == &fixture.specification_id)));
    let page = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, None)
        .unwrap();
    assert_eq!(
        page.items[0].discussion.group,
        Some(DiscussionGroup::NeedsInput)
    );
    assert_eq!(page.counts.needs_input + page.counts.ready_for_review, 1);
    assert_eq!(page.waiting_for_you_count, 1);
}

#[test]
fn queue_and_follow_up_transitions_publish_groups_and_resolved_rows_have_none() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let conversation = app.read_conversation(&fixture.conversation_id).unwrap();
    app.mark_conversation_read(&conversation.id, conversation.message_version)
        .unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::Recent));
    let changed = |before| {
        let notices = crate::execution::tests::block_on(
            app.wait_for_changes(before, std::time::Duration::ZERO),
        )
        .unwrap();
        assert!(
            notices
                .iter()
                .any(|notice| matches!(notice.kind, ChangeKind::DiscussionGroupChanged { .. }))
        );
    };
    let before = app.latest_change_sequence();
    execute(&app,"INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,state,input,digest)
        VALUES(?1,?2,?3,'SequentialSessions',0,1,'Queued','{}','digest')",
        params![fixture.run_id,fixture.specification_id,fixture.conversation_id]);
    // The scheduler advances the editing revision in the same commit as job changes.
    execute(
        &app,
        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
        [&fixture.specification_id],
    );
    crate::agent::scheduling::publish_editing(&app.writer().unwrap(), &fixture.specification_id)
        .unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::Working));
    changed(before);
    let before = app.latest_change_sequence();
    execute(
        &app,
        "UPDATE editing_jobs SET state='Failed' WHERE id=?1",
        [&fixture.run_id],
    );
    execute(
        &app,
        "UPDATE editing_specs SET paused=1,effective_mode='SequentialSessions',revision=revision+1 WHERE specification_id=?1",
        [&fixture.specification_id],
    );
    crate::agent::scheduling::publish_editing(&app.writer().unwrap(), &fixture.specification_id)
        .unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::NeedsInput));
    changed(before);
    execute(
        &app,
        "UPDATE editing_jobs SET state='Skipped' WHERE id=?1",
        [&fixture.run_id],
    );
    execute(
        &app,
        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
        [&fixture.specification_id],
    );
    crate::agent::scheduling::publish_editing(&app.writer().unwrap(), &fixture.specification_id)
        .unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::Recent));
    let before = app.latest_change_sequence();
    let follow_up = id();
    execute(
        &app,
        "INSERT INTO discussion_follow_ups(id,conversation_id,body,mode) VALUES(?1,?2,'Next','Ask')",
        params![follow_up, fixture.conversation_id],
    );
    crate::agent::publish_follow_ups(&app.writer().unwrap(), &fixture.conversation_id).unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::Working));
    changed(before);
    let before = app.latest_change_sequence();
    execute(
        &app,
        "UPDATE discussion_follow_ups SET hold_reason='Restarted' WHERE id=?1",
        [&follow_up],
    );
    crate::agent::publish_follow_ups(&app.writer().unwrap(), &fixture.conversation_id).unwrap();
    assert_eq!(group(&app, &fixture), Some(DiscussionGroup::Recent));
    changed(before);
    let before = app.latest_change_sequence();
    let conversation = app.read_conversation(&fixture.conversation_id).unwrap();
    app.set_conversation_resolved(
        &conversation.id,
        conversation.message_version,
        conversation.resolution_version,
        true,
    )
    .unwrap();
    assert_eq!(group(&app, &fixture), None);
    changed(before);
}

#[test]
fn inbox_query_plan_uses_indexes_over_three_hundred_discussions() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    for index in 0..300 {
        let conversation = post(&app, &fixture.specification_id, &format!("Queued {index}"));
        let run_id = run(&app, &fixture, &conversation, "Queued");
        execute(&app,"INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,state,input,digest)
            VALUES(?1,?2,?3,'SequentialSessions',0,?4,'Queued','{}','digest')",
            params![run_id,fixture.specification_id,conversation,index]);
    }
    let reads = app.core.reads().unwrap();
    let mut query = reads
        .prepare(&format!("EXPLAIN QUERY PLAN {}", inbox_sql()))
        .unwrap();
    let plan = query
        .query_map(
            params![
                serde_json::to_string(&[&fixture.specification_id]).unwrap(),
                None::<String>,
                false,
                None::<i64>,
                None::<i64>,
                None::<i64>,
                51
            ],
            |row| row.get::<_, String>(3),
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let plan = plan.join("\n");
    println!("Inbox plan over 301 discussions and 300 jobs:\n{plan}");
    assert!(plan.contains("conversations_specification"));
    assert!(plan.contains("agent_runs_conversation"));
    assert!(plan.contains("messages_conversation"));
    assert!(plan.contains("editing_jobs_conversation_state"));
    assert!(plan.contains("editing_jobs_reconciliation_run"));
    assert!(
        !plan.lines().any(|line| line == "SCAN j"),
        "worker ownership must not scan every job per discussion"
    );
    drop(query);
    drop(reads);
    let start = std::time::Instant::now();
    let page = app
        .discussion_inbox(None, DiscussionInboxFilter::Open, None)
        .unwrap();
    println!("Inbox statement elapsed: {:?}", start.elapsed());
    assert_eq!(page.counts.working, 300);
    assert_eq!(page.items.len(), 50);
    assert!(page.has_more);
}

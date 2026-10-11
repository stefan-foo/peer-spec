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
    post_owned(app, &DiscussionOwner::specification(spec), text)
}

/// Posts a new discussion of `owner` (a specification or a project) with one message.
fn post_owned(app: &Workbench, owner: &DiscussionOwner, text: &str) -> String {
    let draft = app.start_chat_draft(owner, &id()).unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, "", text).unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .conversation_id
}

/// Posts a reply to an existing discussion, which moves its activity to the newest.
fn reply(app: &Workbench, conversation_id: &str, text: &str) {
    let draft = app.start_reply_draft(conversation_id, &id()).unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap();
}

/// The inbox membership document for one specification and the given projects.
fn membership(specification_id: &str, projects: &[&str]) -> String {
    serde_json::json!({"specifications": [specification_id], "projects": projects}).to_string()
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
    // Two project discussions (SPEC-014 T4c; SCN-268 with project rows): one needs input after a
    // failed run, the other is working and unread, and each is in that group only.
    for (index, project) in projects.iter().enumerate() {
        let conversation = post_owned(
            &app,
            &DiscussionOwner::project(project),
            &format!("Project item {index}"),
        );
        let rank = if index == 0 {
            run(&app, &fixture, &conversation, "Failed");
            0
        } else {
            run(&app, &fixture, &conversation, "Running");
            execute(
                &app,
                "UPDATE conversations SET read_message_version=0 WHERE id=?1",
                [&conversation],
            );
            2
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
        needs_input: 31,
        ready_for_review: 1,
        working: 31,
        unread: 30,
        recent: 30,
    };
    let mut project_rows = 0;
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
            if row.discussion.project_id.is_some() {
                // A project discussion lives in its own project and has no specification.
                assert_eq!(row.project_id, row.discussion.project_id);
                assert!(row.specification_title.is_none());
                project_rows += 1;
            } else {
                assert!(row.specification_title.is_some());
            }
        }
        if cursor.is_none() {
            // A discussion already listed receives a message between pages: it moves ahead of
            // the cursor within its group and is neither repeated nor makes a later row skip.
            let moved = &page.items[1];
            assert_eq!(moved.discussion.group, Some(DiscussionGroup::NeedsInput));
            reply(&app, &moved.discussion.id, "A message between pages");
        }
        seen.extend(page.items.into_iter().map(|row| row.discussion.id));
        if !page.has_more {
            break;
        }
        cursor = page.next_cursor;
    }
    assert_eq!(project_rows, 2);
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
    // The project filter matches both owners: the project's own discussion and its
    // specifications' discussions.
    assert!(
        limited
            .items
            .iter()
            .any(|row| row.discussion.project_id.as_ref() == Some(&projects[1]))
    );
    assert!(
        limited
            .items
            .iter()
            .any(|row| row.discussion.specification_id.is_some())
    );
    assert_eq!(
        limited.counts,
        DiscussionGroupCounts {
            working: 31,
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
    assert_eq!(resolved.waiting_for_you_count, 31);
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
    let project = id();
    execute(
        &app,
        "INSERT INTO projects(id,identity,path,label,roots,ordinal,trust)
        VALUES(?1,?1,?2,'Plan project','[]',0,'Untrusted')",
        params![project, fixture.root.to_str().unwrap()],
    );
    app.writer().unwrap().publish_catalog().unwrap();
    for index in 0..20 {
        post_owned(
            &app,
            &DiscussionOwner::project(&project),
            &format!("Project {index}"),
        );
    }
    let reads = app.core.reads().unwrap();
    let mut query = reads
        .prepare(&format!("EXPLAIN QUERY PLAN {}", inbox_sql()))
        .unwrap();
    let plan = query
        .query_map(
            params![
                membership(&fixture.specification_id, &[&project]),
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
    println!("Inbox plan over 321 discussions and 300 jobs:\n{plan}");
    assert!(plan.contains("conversations_specification"));
    // Project discussions are found through their partial owner index, not a table scan.
    assert!(plan.contains("conversations_project"));
    assert!(!plan.lines().any(|line| line == "SCAN c"));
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
    assert_eq!(page.counts.unread + page.counts.recent, 21);
    assert_eq!(page.items.len(), 50);
    assert!(page.has_more);
}

/// SPEC-014 design §5.4: the time of one inbox page over a generated store of 5,000 discussions
/// (4,000 specification discussions over four specifications of two projects, 1,000 project
/// discussions, a run in every fourth). Deliberate measurement, not a routine check:
/// `-p peer-spec-core --lib -- conversations::inbox::tests::inbox_page_over_five_thousand --ignored --nocapture`.
#[test]
#[ignore = "measurement over a generated store; run deliberately"]
fn inbox_page_over_five_thousand_discussions() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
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
    let generation = std::time::Instant::now();
    for index in 0..5000 {
        let conversation = if index % 5 == 4 {
            post_owned(
                &app,
                &DiscussionOwner::project(&projects[index % 2]),
                &format!("Project item {index}"),
            )
        } else {
            post(&app, &specs[index % 4], &format!("Item {index}"))
        };
        if index % 4 == 0 {
            run(
                &app,
                &fixture,
                &conversation,
                if index % 8 == 0 { "Failed" } else { "Running" },
            );
        }
    }
    println!("Generated 5,000 discussions in {:?}", generation.elapsed());
    let mut timings = Vec::new();
    let mut cursor = None;
    for _ in 0..3 {
        let start = std::time::Instant::now();
        let page = app
            .discussion_inbox(None, DiscussionInboxFilter::Open, cursor.as_ref())
            .unwrap();
        timings.push(start.elapsed());
        assert_eq!(page.items.len(), 50);
        cursor = page.next_cursor;
    }
    let start = std::time::Instant::now();
    let filtered = app
        .discussion_inbox(Some(&projects[0]), DiscussionInboxFilter::Open, None)
        .unwrap();
    let filtered_elapsed = start.elapsed();
    let start = std::time::Instant::now();
    let bell = app.bell(50).unwrap();
    let bell_elapsed = start.elapsed();
    let counts = &filtered.counts;
    println!(
        "Inbox pages 1-3 over 5,001 discussions: {timings:?}; project filter: {filtered_elapsed:?} ({counts:?}); bell(50): {bell_elapsed:?} (attention {})",
        bell.attention_count
    );
}

//! Follow-ups (SPEC-008 D42): batching, idempotent queueing, delivery when the discussion's turn
//! completes, holds after a stop, a failure or a restart, editing back into the draft and removal
//! with the discussion. The fixture's run stands for the discussion's turn: its lease is held so
//! recovery leaves it running, and the test records its outcome and settles as its worker would.
//! The configured executable is missing, so a delivered turn fails after capture.
use super::*;
use crate::agent::output::action_tests::{await_terminal, configure};
use crate::agent::{AgentRunStatus, RunLease};
use crate::review::test_support::ProposalFixture;
use std::time::Duration;

fn reply_draft(app: &Workbench, conversation_id: &str, text: &str) -> Draft {
    let draft = app
        .start_reply_draft(conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    app.save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap()
}

fn request(draft: &Draft, submission_id: &str, mode: FollowUpMode) -> FollowUpRequest {
    FollowUpRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: submission_id.to_owned(),
        content_digest: crate::files::digest(draft.body.as_bytes()),
        mode,
        choice: None,
    }
}

/// Records the fixture run's status as its worker would.
fn record(app: &Workbench, fixture: &ProposalFixture, status: AgentRunStatus) {
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = status;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
}

/// The fixture's run as the discussion's turn in progress; keep the lease while it runs.
fn running(app: &Workbench, fixture: &ProposalFixture) -> RunLease {
    let lease = RunLease::acquire(&fixture.root.join("state"), &fixture.run_id)
        .unwrap()
        .unwrap();
    record(app, fixture, AgentRunStatus::Running);
    lease
}

fn settle(app: &Workbench, fixture: &ProposalFixture) {
    app.settle_follow_ups(&fixture.run_id, false, &WorkerPhase::default());
}

fn follow_ups(app: &Workbench, fixture: &ProposalFixture) -> Vec<FollowUp> {
    app.list_follow_ups(&fixture.conversation_id)
        .unwrap()
        .follow_ups
}

fn queued_id(receipt: &FollowUpReceipt) -> String {
    match receipt {
        FollowUpReceipt::Queued { follow_up_id, .. } => follow_up_id.clone(),
        FollowUpReceipt::Submitted { .. } => panic!("expected a queued follow-up: {receipt:?}"),
    }
}

#[test]
fn text_with_the_same_choices_is_appended_retries_replay_and_the_draft_is_cleared() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    let first = reply_draft(&app, &fixture.conversation_id, "Check the README");
    let id = uuid::Uuid::new_v4().to_string();
    let receipt = app
        .queue_follow_up(request(&first, &id, FollowUpMode::Ask))
        .unwrap();
    assert!(matches!(
        receipt,
        FollowUpReceipt::Queued {
            appended: false,
            ..
        }
    ));
    assert_eq!(
        app.queue_follow_up(request(&first, &id, FollowUpMode::Ask))
            .unwrap(),
        receipt,
        "an identical retry replays its receipt"
    );
    let cleared = app.read_draft(&first.id).unwrap();
    assert_eq!(
        (cleared.revision, cleared.body.as_str()),
        (first.revision + 1, "")
    );

    let second = app
        .save_draft(
            &cleared.id,
            cleared.revision,
            &cleared.title,
            "and the rules",
        )
        .unwrap();
    let appended = app
        .queue_follow_up(request(
            &second,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Ask,
        ))
        .unwrap();
    assert!(matches!(
        appended,
        FollowUpReceipt::Queued { appended: true, .. }
    ));
    assert_eq!(queued_id(&appended), queued_id(&receipt));
    let listed = follow_ups(&app, &fixture);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].body, "Check the README\n\nand the rules");
    assert_eq!(listed[0].state, FollowUpState::Waiting);

    // Another mode is a follow-up of its own.
    let draft = app.read_draft(&first.id).unwrap();
    let third = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Then edit it")
        .unwrap();
    app.queue_follow_up(request(
        &third,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Agent,
    ))
    .unwrap();
    let listed = follow_ups(&app, &fixture);
    assert_eq!(
        listed
            .iter()
            .map(|f| (f.position, f.mode))
            .collect::<Vec<_>>(),
        [(1, FollowUpMode::Ask), (2, FollowUpMode::Agent)]
    );
    // A reused identity with other text is refused.
    let error = app
        .queue_follow_up(request(&third, &id, FollowUpMode::Ask))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
}

#[test]
fn a_completed_turn_delivers_the_first_follow_up_through_a_new_turn() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "Now summarize it");
    app.queue_follow_up(request(
        &draft,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Ask,
    ))
    .unwrap();
    record(&app, &fixture, AgentRunStatus::Completed);
    drop(turn);
    settle(&app, &fixture);

    assert!(follow_ups(&app, &fixture).is_empty());
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "Now summarize it");
    let runs = app.list_agent_runs(&fixture.conversation_id).unwrap();
    let delivered = &runs[0];
    assert_ne!(delivered.run_id, fixture.run_id);
    assert_eq!(
        app.agent_action(&delivered.run_id)
            .unwrap()
            .trigger_message_id,
        posted.id
    );
    await_terminal(&app, &delivered.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn a_stopped_or_failed_turn_and_a_restart_hold_waiting_follow_ups() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let turn = running(&app, &fixture);
    let queue = |text: &str| {
        let draft = reply_draft(&app, &fixture.conversation_id, text);
        queued_id(
            &app.queue_follow_up(request(
                &draft,
                &uuid::Uuid::new_v4().to_string(),
                FollowUpMode::Ask,
            ))
            .unwrap(),
        )
    };
    let held = |id: &str| {
        follow_ups(&app, &fixture)
            .into_iter()
            .find(|f| f.id == id)
            .unwrap()
            .state
    };
    let stopped = queue("After the stop");
    record(&app, &fixture, AgentRunStatus::Stopped);
    settle(&app, &fixture);
    assert_eq!(
        held(&stopped),
        FollowUpState::Held {
            reason: FollowUpHoldReason::TurnStopped,
            detail: None
        }
    );

    record(&app, &fixture, AgentRunStatus::Running);
    let failed = queue("After the failure");
    record(&app, &fixture, AgentRunStatus::Failed);
    settle(&app, &fixture);
    assert_eq!(
        held(&failed),
        FollowUpState::Held {
            reason: FollowUpHoldReason::TurnFailed,
            detail: None
        }
    );

    record(&app, &fixture, AgentRunStatus::Running);
    let waiting = queue("Across a restart");
    drop(app);
    let app = fixture.app();
    let state = app
        .list_follow_ups(&fixture.conversation_id)
        .unwrap()
        .follow_ups
        .into_iter()
        .find(|f| f.id == waiting)
        .unwrap()
        .state;
    assert_eq!(
        state,
        FollowUpState::Held {
            reason: FollowUpHoldReason::Restarted,
            detail: None
        }
    );
    drop(turn);
}

#[test]
fn edit_takes_a_follow_up_back_after_the_drafts_text_and_refuses_a_stale_version() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "Queued text");
    let id = queued_id(
        &app.queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Ask,
        ))
        .unwrap(),
    );
    let cleared = app.read_draft(&draft.id).unwrap();
    let typed = app
        .save_draft(
            &cleared.id,
            cleared.revision,
            &cleared.title,
            "Typed meanwhile",
        )
        .unwrap();
    let version = follow_ups(&app, &fixture)[0].version;
    let error = app
        .edit_follow_up(&id, version + 1, &typed.id, typed.revision)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    let error = app
        .edit_follow_up(&id, version, &typed.id, cleared.revision)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");

    let edited = app
        .edit_follow_up(&id, version, &typed.id, typed.revision)
        .unwrap();
    assert_eq!(edited.body, "Typed meanwhile\n\nQueued text");
    assert_eq!(edited.revision, typed.revision + 1);
    assert_eq!(app.read_draft(&typed.id).unwrap().body, edited.body);
    assert!(follow_ups(&app, &fixture).is_empty());
    let error = app.remove_follow_up(&id, version).unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error}");
}

#[test]
fn without_a_turn_the_text_is_submitted_now_and_deleting_the_discussion_removes_follow_ups() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let draft = reply_draft(&app, &fixture.conversation_id, "Nothing is running");
    let receipt = app
        .queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Ask,
        ))
        .unwrap();
    let FollowUpReceipt::Submitted { receipt } = receipt else {
        panic!("expected a submission: {receipt:?}");
    };
    let SubmitAction::TurnStarted { run_id } = receipt.action else {
        panic!("expected a started turn: {receipt:?}");
    };
    await_terminal(&app, &run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );

    let turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "Waits for the turn");
    app.queue_follow_up(request(
        &draft,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Ask,
    ))
    .unwrap();
    record(&app, &fixture, AgentRunStatus::Completed);
    drop(turn);
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();
    let remaining: i64 = fixture
        .database()
        .query_row("SELECT COUNT(*) FROM discussion_follow_ups", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn a_closing_workbench_delivers_nothing_and_leaves_follow_ups_for_the_next_open() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "Not after closing");
    app.queue_follow_up(request(
        &draft,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Ask,
    ))
    .unwrap();
    record(&app, &fixture, AgentRunStatus::Completed);
    drop(turn);
    app.agents.begin_closing(&app.core);
    settle(&app, &fixture);

    assert_eq!(follow_ups(&app, &fixture)[0].state, FollowUpState::Waiting);
    assert_eq!(
        app.list_agent_runs(&fixture.conversation_id).unwrap().len(),
        1,
        "no turn was started"
    );
    drop(app);
    let app = fixture.app();
    assert!(matches!(
        follow_ups(&app, &fixture)[0].state,
        FollowUpState::Held {
            reason: FollowUpHoldReason::Restarted,
            ..
        }
    ));
}

#[test]
fn dropping_the_workbench_joins_a_worker_that_is_settling_follow_ups() {
    for _ in 0..5 {
        let fixture = ProposalFixture::new();
        configure(&fixture);
        let app = fixture.app();
        let draft = reply_draft(&app, &fixture.conversation_id, "Ask once");
        let receipt = app
            .queue_follow_up(request(
                &draft,
                &uuid::Uuid::new_v4().to_string(),
                FollowUpMode::Ask,
            ))
            .unwrap();
        let FollowUpReceipt::Submitted { receipt } = receipt else {
            panic!("expected a submission: {receipt:?}");
        };
        let SubmitAction::TurnStarted { run_id } = receipt.action else {
            panic!("expected a started turn: {receipt:?}");
        };
        // The run has ended; its worker may still be settling the discussion's follow-ups.
        await_terminal(&app, &run_id);
        let core = std::sync::Arc::downgrade(&app.core);
        drop(app);
        assert!(
            core.upgrade().is_none(),
            "a worker kept the store open after its workbench was dropped"
        );
        // The fixture's drop deletes the data directory, which fails while anything holds it.
    }
}

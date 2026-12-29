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
        answer_only: mode == FollowUpMode::Ask,
        choice: None,
        steer: false,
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
fn every_message_is_a_follow_up_of_its_own_retries_replay_and_the_draft_is_cleared() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    let first = reply_draft(&app, &fixture.conversation_id, "Check the README");
    let id = uuid::Uuid::new_v4().to_string();
    let receipt = app
        .queue_follow_up(request(&first, &id, FollowUpMode::Agent))
        .unwrap();
    assert_eq!(
        app.queue_follow_up(request(&first, &id, FollowUpMode::Agent))
            .unwrap(),
        receipt,
        "an identical retry replays its receipt"
    );
    let cleared = app.read_draft(&first.id).unwrap();
    assert_eq!(
        (cleared.revision, cleared.body.as_str()),
        (first.revision + 1, "")
    );

    // The same mode and choice still make a row of their own: messages never merge.
    let second = app
        .save_draft(
            &cleared.id,
            cleared.revision,
            &cleared.title,
            "and the rules",
        )
        .unwrap();
    let own = app
        .queue_follow_up(request(
            &second,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap();
    assert_ne!(queued_id(&own), queued_id(&receipt));
    let listed = follow_ups(&app, &fixture);
    assert_eq!(
        listed
            .iter()
            .map(|follow_up| (follow_up.body.as_str(), &follow_up.state))
            .collect::<Vec<_>>(),
        [
            ("Check the README", &FollowUpState::Waiting),
            ("and the rules", &FollowUpState::Waiting)
        ]
    );

    // A reused identity with other text is refused.
    let draft = app.read_draft(&first.id).unwrap();
    let third = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Then edit it")
        .unwrap();
    let error = app
        .queue_follow_up(request(&third, &id, FollowUpMode::Agent))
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
        FollowUpMode::Agent,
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
                FollowUpMode::Agent,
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

/// A turn that failed for a reason the next turn would not repeat is followed by the first
/// follow-up, whose turn carries the unanswered message (a refused context included: that turn
/// opens a new one); a provider that is not set up holds the
/// follow-ups, since their turn would fail the same way, and so does a failure of unknown kind.
#[test]
fn a_failed_turn_delivers_the_first_follow_up_unless_the_failure_would_repeat() {
    for (kind, delivered) in [
        (crate::agent::RunFailureKind::NoOutput, true),
        (crate::agent::RunFailureKind::Transient, true),
        (crate::agent::RunFailureKind::ProviderSetup, false),
        // The follow-up's turn opens a new context in place of the refused one.
        (crate::agent::RunFailureKind::ContextRefused, true),
        (crate::agent::RunFailureKind::Other, false),
    ] {
        let fixture = ProposalFixture::new();
        configure(&fixture);
        let app = fixture.app();
        let turn = running(&app, &fixture);
        let draft = reply_draft(&app, &fixture.conversation_id, "Try it this way");
        let id = queued_id(
            &app.queue_follow_up(request(
                &draft,
                &uuid::Uuid::new_v4().to_string(),
                FollowUpMode::Agent,
            ))
            .unwrap(),
        );
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        run.status = AgentRunStatus::Failed;
        run.failure_kind = Some(kind);
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        drop(turn);
        settle(&app, &fixture);
        let remaining = follow_ups(&app, &fixture);
        if delivered {
            assert!(remaining.is_empty(), "{kind:?}: {remaining:?}");
            let runs = app.list_agent_runs(&fixture.conversation_id).unwrap();
            assert_ne!(runs[0].run_id, fixture.run_id, "{kind:?}");
            await_terminal(&app, &runs[0].run_id);
        } else {
            assert_eq!(
                remaining.into_iter().find(|f| f.id == id).unwrap().state,
                FollowUpState::Held {
                    reason: FollowUpHoldReason::TurnFailed,
                    detail: None
                },
                "{kind:?}"
            );
        }
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
    }
}

/// A chain of failures delivers only its first follow-up: the run delivered after a failure
/// records it, and its own passing failure, like one of an automatic retry, holds the rest
/// instead of turning every waiting message into a failing turn.
#[test]
fn a_chain_of_failures_delivers_only_the_first_follow_up() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let turn = running(&app, &fixture);
    for text in ["First", "Second"] {
        let draft = reply_draft(&app, &fixture.conversation_id, text);
        app.queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap();
    }
    let fail_passing = |run_id: &str| {
        let mut run = app.agent_run(run_id).unwrap();
        run.status = AgentRunStatus::Failed;
        run.failure_kind = Some(crate::agent::RunFailureKind::Transient);
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        run
    };
    let failed = fail_passing(&fixture.run_id);
    drop(turn);
    assert_eq!(
        hold_reason(&app.writer().unwrap().store.connection, &failed, false).unwrap(),
        None
    );
    settle(&app, &fixture);
    assert_eq!(follow_ups(&app, &fixture).len(), 1);
    let delivered = app.list_agent_runs(&fixture.conversation_id).unwrap()[0]
        .run_id
        .clone();
    assert_ne!(delivered, fixture.run_id);
    await_terminal(&app, &delivered);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    // Its snapshot keeps the failed run it followed across a save.
    let delivered = fail_passing(&delivered);
    assert_eq!(
        hold_reason(&app.writer().unwrap().store.connection, &delivered, false).unwrap(),
        Some(FollowUpHoldReason::TurnFailed)
    );
    assert!(matches!(
        follow_ups(&app, &fixture)[0].state,
        FollowUpState::Held { .. }
    ));

    let state = app.writer().unwrap();
    state
        .store
        .connection
        .execute(
            &format!(
                "UPDATE agent_runs SET snapshot=json_set(snapshot,'{}',?2) WHERE id=?1",
                crate::agent::retries::AUTOMATIC_RETRY_KEY
            ),
            params![fixture.run_id, "an earlier run"],
        )
        .unwrap();
    assert_eq!(
        hold_reason(&state.store.connection, &failed, false).unwrap(),
        Some(FollowUpHoldReason::TurnFailed)
    );
}

/// The settlement that holds the waiting follow-ups, or finds nothing to deliver, releases the
/// ended worker in the same writer section that decided it: a follow-up queued right after then
/// finds no turn and is submitted, instead of waiting for a worker that will deliver nothing.
#[test]
fn a_settlement_that_delivers_nothing_releases_the_worker_under_the_writer() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "After the stop");
    app.queue_follow_up(request(
        &draft,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Agent,
    ))
    .unwrap();
    record(&app, &fixture, AgentRunStatus::Stopped);
    let phase = WorkerPhase::default();
    app.deliver_or_hold(&fixture.run_id, true, &phase).unwrap();
    assert!(matches!(
        follow_ups(&app, &fixture)[0].state,
        FollowUpState::Held { .. }
    ));
    assert!(!phase.awaits_settlement(), "holding releases the worker");

    record(&app, &fixture, AgentRunStatus::Running);
    record(&app, &fixture, AgentRunStatus::Completed);
    let phase = WorkerPhase::default();
    app.deliver_or_hold(&fixture.run_id, false, &phase).unwrap();
    assert!(
        !phase.awaits_settlement(),
        "finding nothing to deliver releases the worker"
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
            FollowUpMode::Agent,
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
            FollowUpMode::Agent,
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
        FollowUpMode::Agent,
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
        FollowUpMode::Agent,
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
                FollowUpMode::Agent,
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

/// The fixture's run as the discussion's turn in progress whose session takes messages (its
/// live turn is registered and its context records what it was sent); keep the lease while it
/// runs.
fn steerable(app: &Workbench, fixture: &ProposalFixture) -> RunLease {
    let lease = running(app, fixture);
    let run = app.agent_run(&fixture.run_id).unwrap();
    let state = app.writer().unwrap();
    state
        .store
        .connection
        .execute(
            "INSERT OR IGNORE INTO agent_continuity(context_id) VALUES(?1)",
            [&run.context_id],
        )
        .unwrap();
    steering::register(&state.store.connection, &run, "thread", "turn").unwrap();
    lease
}

fn queue(app: &Workbench, fixture: &ProposalFixture, text: &str, mode: FollowUpMode) -> String {
    let draft = reply_draft(app, &fixture.conversation_id, text);
    queued_id(
        &app.queue_follow_up(request(&draft, &uuid::Uuid::new_v4().to_string(), mode))
            .unwrap(),
    )
}

fn listed(app: &Workbench, fixture: &ProposalFixture, id: &str) -> Option<FollowUp> {
    follow_ups(app, fixture).into_iter().find(|f| f.id == id)
}

/// Steer now on `id` at its listed version; the steering request's identity.
fn steer(app: &Workbench, fixture: &ProposalFixture, id: &str) -> String {
    let version = listed(app, fixture, id).unwrap().version;
    let delivery = app.send_follow_up_now(id, version).unwrap();
    assert_eq!(
        delivery.action,
        SubmitAction::Steered {
            run_id: fixture.run_id.clone()
        }
    );
    assert_eq!(
        delivery.message_id, id,
        "the row's id becomes the message's"
    );
    delivery.submission_id
}

/// The run worker's side: claims the next request and records `status` for it.
fn deliver(
    app: &Workbench,
    fixture: &ProposalFixture,
    status: crate::agent::AgentSteeringStatus,
    detail: Option<&str>,
) {
    let claimed = steering::claim(&app.writer().unwrap().store.connection, &fixture.run_id)
        .unwrap()
        .unwrap();
    steering::settle(
        &app.core,
        &fixture.run_id,
        &claimed.receipt.request_id,
        status,
        detail,
    )
    .unwrap();
}

/// SCN-327: Steer now on one of two rows sends only that row; it shows as sending, cannot be
/// changed or sent again, and is posted with its id only on delivery evidence. The other row
/// stays waiting.
#[test]
fn scn_327_steer_now_sends_only_that_row_and_posts_it_on_evidence() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let first = queue(&app, &fixture, "Look at the tests too", FollowUpMode::Agent);
    let before = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    steer(&app, &fixture, &first);
    // A row being sent takes no more text: the next message is a row of its own.
    let second = queue(&app, &fixture, "Then edit it", FollowUpMode::Agent);

    let sending = listed(&app, &fixture, &first).unwrap();
    assert_eq!(sending.state, FollowUpState::Sending);
    assert_eq!(
        listed(&app, &fixture, &second).unwrap().state,
        FollowUpState::Waiting
    );
    assert_eq!(
        app.latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap()
            .id,
        before.id,
        "nothing is posted before the agent takes it"
    );
    for error in [
        app.remove_follow_up(&first, sending.version).unwrap_err(),
        app.send_follow_up_now(&first, sending.version).unwrap_err(),
    ] {
        assert_eq!(error.to_string(), steering::sending_refusal().to_string());
    }
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let error = app
        .edit_follow_up(&first, sending.version, &draft.id, draft.revision)
        .unwrap_err();
    assert_eq!(error.to_string(), steering::sending_refusal().to_string());

    deliver(
        &app,
        &fixture,
        crate::agent::AgentSteeringStatus::Delivered,
        None,
    );
    assert!(listed(&app, &fixture, &first).is_none());
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (posted.id.as_str(), posted.body.as_str()),
        (first.as_str(), "Look at the tests too")
    );
    assert_eq!(
        listed(&app, &fixture, &second).unwrap().state,
        FollowUpState::Waiting
    );
}

/// A steering request the agent did not take (a confirmed cancel) makes its row waiting again,
/// at a new version, and it can be sent again.
#[test]
fn a_rejected_steering_request_returns_its_row_to_the_list() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let id = queue(&app, &fixture, "Also check the rules", FollowUpMode::Agent);
    let queued_version = listed(&app, &fixture, &id).unwrap().version;
    steer(&app, &fixture, &id);
    deliver(
        &app,
        &fixture,
        crate::agent::AgentSteeringStatus::Rejected,
        Some(steering::RETURNED),
    );
    let returned = listed(&app, &fixture, &id).unwrap();
    assert_eq!(returned.state, FollowUpState::Waiting);
    assert!(returned.version > queued_version);
    steer(&app, &fixture, &id);
}

/// A composer steer is a follow-up row of its own, handed to the running turn in the same
/// transaction under the submission identity: it shows as sending and is never appended to a
/// waiting row. A confirmed cancel returns it to the list, waiting, so the turn's end delivers it
/// as the next turn; nothing was posted meanwhile.
#[test]
fn a_composer_steer_is_a_row_that_waits_again_when_the_turn_does_not_take_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let waiting = queue(&app, &fixture, "Waits for the turn", FollowUpMode::Agent);
    let before = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let draft = reply_draft(&app, &fixture.conversation_id, "Steer this in");
    let submission_id = uuid::Uuid::new_v4().to_string();
    let mut steer = request(&draft, &submission_id, FollowUpMode::Agent);
    steer.steer = true;
    let id = queued_id(&app.queue_follow_up(steer.clone()).unwrap());
    assert_ne!(id, waiting, "a steer is never appended");
    assert_eq!(
        app.queue_follow_up(steer).unwrap(),
        app.queue_follow_up(FollowUpRequest {
            steer: true,
            ..request(&draft, &submission_id, FollowUpMode::Agent)
        })
        .unwrap(),
        "a retry replays the receipt"
    );
    assert_eq!(
        listed(&app, &fixture, &id).unwrap().state,
        FollowUpState::Sending
    );
    assert_eq!(
        app.agent_steering(&submission_id)
            .unwrap()
            .unwrap()
            .message_id,
        id
    );
    deliver(
        &app,
        &fixture,
        crate::agent::AgentSteeringStatus::Rejected,
        Some(steering::RETURNED),
    );
    assert_eq!(
        listed(&app, &fixture, &id).unwrap().state,
        FollowUpState::Waiting
    );
    assert_eq!(
        app.latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap()
            .id,
        before.id,
        "nothing is posted until the agent takes it"
    );
}

/// SCN-329: a row Steer now handed over that was never sent when the turn completed starts the
/// next turn, as any waiting row does.
#[test]
fn scn_329_a_row_not_sent_before_the_turn_ended_starts_the_next_turn() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let turn = steerable(&app, &fixture);
    let id = queue(&app, &fixture, "Now summarize it", FollowUpMode::Agent);
    let request = steer(&app, &fixture, &id);
    record(&app, &fixture, AgentRunStatus::Completed);
    assert_eq!(
        app.agent_steering(&request).unwrap().unwrap().status,
        crate::agent::AgentSteeringStatus::Rejected
    );
    drop(turn);
    settle(&app, &fixture);

    assert!(follow_ups(&app, &fixture).is_empty());
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "Now summarize it");
    let delivered = &app.list_agent_runs(&fixture.conversation_id).unwrap()[0];
    assert_ne!(delivered.run_id, fixture.run_id);
    await_terminal(&app, &delivered.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// A row being sent when its turn is stopped is held with the unconfirmed delivery and never
/// sent again; a waiting row is held as stopped.
#[test]
fn a_stopped_turn_holds_the_row_it_was_sending_without_resending_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let sending = queue(&app, &fixture, "Sent while stopping", FollowUpMode::Agent);
    let request = steer(&app, &fixture, &sending);
    let waiting = queue(&app, &fixture, "Waits", FollowUpMode::Agent);
    let state = app.writer().unwrap();
    steering::claim(&state.store.connection, &fixture.run_id)
        .unwrap()
        .unwrap();
    drop(state);
    record(&app, &fixture, AgentRunStatus::Stopped);
    settle(&app, &fixture);
    assert_eq!(
        listed(&app, &fixture, &sending).unwrap().state,
        FollowUpState::Held {
            reason: FollowUpHoldReason::DeliveryRefused,
            detail: Some(steering::ENDED_UNCONFIRMED.into()),
        }
    );
    assert_eq!(
        listed(&app, &fixture, &waiting).unwrap().state,
        FollowUpState::Held {
            reason: FollowUpHoldReason::TurnStopped,
            detail: None,
        }
    );
    assert_eq!(
        app.agent_steering(&request).unwrap().unwrap().status,
        crate::agent::AgentSteeringStatus::Uncertain
    );
}

/// SCN-328 (core): a session that takes no messages lists the reason Steer now is disabled and
/// refuses it with that reason; the row stays waiting for the next turn.
#[test]
fn scn_328_a_session_without_message_delivery_lists_why_steer_now_is_disabled() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    let id = queue(&app, &fixture, "After this turn", FollowUpMode::Agent);
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.requested_model.provider = crate::agent::ProviderKind::ClaudeCode;
    {
        let state = app.writer().unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
        assert!(
            steering::record_session(&state.store.connection, &run, &[], "session", &run.run_id)
                .unwrap()
        );
    }
    let reason = crate::agent::ProviderKind::ClaudeCode.steering_unavailable_reason();
    let list = app.list_follow_ups(&fixture.conversation_id).unwrap();
    assert_eq!(list.steer_unavailable.as_deref(), Some(reason.as_str()));
    let version = listed(&app, &fixture, &id).unwrap().version;
    let error = app.send_follow_up_now(&id, version).unwrap_err();
    assert_eq!(
        error.to_string(),
        WorkbenchError::Conflict(reason).to_string()
    );
    let kept = listed(&app, &fixture, &id).unwrap();
    assert_eq!(
        (kept.state, kept.version),
        (FollowUpState::Waiting, version)
    );
}

/// SCN-333 (D22): in One session the worker's run of the discussion's own job is the
/// discussion's turn: a message waits for it as a follow-up and the composer names it.
#[test]
fn scn_333_the_workers_run_of_the_discussions_job_is_its_turn() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    fixture
        .database()
        .execute(
            "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest)
             VALUES(?1,?2,?3,'SingleWorker',1,1,'{}','digest')",
            rusqlite::params![
                fixture.run_id,
                fixture.specification_id,
                fixture.conversation_id
            ],
        )
        .unwrap();
    assert_eq!(
        crate::agent::personal_run_ids(&app.core.reads().unwrap(), &fixture.conversation_id)
            .unwrap()
            .0,
        None,
        "the worker's run is not a personal run"
    );
    assert_eq!(
        app.composer_state(&fixture.conversation_id)
            .unwrap()
            .turn_run_id
            .as_deref(),
        Some(fixture.run_id.as_str())
    );
    let id = queue(
        &app,
        &fixture,
        "While the worker edits",
        FollowUpMode::Agent,
    );
    assert_eq!(
        listed(&app, &fixture, &id).unwrap().state,
        FollowUpState::Waiting
    );
}

fn attach(app: &Workbench, draft: Draft, name: &str, bytes: &[u8]) -> Draft {
    app.add_draft_attachment(&draft.id, draft.revision, name, bytes)
        .unwrap()
}

fn names(attachments: &[crate::attachments::Attachment]) -> Vec<&str> {
    attachments.iter().map(|item| item.name.as_str()).collect()
}

/// A follow-up keeps its draft's attachments as a row of its own; Edit takes them back into the
/// draft, and delivery posts them with the message.
#[test]
fn follow_ups_carry_attachments_to_the_message_they_post() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let turn = running(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "First");
    let draft = attach(&app, draft, "one.txt", b"one");
    let first = queued_id(
        &app.queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap(),
    );
    let cleared = app.read_draft(&draft.id).unwrap();
    assert!(cleared.attachments.is_empty());
    let second = app
        .save_draft(&cleared.id, cleared.revision, &cleared.title, "Second")
        .unwrap();
    let second = attach(&app, second, "two.txt", b"two");
    let own = queued_id(
        &app.queue_follow_up(request(
            &second,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap(),
    );
    assert_ne!(own, first, "every message is a row of its own");
    let listed = follow_ups(&app, &fixture);
    assert_eq!(names(&listed[0].attachments), ["one.txt"]);
    assert_eq!(names(&listed[1].attachments), ["two.txt"]);
    let cleared = app.read_draft(&draft.id).unwrap();
    let edited = app
        .edit_follow_up(&own, listed[1].version, &cleared.id, cleared.revision)
        .unwrap();
    assert_eq!(edited.body, "Second");
    assert_eq!(edited.attachments, listed[1].attachments);
    assert_eq!(follow_ups(&app, &fixture).len(), 1);

    record(&app, &fixture, AgentRunStatus::Completed);
    drop(turn);
    settle(&app, &fixture);
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "First");
    assert_eq!(names(&posted.attachments), ["one.txt"]);
    let runs = app.list_agent_runs(&fixture.conversation_id).unwrap();
    await_terminal(&app, &runs[0].run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// Both list and composer steering retain attachments through claim and confirmed posting.
#[test]
fn steer_now_delivers_a_message_with_attachments() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let draft = reply_draft(&app, &fixture.conversation_id, "With a file");
    let draft = attach(&app, draft, "file.txt", b"file");
    let id = queued_id(
        &app.queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap(),
    );
    let version = listed(&app, &fixture, &id).unwrap().version;
    app.send_follow_up_now(&id, version).unwrap();
    let kept = listed(&app, &fixture, &id).unwrap();
    assert_eq!(kept.state, FollowUpState::Sending);
    let claimed = steering::claim(&app.writer().unwrap().store.connection, &fixture.run_id)
        .unwrap()
        .unwrap();
    assert_eq!(claimed.attachments, draft.attachments);
    steering::settle(
        &app.core,
        &fixture.run_id,
        &claimed.receipt.request_id,
        crate::agent::AgentSteeringStatus::Delivered,
        None,
    )
    .unwrap();
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.id, id);
    assert_eq!(posted.attachments, draft.attachments);

    let cleared = app.read_draft(&draft.id).unwrap();
    let typed = app
        .save_draft(&cleared.id, cleared.revision, &cleared.title, "Steer this")
        .unwrap();
    let typed = attach(&app, typed, "more.txt", b"more");
    let mut steer = request(
        &typed,
        &uuid::Uuid::new_v4().to_string(),
        FollowUpMode::Agent,
    );
    steer.steer = true;
    app.queue_follow_up(steer).unwrap();
    assert!(app.read_draft(&typed.id).unwrap().attachments.is_empty());
    deliver(
        &app,
        &fixture,
        crate::agent::AgentSteeringStatus::Delivered,
        None,
    );
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "Steer this");
    assert_eq!(posted.attachments, typed.attachments);
    assert!(follow_ups(&app, &fixture).is_empty());
}

/// SPEC-033 REQ-251.6: a queued follow-up keeps its draft's excerpt replies (its text may be
/// blank); Edit takes them back into the draft; Steer now states them as quotes before the text
/// and delivery posts the message with them.
#[test]
fn follow_ups_carry_excerpt_replies_through_edit_and_steering() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let source = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .add_draft_excerpt_reply(
            &draft.id,
            draft.revision,
            &source,
            "exact changes",
            "Which?",
        )
        .unwrap();
    let id = queued_id(
        &app.queue_follow_up(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap(),
    );
    let queued = listed(&app, &fixture, &id).unwrap();
    assert_eq!(queued.body, "");
    assert_eq!(queued.excerpt_replies, draft.excerpt_replies);
    let cleared = app.read_draft(&draft.id).unwrap();
    assert!(cleared.excerpt_replies.is_empty(), "the draft starts empty");

    let edited = app
        .edit_follow_up(&id, queued.version, &cleared.id, cleared.revision)
        .unwrap();
    assert_eq!(edited.excerpt_replies, draft.excerpt_replies);
    let typed = app
        .save_draft(&edited.id, edited.revision, &edited.title, "Steer this")
        .unwrap();
    let id = queue_draft(&app, &typed);
    steer(&app, &fixture, &id);
    let claimed = steering::claim(&app.writer().unwrap().store.connection, &fixture.run_id)
        .unwrap()
        .unwrap();
    assert!(
        claimed
            .body
            .contains("> exact changes\n\nWhich?\n\nSteer this"),
        "{}",
        claimed.body
    );
    steering::settle(
        &app.core,
        &fixture.run_id,
        &claimed.receipt.request_id,
        crate::agent::AgentSteeringStatus::Delivered,
        None,
    )
    .unwrap();
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (posted.id.as_str(), posted.body.as_str()),
        (id.as_str(), "Steer this")
    );
    assert_eq!(posted.excerpt_replies, draft.excerpt_replies);
}

/// A steered message names the second agent as the author of what it quotes from it, as a turn's
/// request does.
#[test]
fn a_steer_names_the_second_agent_it_quotes() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let _turn = steerable(&app, &fixture);
    let source = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE messages SET actor='codex:m',companion_id='second' WHERE id=?1",
            [&source],
        )
        .unwrap();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .add_draft_excerpt_reply(&draft.id, draft.revision, &source, "exact changes", "Why?")
        .unwrap();
    let id = queue_draft(&app, &draft);
    steer(&app, &fixture, &id);
    let claimed = steering::claim(&app.writer().unwrap().store.connection, &fixture.run_id)
        .unwrap()
        .unwrap();
    assert!(
        claimed.body.contains(&format!(
            "Replying to an excerpt of {}:\n> exact changes\n\nWhy?",
            crate::agent::companion::name("codex:m")
        )),
        "{}",
        claimed.body
    );
}

fn queue_draft(app: &Workbench, draft: &Draft) -> String {
    queued_id(
        &app.queue_follow_up(request(
            draft,
            &uuid::Uuid::new_v4().to_string(),
            FollowUpMode::Agent,
        ))
        .unwrap(),
    )
}

/// One follow-up read on its own has its place in the list, as the list shows it.
#[test]
fn one_follow_up_is_read_with_its_place_in_the_list() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let _turn = running(&app, &fixture);
    let ids: Vec<String> = ["First", "Second", "Third"]
        .into_iter()
        .map(|text| queue(&app, &fixture, text, FollowUpMode::Agent))
        .collect();
    let reads = app.core.reads().unwrap();
    for (position, id) in (1..).zip(&ids) {
        assert_eq!(load_one(&reads, id).unwrap().position, position, "{id}");
    }
}

//! One session keeps admission order and origin attribution across discussions and mode changes.
use super::tests::{
    claim, ended, enqueue, new_conversation, restart_in_mode, unpause_without_dispatch,
};
use super::*;
use crate::review::test_support::ProposalFixture;

fn ask(app: &Workbench, chat: &str) -> AgentRun {
    let draft = app
        .start_reply_draft(chat, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Queued question")
        .unwrap();
    let receipt = app
        .submit_and_act(crate::agent::SubmitRequest {
            draft_id: draft.id,
            draft_revision: draft.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: crate::files::digest(draft.body.as_bytes()),
            to: crate::conversations::ComposerRecipient::OwnAgent,
            answer_only: true,
            choice: None,
            refinement_id: None,
        })
        .unwrap();
    let crate::agent::SubmitAction::Queued { job_id, .. } = receipt.action else {
        panic!("Ask did not join One session");
    };
    app.agent_run(&job_id).unwrap()
}

#[test]
fn one_session_orders_asks_and_edits_without_coalescing_and_routes_answers() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Question in another discussion",
    );
    let second = ask(&app, &other);
    let third = ask(&app, &other);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(
        activity
            .jobs
            .iter()
            .map(|j| j.job_id.as_str())
            .collect::<Vec<_>>(),
        [&first.run_id, &second.run_id, &third.run_id]
    );
    assert!(
        activity
            .jobs
            .iter()
            .all(|j| j.state == EditingJobState::Queued)
    );
    assert_eq!(
        app.agent_action(&second.run_id).unwrap().intent,
        AgentActionIntent::Answer
    );
    let state = app.writer().unwrap();
    let input = persistence::admission(&state.store.connection, &first.run_id).unwrap();
    let context = worker_context(&state, &first.run_id, &input.configuration).unwrap();
    let input = persistence::admission(&state.store.connection, &second.run_id).unwrap();
    assert_eq!(
        worker_context(&state, &second.run_id, &input.configuration).unwrap(),
        context
    );
    drop(state);
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(matches!(
        claim(&app, &fixture.specification_id),
        dispatch::HeadClaim::Dispatch(_)
    ));
    ended(&app, &first, "Running", AgentRunStatus::Completed);
    let dispatch::HeadClaim::Dispatch(claimed) = claim(&app, &fixture.specification_id) else {
        panic!("Ask was not next");
    };
    assert_eq!(claimed.0.job_id, second.run_id);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(
        activity
            .jobs
            .iter()
            .find(|j| j.job_id == third.run_id)
            .unwrap()
            .session_position,
        Some(1)
    );
    let captured_input = serde_json::to_value(&claimed.1).unwrap();
    assert!(
        !captured_input["manifest"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["id"]
                == app.agent_action(&third.run_id).unwrap().trigger_message_id)
    );
    let capture = capture::build(
        &fixture.root.join("state"),
        &second.run_id,
        claimed.1,
        None,
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap();
    let mut run = second.clone();
    run.capture = AgentCaptureState::Ready {
        digest: capture.digest.clone(),
    };
    run.status = AgentRunStatus::Running;
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                params![run.run_id, capture.manifest, capture.digest],
            )
            .unwrap();
        persistence::save(&state.store.connection, &run).unwrap();
    }
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(
        activity
            .jobs
            .iter()
            .find(|j| j.job_id == third.run_id)
            .unwrap()
            .session_position,
        Some(2)
    );
    let before = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .len();
    let result =
        crate::agent::output::FinalOutput::parse("Only for the asking discussion").unwrap();
    crate::agent::output::commit(&app.core, &run, &result).unwrap();
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        before
    );
    assert!(
        app.list_messages(&other, 0)
            .unwrap()
            .iter()
            .any(|message| message.body == "Only for the asking discussion")
    );
}

#[test]
fn one_session_removal_stops_at_claim_and_stop_keeps_the_queue() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let first = ask(&app, &fixture.conversation_id);
    let other = new_conversation(&app, &fixture.specification_id, "Next");
    let removed = ask(&app, &other);
    let retained = enqueue(&app, &other, None);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let job = activity
        .jobs
        .iter()
        .find(|j| j.job_id == removed.run_id)
        .unwrap();
    app.cancel_queued_edit(&job.job_id, job.version).unwrap();
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(matches!(
        claim(&app, &fixture.specification_id),
        dispatch::HeadClaim::Dispatch(_)
    ));
    let job = app
        .editing_activity(&fixture.specification_id)
        .unwrap()
        .jobs
        .into_iter()
        .find(|j| j.job_id == first.run_id)
        .unwrap();
    assert!(app.cancel_queued_edit(&job.job_id, job.version).is_err());
    ended(&app, &first, "Running", AgentRunStatus::Stopped);
    let dispatch::HeadClaim::Dispatch(next) = claim(&app, &fixture.specification_id) else {
        panic!("queue was lost after Stop");
    };
    assert_eq!(next.0.job_id, retained.run_id);
}

#[test]
fn one_session_switch_retains_queued_requests_and_waits_for_running_request() {
    for mode in [
        EditingMode::SequentialSessions,
        EditingMode::ParallelSessions,
    ] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
        let first = ask(&app, &fixture.conversation_id);
        let other = new_conversation(&app, &fixture.specification_id, "Next");
        let next = ask(&app, &other);
        unpause_without_dispatch(&app, &fixture.specification_id);
        assert!(matches!(
            claim(&app, &fixture.specification_id),
            dispatch::HeadClaim::Dispatch(_)
        ));
        ended(&app, &first, "Running", AgentRunStatus::Running);
        let activity = app.editing_activity(&fixture.specification_id).unwrap();
        let pending = app
            .select_editing_mode(&fixture.specification_id, mode, activity.revision)
            .unwrap();
        assert!(pending.mode_change_pending);
        assert_eq!(pending.effective_mode, EditingMode::SingleWorker);
        ended(&app, &first, "Running", AgentRunStatus::Completed);
        let dispatch::HeadClaim::Dispatch(claimed) = claim(&app, &fixture.specification_id) else {
            panic!("retained request not dispatched under {mode:?}");
        };
        assert_eq!(claimed.0.job_id, next.run_id);
        assert_eq!(claimed.0.mode, mode);
        assert_eq!(
            claimed.1.identity().action.intent,
            AgentActionIntent::Answer
        );
    }
}

#[test]
fn one_session_entering_with_queued_work_and_fresh_action_at_dispatch() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let switched = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SingleWorker,
            activity.revision,
        )
        .unwrap();
    assert!(!switched.mode_change_pending);
    assert_eq!(switched.jobs[0].job_id, first.run_id);
    assert_eq!(switched.jobs[0].mode, EditingMode::SingleWorker);
    let second = ask(&app, &fixture.conversation_id);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.next_worker_context(&fixture.specification_id, activity.revision, false)
        .unwrap();
    unpause_without_dispatch(&app, &fixture.specification_id);
    let dispatch::HeadClaim::Dispatch(first_claim) = claim(&app, &fixture.specification_id) else {
        panic!("first request not dispatched");
    };
    assert!(first_claim.1.fresh_worker_context());
    assert_eq!(
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .next_context_action,
        None
    );
    ended(&app, &first, "Running", AgentRunStatus::Stopped);
    let dispatch::HeadClaim::Dispatch(second_claim) = claim(&app, &fixture.specification_id) else {
        panic!("second request not dispatched");
    };
    assert_eq!(second_claim.0.job_id, second.run_id);
    assert!(!second_claim.1.fresh_worker_context());
}

/// A person's new message continues a queue that a failed request paused, skipping the failed
/// request as Resume does; a pause the person chose and another discussion's open question keep
/// the queue paused.
#[test]
fn a_new_message_continues_a_queue_paused_by_a_failure() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let failed = enqueue(&app, &fixture.conversation_id, None);
    ended(&app, &failed, "Failed", AgentRunStatus::Failed);
    let other = new_conversation(&app, &fixture.specification_id, "Another discussion");
    // Paused by the person: a new message waits.
    ask(&app, &other);
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(view.paused);
    assert_eq!(view.pause_reason, Some(QueuePauseReason::User));
    // Paused by the failure: a new message continues the queue without the failed request.
    pause_queue(
        &app.writer().unwrap().store.connection,
        &fixture.specification_id,
        QueuePauseReason::RequestFailed,
    )
    .unwrap();
    ask(&app, &other);
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!view.paused);
    assert_eq!(
        view.jobs
            .iter()
            .find(|job| job.job_id == failed.run_id)
            .unwrap()
            .state,
        EditingJobState::Skipped
    );
}

#[test]
fn another_discussions_question_keeps_the_queue_paused() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let asking = enqueue(&app, &fixture.conversation_id, None);
    ended(
        &app,
        &asking,
        "NeedsClarification",
        AgentRunStatus::Completed,
    );
    pause_queue(
        &app.writer().unwrap().store.connection,
        &fixture.specification_id,
        QueuePauseReason::NeedsClarification,
    )
    .unwrap();
    let other = new_conversation(&app, &fixture.specification_id, "Another discussion");
    ask(&app, &other);
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(view.paused);
    assert_eq!(
        view.pause_reason,
        Some(QueuePauseReason::NeedsClarification)
    );
}

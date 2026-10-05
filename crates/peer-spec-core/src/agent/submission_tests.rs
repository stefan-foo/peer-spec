//! `submit_and_act` identities, refusals and editing-mode routing (SCN-164, SCN-205, SCN-206,
//! SCN-245, SCN-249). The configured executable is deliberately missing: started turns fail
//! after capture without a model, which these checks do not depend on.
use super::*;
use crate::agent::output::action_tests::{await_terminal, configure};
use crate::agent::scheduling::{EditingJobState, EditingMode};
use crate::agent::{AgentRunStatus, persistence};
use crate::review::test_support::ProposalFixture;
use std::time::Duration;

fn chat_draft(app: &Workbench, specification_id: &str, text: &str) -> crate::conversations::Draft {
    let draft = app
        .start_chat_draft(specification_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    app.save_draft(&draft.id, draft.revision, "Discussion", text)
        .unwrap()
}

fn reply_draft(app: &Workbench, conversation_id: &str, text: &str) -> crate::conversations::Draft {
    let draft = app
        .start_reply_draft(conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    app.save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap()
}

fn request(
    draft: &crate::conversations::Draft,
    submission_id: &str,
    mode: SubmitMode,
) -> SubmitRequest {
    SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: submission_id.to_owned(),
        content_digest: crate::files::digest(draft.body.as_bytes()),
        mode,
        target_run: None,
        choice: None,
        refinement_id: None,
    }
}

fn select_mode(app: &Workbench, specification_id: &str, mode: EditingMode) {
    let activity = app.editing_activity(specification_id).unwrap();
    let activity = app
        .select_editing_mode(specification_id, mode, activity.revision)
        .unwrap();
    assert_eq!(app.writer().unwrap().store.connection.execute(
        "UPDATE editing_specs SET paused=1,reason='Test requires manual intervention',revision=revision+1 WHERE specification_id=?1 AND revision=?2",
        rusqlite::params![specification_id, activity.revision],
    ).unwrap(), 1);
}

#[test]
fn identical_retries_replay_and_reused_identities_with_other_content_are_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let draft = reply_draft(&app, &fixture.conversation_id, "Posted exactly once");
    let id = uuid::Uuid::new_v4().to_string();
    let first = app
        .submit_and_act(request(&draft, &id, SubmitMode::Post))
        .unwrap();
    assert_eq!(first.action, SubmitAction::None);
    let messages = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .len();
    assert_eq!(
        app.submit_and_act(request(&draft, &id, SubmitMode::Post))
            .unwrap(),
        first
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        messages,
        "a replay posts nothing"
    );
    // SCN-205: the interface retries the same identity with edited text.
    let edited = app.read_draft(&draft.id).unwrap();
    let edited = app
        .save_draft(
            &edited.id,
            edited.revision,
            &edited.title,
            "Edited after uncertainty",
        )
        .unwrap();
    let error = app
        .submit_and_act(request(&edited, &id, SubmitMode::Post))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::InvalidInput(_)), "{error}");
    assert_eq!(app.submission_receipt(&id).unwrap(), Some(first));
    assert_eq!(
        app.submission_receipt(&uuid::Uuid::new_v4().to_string())
            .unwrap(),
        None,
        "an unknown identity posted nothing"
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        messages
    );
}

#[test]
fn a_stale_draft_revision_is_refused_and_the_current_text_is_posted_once() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let old = reply_draft(&app, &fixture.conversation_id, "Old text");
    let current = app
        .save_draft(&old.id, old.revision, &old.title, "Current text")
        .unwrap();
    let error = app
        .submit_and_act(request(
            &old,
            &uuid::Uuid::new_v4().to_string(),
            SubmitMode::Post,
        ))
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error}");
    let before = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .len();
    let receipt = app
        .submit_and_act(request(
            &current,
            &uuid::Uuid::new_v4().to_string(),
            SubmitMode::Post,
        ))
        .unwrap();
    let messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
    assert_eq!(messages.len(), before + 1);
    let posted = messages
        .iter()
        .find(|message| message.id == receipt.message_id)
        .unwrap();
    assert_eq!(posted.body, "Current text");
}

#[test]
fn ask_starts_a_turn_whose_identity_is_the_submission() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let draft = chat_draft(&app, &fixture.specification_id, "Explain the rules file");
    let id = uuid::Uuid::new_v4().to_string();
    let receipt = app
        .submit_and_act(request(&draft, &id, SubmitMode::Ask))
        .unwrap();
    assert_eq!(
        receipt.action,
        SubmitAction::TurnStarted { run_id: id.clone() }
    );
    let action = app.agent_action(&id).unwrap();
    assert_eq!(action.trigger_message_id, receipt.message_id);
    assert_eq!(action.intent, AgentActionIntent::Answer);
    await_terminal(&app, &id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn an_ended_steering_target_starts_a_new_turn_only_when_allowed() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    // The fixture's run is Completed: its turn has ended.
    let draft = reply_draft(&app, &fixture.conversation_id, "Also check the README");
    let before = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .len();
    let mut refused = request(
        &draft,
        &uuid::Uuid::new_v4().to_string(),
        SubmitMode::Steer {
            allow_new_turn: false,
        },
    );
    refused.target_run = Some(fixture.run_id.clone());
    let error = app.submit_and_act(refused).unwrap_err();
    assert!(
        matches!(error, WorkbenchError::SteeringTargetEnded(_)),
        "{error}"
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        before
    );
    let kept = app.read_draft(&draft.id).unwrap();
    assert_eq!(
        (kept.revision, kept.body.as_str()),
        (draft.revision, "Also check the README"),
        "the draft is kept"
    );

    let id = uuid::Uuid::new_v4().to_string();
    let mut allowed = request(
        &draft,
        &id,
        SubmitMode::Steer {
            allow_new_turn: true,
        },
    );
    allowed.target_run = Some(fixture.run_id.clone());
    let receipt = app.submit_and_act(allowed).unwrap();
    assert_eq!(
        receipt.action,
        SubmitAction::StartedNewTurn {
            run_id: id.clone(),
            reason: TurnStartReason::SteeringTargetEnded,
        }
    );
    await_terminal(&app, &id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn sequential_submissions_are_queued_and_a_later_one_replaces_the_waiting_job() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    select_mode(
        &app,
        &fixture.specification_id,
        EditingMode::SequentialSessions,
    );
    let other = chat_draft(&app, &fixture.specification_id, "An earlier edit elsewhere");
    let earlier = app
        .submit_and_act(request(
            &other,
            &uuid::Uuid::new_v4().to_string(),
            SubmitMode::Agent,
        ))
        .unwrap();
    assert!(matches!(
        earlier.action,
        SubmitAction::Queued { position: 1, .. }
    ));

    let first = reply_draft(&app, &fixture.conversation_id, "Edit the heading");
    let first_id = uuid::Uuid::new_v4().to_string();
    let queued = app
        .submit_and_act(request(&first, &first_id, SubmitMode::Agent))
        .unwrap();
    assert_eq!(
        queued.action,
        SubmitAction::Queued {
            job_id: first_id.clone(),
            position: 2,
        }
    );
    let second = reply_draft(
        &app,
        &fixture.conversation_id,
        "Edit the heading and the rules",
    );
    let second_id = uuid::Uuid::new_v4().to_string();
    let replaced = app
        .submit_and_act(request(&second, &second_id, SubmitMode::Agent))
        .unwrap();
    assert_eq!(
        replaced.action,
        SubmitAction::ReplacedQueued {
            job_id: second_id.clone(),
            position: 2,
        }
    );
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let state = |id: &str| activity.jobs.iter().find(|j| j.job_id == id).unwrap().state;
    assert_eq!(state(&first_id), EditingJobState::Skipped);
    assert_eq!(state(&second_id), EditingJobState::Queued);
    assert_eq!(
        app.agent_run(&second_id).unwrap().status,
        AgentRunStatus::Queued,
        "no turn starts before the queue reaches it"
    );
    // Sequential Ask must explicitly withdraw this chat's queued work before admission.
    let ask = reply_draft(&app, &fixture.conversation_id, "Why this order?");
    let ask_id = uuid::Uuid::new_v4().to_string();
    assert!(matches!(
        app.submit_and_act(request(&ask, &ask_id, SubmitMode::Ask)),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(app.read_draft(&ask.id).unwrap().body, ask.body);
    assert!(app.submission_receipt(&ask_id).unwrap().is_none());
    let before = app.editing_activity(&fixture.specification_id).unwrap();
    app.dequeue_editing_session(&fixture.conversation_id, before.revision)
        .unwrap();
    assert_eq!(
        app.submit_and_act(request(&ask, &ask_id, SubmitMode::Ask))
            .unwrap()
            .action,
        SubmitAction::TurnStarted {
            run_id: ask_id.clone()
        }
    );
    await_terminal(&app, &ask_id);
    app.scheduling.stop_and_join().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn a_pending_mode_change_refuses_new_editing_admission_and_keeps_the_draft() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    // An active Parallel sessions edit keeps the selected Single worker mode pending. Its lease
    // stands for the live worker, so recovery leaves it running.
    let _owner = crate::agent::RunLease::acquire(&fixture.root.join("state"), &fixture.run_id)
        .unwrap()
        .unwrap();
    let mut running = app.agent_run(&fixture.run_id).unwrap();
    running.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &running).unwrap();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let activity = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SingleWorker,
            activity.revision,
        )
        .unwrap();
    assert!(activity.mode_change_pending);

    let draft = chat_draft(&app, &fixture.specification_id, "Start a worker edit");
    let error = app
        .submit_and_act(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            SubmitMode::Agent,
        ))
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::ModeChangePending(_)),
        "{error}"
    );
    let kept = app.read_draft(&draft.id).unwrap();
    assert_eq!(kept.revision, draft.revision);
    assert_eq!(kept.body, "Start a worker edit");
    assert!(kept.conversation_id.is_none(), "nothing was posted");
}

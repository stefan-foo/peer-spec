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
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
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
    to: ComposerRecipient,
    answer_only: bool,
) -> SubmitRequest {
    SubmitRequest {
        draft_id: draft.id.clone(),
        draft_revision: draft.revision,
        submission_id: submission_id.to_owned(),
        content_digest: crate::files::digest(draft.body.as_bytes()),
        to,
        answer_only,
        choice: None,
        refinement_id: None,
    }
}

fn select_mode(app: &Workbench, specification_id: &str, mode: EditingMode) {
    let activity = app.editing_activity(specification_id).unwrap();
    let activity = app
        .select_editing_mode(specification_id, mode, activity.revision)
        .unwrap();
    app.pause_editing_queue(specification_id, activity.revision)
        .unwrap();
}

#[test]
fn identical_retries_replay_and_reused_identities_with_other_content_are_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let draft = reply_draft(&app, &fixture.conversation_id, "Posted exactly once");
    let id = uuid::Uuid::new_v4().to_string();
    let first = app
        .submit_and_act(request(&draft, &id, ComposerRecipient::Chat, false))
        .unwrap();
    assert_eq!(first.action, SubmitAction::None);
    let messages = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .len();
    assert_eq!(
        app.submit_and_act(request(&draft, &id, ComposerRecipient::Chat, false))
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
        .submit_and_act(request(&edited, &id, ComposerRecipient::Chat, false))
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
            ComposerRecipient::Chat,
            false,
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
            ComposerRecipient::Chat,
            false,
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
        .submit_and_act(request(&draft, &id, ComposerRecipient::OwnAgent, true))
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
fn a_specification_ask_queues_at_ten_active_turns_and_starts_when_a_slot_opens() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    {
        let state = app.writer().unwrap();
        for index in 0..10 {
            let run = format!("occupied-{index}");
            state
                .store
                .connection
                .execute(
                    "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,'{}')",
                    [&run, &fixture.conversation_id],
                )
                .unwrap();
            state.store.connection.execute(
                "INSERT INTO agent_reservations(run_id,conversation_id,editing_worker,specification_id,owner_id)
                 VALUES(?1,?2,1,?3,'self')",
                [&run, &fixture.conversation_id, &fixture.specification_id],
            ).unwrap();
        }
    }
    let draft = chat_draft(
        &app,
        &fixture.specification_id,
        "Why is the layout like this?",
    );
    let id = uuid::Uuid::new_v4().to_string();
    let request = request(&draft, &id, ComposerRecipient::OwnAgent, true);
    let receipt = app.submit_and_act(request.clone()).unwrap();
    assert_eq!(
        receipt.action,
        SubmitAction::Queued {
            job_id: id.clone(),
            position: 1
        }
    );
    assert_eq!(app.agent_run(&id).unwrap().status, AgentRunStatus::Queued);
    assert_eq!(app.submit_and_act(request).unwrap(), receipt);
    assert_eq!(
        app.list_messages(&receipt.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(
        activity
            .jobs
            .iter()
            .find(|job| job.job_id == id)
            .unwrap()
            .queue_position,
        Some(1),
    );

    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "DELETE FROM agent_reservations WHERE run_id='occupied-0'",
                [],
            )
            .unwrap();
        state.queue_wakeups().raise_all();
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while app.agent_run(&id).unwrap().status == AgentRunStatus::Queued {
        assert!(
            std::time::Instant::now() < deadline,
            "the queued Ask never started"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let completed = await_terminal(&app, &id);
    assert_ne!(completed.capture, crate::agent::AgentCaptureState::Pending);
    let action = app.agent_action(&id).unwrap();
    assert_eq!(action.trigger_message_id, receipt.message_id);
    assert_eq!(action.intent, AgentActionIntent::Answer);
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "DELETE FROM agent_reservations WHERE run_id LIKE 'occupied-%'",
            [],
        )
        .unwrap();
    app.scheduling.stop_and_join().unwrap();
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
            ComposerRecipient::OwnAgent,
            false,
        ))
        .unwrap();
    assert!(matches!(
        earlier.action,
        SubmitAction::Queued { position: 1, .. }
    ));

    let first = reply_draft(&app, &fixture.conversation_id, "Edit the heading");
    let first_id = uuid::Uuid::new_v4().to_string();
    let queued = app
        .submit_and_act(request(
            &first,
            &first_id,
            ComposerRecipient::OwnAgent,
            false,
        ))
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
        .submit_and_act(request(
            &second,
            &second_id,
            ComposerRecipient::OwnAgent,
            false,
        ))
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
    // An ask runs now beside this chat's queued work, which stays queued (`agent::asks`).
    let ask = reply_draft(&app, &fixture.conversation_id, "Why this order?");
    let ask_id = uuid::Uuid::new_v4().to_string();
    assert_eq!(
        app.submit_and_act(request(&ask, &ask_id, ComposerRecipient::OwnAgent, true))
            .unwrap()
            .action,
        SubmitAction::TurnStarted {
            run_id: ask_id.clone()
        }
    );
    await_terminal(&app, &ask_id);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(
        activity
            .jobs
            .iter()
            .find(|j| j.job_id == second_id)
            .unwrap()
            .state,
        EditingJobState::Queued
    );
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
            ComposerRecipient::OwnAgent,
            false,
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

/// SPEC-018 §4.4: Ask and Edit mark the posted message as sent to the own agent with their
/// action, whether the turn starts or waits in the queue; a Post marks nothing.
#[test]
fn ask_and_edit_submissions_record_the_addressed_agent_and_a_post_none() {
    use crate::conversations::AddressedAction;
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    select_mode(
        &app,
        &fixture.specification_id,
        EditingMode::SequentialSessions,
    );
    let addressed = |receipt: &SubmitReceipt| {
        app.list_messages(&receipt.conversation_id, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == receipt.message_id)
            .unwrap()
            .addressed
            .map(|addressed| (addressed.action, addressed.agent_owner.is_self))
    };
    let note = reply_draft(&app, &fixture.conversation_id, "Just a note");
    let posted = app
        .submit_and_act(request(
            &note,
            &uuid::Uuid::new_v4().to_string(),
            ComposerRecipient::Chat,
            false,
        ))
        .unwrap();
    assert_eq!(addressed(&posted), None);
    let edit = chat_draft(&app, &fixture.specification_id, "Edit the heading");
    let queued = app
        .submit_and_act(request(
            &edit,
            &uuid::Uuid::new_v4().to_string(),
            ComposerRecipient::OwnAgent,
            false,
        ))
        .unwrap();
    assert!(matches!(queued.action, SubmitAction::Queued { .. }));
    assert_eq!(addressed(&queued), Some((AddressedAction::Edit, true)));
    let ask = chat_draft(&app, &fixture.specification_id, "Explain the rules file");
    let ask_id = uuid::Uuid::new_v4().to_string();
    let asked = app
        .submit_and_act(request(&ask, &ask_id, ComposerRecipient::OwnAgent, true))
        .unwrap();
    assert_eq!(addressed(&asked), Some((AddressedAction::Ask, true)));
    await_terminal(&app, &ask_id);
    app.scheduling.stop_and_join().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// SPEC-026 D15: a suggested reply of the own agent's latest answer is posted once as the
/// person's message and acted on; sending it again returns the same receipt; once the answer is
/// no longer the latest message its replies are neither listed nor sendable.
#[test]
fn a_suggested_reply_is_sent_once_and_refused_once_stale() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let conversation = fixture.conversation_id.clone();
    let trigger = app.latest_human_message(&conversation).unwrap().unwrap();
    let answer = uuid::Uuid::new_v4().to_string();
    crate::conversations::append_agent_message(
        &app.writer().unwrap().store.connection,
        &conversation,
        &answer,
        "Which format?",
        "codex:fixture",
        &trigger.id,
        &["Markdown".into(), "Plain text".into()],
    )
    .unwrap();
    // The composer's saved choice, not the Settings default, sends the reply.
    let composer = app
        .start_reply_draft(&conversation, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    app.save_composer_preferences(
        &composer.id,
        crate::conversations::ComposerPreferences {
            to: ComposerRecipient::OwnAgent,
            model: Some(crate::preferences::InlineChatDefaults {
                model: crate::agent::ModelRef {
                    provider: crate::agent::ProviderKind::Codex,
                    model_id: "composer-model".into(),
                },
                reasoning_effort: "low".into(),
            }),
            mode: None,
            commands_allowed: false,
            app_screenshots_allowed: false,
        },
    )
    .unwrap();
    let replies = |app: &Workbench| {
        app.list_messages(&conversation, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == answer)
            .unwrap()
            .suggested_replies
    };
    assert_eq!(replies(&app), ["Markdown", "Plain text"]);
    assert!(matches!(
        app.send_suggested_reply(&conversation, &answer, 2),
        Err(WorkbenchError::Conflict(_))
    ));

    let receipt = app.send_suggested_reply(&conversation, &answer, 1).unwrap();
    let posted = app.latest_human_message(&conversation).unwrap().unwrap();
    assert_eq!(posted.id, receipt.message_id);
    assert_eq!(posted.body, "Plain text");
    let run_id = match &receipt.action {
        SubmitAction::TurnStarted { run_id } => run_id.clone(),
        SubmitAction::Queued { job_id, .. } => job_id.clone(),
        other => panic!("{other:?}"),
    };
    let run = app.agent_run(&run_id).unwrap();
    assert_eq!(
        (
            run.requested_model.model_id.as_str(),
            run.requested_reasoning_effort.as_str()
        ),
        ("composer-model", "low")
    );
    let count = app.list_messages(&conversation, 0).unwrap().len();
    assert_eq!(
        app.send_suggested_reply(&conversation, &answer, 1).unwrap(),
        receipt,
        "the same reply returns its receipt"
    );
    assert_eq!(app.list_messages(&conversation, 0).unwrap().len(), count);

    assert!(
        replies(&app).is_empty(),
        "the answer is no longer the latest"
    );
    assert!(matches!(
        app.send_suggested_reply(&conversation, &answer, 0),
        Err(WorkbenchError::Conflict(_))
    ));
    if let SubmitAction::TurnStarted { run_id } = &receipt.action {
        await_terminal(&app, run_id);
    }
    app.scheduling.stop_and_join().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// SPEC-034 D10: choosing options of the own agent's latest answer posts one message that names
/// them and acts on it; the transcript then marks the chosen cards; the choice is made once (the
/// same receipt again, even for other options); a choice that does not fit the block, an answer
/// without options or one that is no longer the latest is refused.
#[test]
fn an_option_choice_is_sent_once_and_marked_on_the_cards() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let conversation = fixture.conversation_id.clone();
    let trigger = app.latest_human_message(&conversation).unwrap().unwrap();
    let answer = uuid::Uuid::new_v4().to_string();
    let body = "Three styles:\n\n```peer-spec-options\n{\"question\": \"Which button?\", \"multiple\": true, \"options\": [\
        {\"title\": \"Solid\", \"description\": \"Filled.\", \"preview\": \"<button>Send</button>\"},\
        {\"title\": \"Outline\", \"description\": \"Border only.\"},\
        {\"title\": \"Text\", \"description\": \"No border.\"}]}\n```\n";
    crate::conversations::append_agent_message(
        &app.writer().unwrap().store.connection,
        &conversation,
        &answer,
        body,
        "codex:fixture",
        &trigger.id,
        &[],
    )
    .unwrap();
    let cards = |app: &Workbench| {
        app.list_messages(&conversation, 0)
            .unwrap()
            .into_iter()
            .find(|message| message.id == answer)
            .unwrap()
            .html
    };
    let before = cards(&app);
    assert!(before.contains("data-ps-options=\"multiple\""), "{before}");
    assert!(!before.contains("is-answered") && !before.contains("is-chosen"));

    for refused in [&[][..], &[1, 1], &[3]] {
        assert!(
            matches!(
                app.send_option_choice(&conversation, &answer, refused),
                Err(WorkbenchError::InvalidInput(_))
            ),
            "{refused:?}"
        );
    }
    let receipt = app
        .send_option_choice(&conversation, &answer, &[2, 0])
        .unwrap();
    let posted = app.latest_human_message(&conversation).unwrap().unwrap();
    assert_eq!(posted.id, receipt.message_id);
    assert_eq!(
        posted.body,
        "- Option 1 — Solid\n\n  ```html\n  <button>Send</button>\n  ```\n- Option 3 — Text"
    );
    let after = cards(&app);
    assert!(after.contains("peer-options is-answered"), "{after}");
    assert_eq!(after.matches("is-chosen").count(), 2, "{after}");
    assert!(
        after.contains("class=\"peer-option is-chosen\" data-ps-option=\"0\""),
        "{after}"
    );
    assert!(
        after.contains("class=\"peer-option\" data-ps-option=\"1\""),
        "{after}"
    );

    let count = app.list_messages(&conversation, 0).unwrap().len();
    assert_eq!(
        app.send_option_choice(&conversation, &answer, &[1])
            .unwrap(),
        receipt,
        "the answer's options are chosen once"
    );
    assert_eq!(app.list_messages(&conversation, 0).unwrap().len(), count);
    if let SubmitAction::TurnStarted { run_id } = &receipt.action {
        await_terminal(&app, run_id);
    }

    // An answer without options offers nothing to choose; once someone wrote after it, it is stale.
    let newer = uuid::Uuid::new_v4().to_string();
    let latest = app.latest_human_message(&conversation).unwrap().unwrap();
    crate::conversations::append_agent_message(
        &app.writer().unwrap().store.connection,
        &conversation,
        &newer,
        "No options here.",
        "codex:fixture",
        &latest.id,
        &[],
    )
    .unwrap();
    assert!(matches!(
        app.send_option_choice(&conversation, &newer, &[0]),
        Err(WorkbenchError::InvalidInput(_))
    ));
    crate::conversations::post_question_answer(
        &app.writer().unwrap().store.connection,
        &conversation,
        &uuid::Uuid::new_v4().to_string(),
        "Something else",
    )
    .unwrap();
    assert!(matches!(
        app.send_option_choice(&conversation, &newer, &[0]),
        Err(WorkbenchError::Conflict(_))
    ));

    app.scheduling.stop_and_join().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// A message needs words or a file: blank text with at least one attachment is posted (a new
/// discussion takes the first file's name as its provisional title), blank text with none is
/// still refused and posts nothing.
#[test]
fn a_message_of_only_attachments_is_submitted_and_a_blank_one_is_refused() {
    use crate::agent::capture::attachments::tests::png;
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let blank = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    // A blank save clears a draft, so a blank Send names a draft with no saved revision, which
    // nothing posts.
    let error = app
        .submit_and_act(request(
            &blank,
            &uuid::Uuid::new_v4().to_string(),
            ComposerRecipient::Chat,
            false,
        ))
        .unwrap_err();
    assert!(
        matches!(
            error,
            WorkbenchError::InvalidInput(_) | WorkbenchError::Unavailable(_)
        ),
        "{error}"
    );

    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .add_draft_attachment(&draft.id, draft.revision, "shot.png", &png(32, 32))
        .unwrap();
    assert_eq!(draft.body, "");
    let receipt = app
        .submit_and_act(request(
            &draft,
            &uuid::Uuid::new_v4().to_string(),
            ComposerRecipient::Chat,
            false,
        ))
        .unwrap();
    let posted = app
        .list_messages(&receipt.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == receipt.message_id)
        .unwrap();
    assert_eq!(posted.body, "");
    assert_eq!(posted.attachments.len(), 1);
    assert_eq!(posted.attachments[0].name, "shot.png");
    assert_eq!(
        app.read_conversation(&receipt.conversation_id)
            .unwrap()
            .title,
        "shot.png"
    );
}

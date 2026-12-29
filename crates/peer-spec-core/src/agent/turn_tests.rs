//! Turn lifecycle checks for SPEC-007 increment 4: per-turn choices (SCN-165, REQ-054.2),
//! shutdown preparation (SCN-183, SCN-248) and deterministic close. The configured executable is
//! deliberately missing: admissions freeze their input and the turn then fails without a model.
use super::*;
use crate::agent::output::action_tests::{await_terminal, configure};
use crate::agent::scheduling::{EditingMode, EditingOptions};
use crate::review::test_support::ProposalFixture;

fn choice(model: &str, effort: &str) -> AgentChoice {
    AgentChoice {
        model: ModelRef::codex(model),
        reasoning_effort: effort.into(),
        integrations: Some(AgentIntegrations {
            mcp_servers_enabled: false,
            plugins_enabled: true,
            skills_enabled: false,
        }),
    }
}

fn new_discussion(app: &Workbench, specification_id: &str, text: &str) -> String {
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Discussion", text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id
}

fn admitted_configuration(app: &Workbench, run_id: &str) -> AgentConfiguration {
    persistence::admission(&app.writer().unwrap().store.connection, run_id)
        .unwrap()
        .configuration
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
fn concurrent_discussions_freeze_their_own_choices_and_never_write_settings() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let settings_before = app.agent_configuration().unwrap();
    let first = fixture.conversation_id.clone();
    let second = new_discussion(&app, &fixture.specification_id, "Second discussion");
    let mut runs = Vec::new();
    for (conversation, model, effort) in [(&first, "model-a", "low"), (&second, "model-b", "max")] {
        let message = app.latest_human_message(conversation).unwrap().unwrap();
        runs.push(
            app.begin_agent_action_with_choice(
                conversation,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(conversation).unwrap().message_version,
                &message.id,
                AgentActionIntent::Answer,
                None,
                Some(choice(model, effort)),
            )
            .unwrap(),
        );
    }
    for (run, (model, effort)) in runs.iter().zip([("model-a", "low"), ("model-b", "max")]) {
        assert_eq!(run.requested_model, ModelRef::codex(model));
        assert_eq!(run.requested_reasoning_effort, effort);
        let frozen = admitted_configuration(&app, &run.run_id);
        assert_eq!(frozen.model, ModelRef::codex(model));
        assert_eq!(frozen.reasoning_effort, effort);
        assert!(!frozen.mcp_servers_enabled && frozen.plugins_enabled && !frozen.skills_enabled);
    }
    for run in &runs {
        await_terminal(&app, &run.run_id);
    }
    assert_eq!(
        app.agent_configuration().unwrap(),
        settings_before,
        "turns never write the Settings defaults (A-03)"
    );
    // A retry of an admitted identity keeps its frozen choice.
    let message = app.latest_human_message(&first).unwrap().unwrap();
    let replay = app
        .begin_agent_action_with_choice(
            &first,
            &runs[0].run_id,
            runs[0].captured_message_version,
            &message.id,
            AgentActionIntent::Answer,
            None,
            Some(choice("model-c", "high")),
        )
        .unwrap();
    assert_eq!(replay.requested_model, ModelRef::codex("model-a"));
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn saved_discussion_choice_precedes_the_settings_default() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let draft = app.read_draft(&fixture.draft_id).unwrap();
    app.save_composer_preferences(
        &draft.id,
        crate::conversations::ComposerPreferences {
            to: crate::conversations::ComposerRecipient::OwnAgent,
            model: Some(crate::preferences::InlineChatDefaults {
                model: crate::agent::ModelRef::codex("chat-model"),
                reasoning_effort: "medium".into(),
            }),
            mode: None,
            commands_allowed: false,
            app_screenshots_allowed: false,
        },
    )
    .unwrap();
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &message.id,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    assert_eq!(run.requested_model, ModelRef::codex("chat-model"));
    assert_eq!(run.requested_reasoning_effort, "medium");
    await_terminal(&app, &run.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn single_worker_jobs_take_the_worker_selection_at_dispatch_and_persist_it() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    select_mode(&app, &fixture.specification_id, EditingMode::SingleWorker);
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let job = app
        .enqueue_editing_action_with_choice(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &message.id,
            None,
            None,
            Some(choice("chat-model", "high")),
            AgentActionIntent::RequestEdit,
        )
        .unwrap();
    assert_eq!(job.requested_model, ModelRef::codex("chat-model"));
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.save_specification_editing_options(
        &fixture.specification_id,
        Some(EditingOptions {
            worker_model: Some(crate::agent::ModelRef::codex("worker-model")),
            worker_reasoning: Some("low".into()),
            ..activity.options.clone()
        }),
        activity.revision,
    )
    .unwrap();
    app.scheduling.stop_and_join().unwrap();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE editing_specs SET paused=0 WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    let dispatched = app.agent_run(&job.run_id).unwrap();
    assert_eq!(dispatched.requested_model, ModelRef::codex("worker-model"));
    let frozen = admitted_configuration(&app, &job.run_id);
    assert_eq!(
        (
            frozen.model.model_id.as_str(),
            frozen.reasoning_effort.as_str()
        ),
        ("worker-model", "low"),
        "recovery reads the input that was dispatched"
    );
    await_terminal(&app, &job.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

#[test]
fn shutdown_lists_running_and_queued_work_and_pauses_queues_without_cancelling() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    select_mode(
        &app,
        &fixture.specification_id,
        EditingMode::SequentialSessions,
    );
    let mut queued = Vec::new();
    for text in ["First waiting edit", "Second waiting edit"] {
        let conversation = new_discussion(&app, &fixture.specification_id, text);
        let message = app.latest_human_message(&conversation).unwrap().unwrap();
        queued.push(
            app.enqueue_editing_action(
                &conversation,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&conversation)
                    .unwrap()
                    .message_version,
                &message.id,
                None,
                None,
            )
            .unwrap()
            .run_id,
        );
    }
    app.scheduling.stop_and_join().unwrap();
    // A running turn of another discussion, as its reservation records it.
    fixture.database().execute(
        "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'fixture-owner')",
        rusqlite::params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
    ).unwrap();

    let preparation = app.prepare_shutdown().unwrap();
    assert_eq!(preparation.running_turns.len(), 1);
    assert_eq!(preparation.running_turns[0].run_id, fixture.run_id);
    assert!(!preparation.running_turns[0].stop_requested);
    assert_eq!(preparation.editing_queues.len(), 1);
    assert_eq!(preparation.editing_queues[0].queued_job_ids, queued);
    assert!(preparation.requires_agent_stop());
    assert!(!preparation.is_idle());

    app.stop_all_agents().unwrap();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(activity.paused);
    // The person had paused the queue (`select_mode`); shutdown keeps that reason (D41).
    assert_eq!(
        activity.pause_reason,
        Some(scheduling::QueuePauseReason::User)
    );
    for job in &queued {
        let job = activity.jobs.iter().find(|j| &j.job_id == job).unwrap();
        assert_eq!(
            job.state,
            scheduling::EditingJobState::Queued,
            "paused, not cancelled"
        );
    }
    assert!(app.prepare_shutdown().unwrap().running_turns[0].stop_requested);
    // The worker of the synthetic turn would now record its outcome and release it.
    fixture
        .database()
        .execute("DELETE FROM agent_reservations", [])
        .unwrap();
    app.close().unwrap();
    drop(app);
    let reopened = fixture.app();
    let activity = reopened
        .editing_activity(&fixture.specification_id)
        .unwrap();
    assert!(activity.paused, "the queue stays paused after restart");
}

#[test]
fn shutdown_reports_only_composers_with_unsaved_text() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let source = app
        .read_document(&fixture.specification_id, "README.md")
        .unwrap();
    let draft_id = uuid::Uuid::new_v4().to_string();
    app.start_discussion_draft(
        &fixture.specification_id,
        &draft_id,
        "README.md",
        &source.revision,
        crate::anchors::Utf16Range::new(2, 10),
    )
    .unwrap();
    let preparation = app.prepare_shutdown().unwrap();
    assert!(
        preparation.unsaved_drafts.is_empty(),
        "an empty inline composer loses nothing"
    );
    assert!(preparation.is_idle());

    let set_body = |body: &str| {
        let mut state = app.writer().unwrap();
        state
            .transient_drafts
            .get_mut(&draft_id)
            .unwrap()
            .draft
            .body = body.to_owned();
    };
    set_body(
        " 
	",
    );
    assert!(
        app.prepare_shutdown().unwrap().is_idle(),
        "whitespace is not content"
    );

    set_body("Unsent thought");
    let preparation = app.prepare_shutdown().unwrap();
    assert_eq!(
        preparation
            .unsaved_drafts
            .iter()
            .map(|draft| draft.draft_id.as_str())
            .collect::<Vec<_>>(),
        [draft_id.as_str()]
    );
    assert!(!preparation.is_idle());
    assert!(!preparation.requires_agent_stop());
}

#[test]
fn close_releases_the_directory_and_wakes_pending_waits_while_references_remain() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let after = app.latest_change_sequence();
    std::thread::scope(|scope| {
        let waiter = scope.spawn(|| {
            let started = Instant::now();
            // Closing announces the collaboration state first; the wait then ends as closed.
            let mut after = after;
            loop {
                let result = crate::execution::tests::block_on(
                    app.wait_for_changes(after, Duration::from_secs(30)),
                );
                match &result {
                    Ok(notices) if !notices.is_empty() => {
                        after = notices.last().unwrap().sequence;
                    }
                    _ => return (result, started.elapsed()),
                }
            }
        });
        // Let the wait register before closing; an early close is also refused at once.
        std::thread::sleep(Duration::from_millis(200));
        app.close().unwrap();
        let (result, waited) = waiter.join().unwrap();
        assert!(
            matches!(result, Err(WorkbenchError::Closed(_))),
            "{result:?}"
        );
        assert!(waited < Duration::from_secs(5), "{waited:?}");
    });
    // `app` is still referenced, yet the directory can be opened again at once.
    let reopened = fixture.app();
    assert!(reopened.list_catalog().is_ok());
    assert!(matches!(
        app.agent_configuration(),
        Err(WorkbenchError::Closed(_))
    ));
    assert!(matches!(
        crate::execution::tests::block_on(app.wait_for_changes(after, Duration::from_secs(30))),
        Err(WorkbenchError::Closed(_))
    ));
    app.close().unwrap();
    drop(reopened);
    drop(app);
}

#[test]
fn a_running_turn_reads_with_its_preview_rendered_as_markdown_and_never_stores_it() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    assert_eq!(run.provisional_html, None, "a settled run has no preview");
    run.status = AgentRunStatus::Running;
    run.provisional_text = "## Findings\n\n- one\n- two".into();
    run.provisional_step = Some(ProvisionalStep {
        id: "text-1".into(),
        position: 2,
        started_at: None,
        html: None,
    });
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();

    let read = app.agent_run(&fixture.run_id).unwrap();
    let html = read.provisional_html.as_deref().unwrap();
    assert!(html.contains("<h2>Findings</h2>"), "{html}");
    assert!(html.contains("<li>two</li>"), "{html}");
    assert_eq!(
        app.find_agent_run(&fixture.run_id)
            .unwrap()
            .unwrap()
            .provisional_html,
        read.provisional_html
    );
    let step = read.provisional_step.as_ref().unwrap();
    assert_eq!(step.position, 2);
    assert!(step.html.as_deref().unwrap().contains("<li>two</li>"));

    // Saving what was read keeps the preview out of the stored snapshot.
    persistence::save(&app.writer().unwrap().store.connection, &read).unwrap();
    let stored: String = app
        .writer()
        .unwrap()
        .store
        .connection
        .query_row(
            "SELECT coalesce(json_extract(snapshot,'$.provisional_html'),
                    json_extract(snapshot,'$.provisional_step.html'))
             FROM agent_runs WHERE id=?1",
            [&fixture.run_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .unwrap()
        .unwrap_or_default();
    assert_eq!(stored, "");
}

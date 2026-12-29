//! Explicit action tests use disposable capture/storage fixtures and typed synthetic final output.
//! No test claims provider execution; the configured executable is deliberately unavailable.
use super::*;
use crate::agent::AgentActionIntent;
use crate::{Workbench, review::test_support::ProposalFixture};
use serde_json::Value;

/// Saves a default model whose Codex executable is missing, as `settings.toml` in the fixture's
/// state directory (SPEC-021 layout).
pub(crate) fn configure(fixture: &ProposalFixture) {
    let executable = crate::test_support::absolute("/missing/peer-spec-action-test-codex");
    std::fs::write(
        fixture.root.join("state/settings.toml"),
        format!(
            r#"[provider]
model_provider = "codex"
model = "fixture"
reasoning_effort = "high"
debug_diagnostics = false

[provider.codex]
enabled = true
executable_path = {executable:?}
mcp_servers_enabled = true
plugins_enabled = true
skills_enabled = true
web = true
approvals = "ask"

[provider.claude]
enabled = false
commands = true
web = true
approvals = "ask"
"#
        ),
    )
    .unwrap();
}

fn start_action(
    app: &Workbench,
    conversation: &str,
    trigger: &str,
    intent: AgentActionIntent,
) -> AgentRun {
    let version = app.read_conversation(conversation).unwrap().message_version;
    let run = app
        .begin_agent_action(
            conversation,
            &uuid::Uuid::new_v4().to_string(),
            version,
            trigger,
            intent,
            None,
        )
        .unwrap();
    let terminal = await_terminal(app, &run.run_id);
    app.stop_all_agents().unwrap();
    assert!(
        matches!(
            terminal.capture,
            crate::agent::AgentCaptureState::Ready { .. }
        ),
        "{:?}",
        terminal.error
    );
    terminal
}
pub(crate) fn await_terminal(app: &Workbench, run_id: &str) -> AgentRun {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let run = app.agent_run(run_id).unwrap();
        if !run.status.is_active() {
            return run;
        }
        assert!(std::time::Instant::now() < deadline, "run did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn active_result(app: &Workbench, mut run: AgentRun) -> AgentRun {
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    run
}

pub(crate) fn reply(
    app: &Workbench,
    conversation: &str,
    body: &str,
) -> crate::conversations::Submission {
    let draft = app
        .start_reply_draft(conversation, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, body)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
}

#[test]
fn acknowledged_comment_resumes_without_repeating_its_request() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let comment = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .remove(0);
    fn prompt_for(app: &Workbench, conversation_id: &str, trigger: &str) -> String {
        let state = app.writer().unwrap();
        let configuration = persistence::configuration(&state.store).unwrap().unwrap();
        let version =
            crate::conversations::required_conversation(&state.store.connection, conversation_id)
                .unwrap()
                .message_version;
        let frozen = crate::agent::capture::freeze(
            &state,
            conversation_id,
            version,
            &configuration,
            None,
            (AgentActionIntent::Answer, trigger),
        )
        .unwrap();
        serde_json::to_value(frozen).unwrap()["manifest"]["prompt_input"]["request"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    assert!(prompt_for(&app, &fixture.conversation_id, &comment.id).contains(&comment.body));
    {
        let context_id = uuid::Uuid::new_v4().to_string();
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_contexts(conversation_id,context_id) VALUES(?1,?2)",
                rusqlite::params![fixture.conversation_id, context_id],
            )
            .unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_continuity(context_id,sent_messages) VALUES(?1,?2)",
                rusqlite::params![
                    context_id,
                    serde_json::to_string(&vec![(&comment.id, comment.version)]).unwrap()
                ],
            )
            .unwrap();
    }
    let continued = prompt_for(&app, &fixture.conversation_id, &comment.id);
    assert!(continued.contains("Continue: respond to the messages since your last turn"));
    assert!(!continued.contains(&comment.body));
    // Try again on a design result acts on the received message's words again (SPEC-024 D63).
    let repeated = {
        let state = app.writer().unwrap();
        let configuration = persistence::configuration(&state.store).unwrap().unwrap();
        let version = crate::conversations::required_conversation(
            &state.store.connection,
            &fixture.conversation_id,
        )
        .unwrap()
        .message_version;
        let admission = crate::agent::capture::AdmissionContext::prepare(
            state.core(),
            &fixture.conversation_id,
        )
        .map(crate::agent::capture::AdmissionContext::repeating);
        let frozen = crate::agent::capture::freeze_prepared(
            &state,
            &fixture.conversation_id,
            version,
            &configuration,
            None,
            (AgentActionIntent::Answer, &comment.id),
            admission,
            true,
            false,
        )
        .unwrap();
        serde_json::to_value(frozen).unwrap()["manifest"]["prompt_input"]["request"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(repeated, comment.body);
    let new_comment = reply(&app, &fixture.conversation_id, "A new follow-up question");
    assert!(
        prompt_for(&app, &fixture.conversation_id, &new_comment.message_id)
            .contains("A new follow-up question")
    );
}

#[test]
fn explicit_action_freezes_corrected_human_trigger_and_isolates_later_comments() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let trigger = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .remove(0);
    app.correct_message(&trigger.id, 1, "Answer this corrected posted question")
        .unwrap();
    let other = reply(
        &app,
        &fixture.conversation_id,
        "A different already posted comment",
    );
    let run = start_action(
        &app,
        &fixture.conversation_id,
        &trigger.id,
        AgentActionIntent::Answer,
    );
    assert!(!run.context_id.is_empty());
    let action = app.agent_action(&run.run_id).unwrap();
    assert_eq!(action.intent, AgentActionIntent::Answer);
    assert_eq!(action.trigger_message_id, trigger.id);
    assert_eq!(action.trigger_message_version, 2);
    let directory = fixture
        .root
        .join("state/agent-runs")
        .join(&run.run_id)
        .join("capture");
    let captured = std::fs::read(directory.join("context.json")).unwrap();
    assert_eq!(files::digest(&captured), run.capture.digest().unwrap());
    let manifest: Value = serde_json::from_slice(&captured).unwrap();
    // The capture names the corrected version; its text stays in the run's admission input.
    assert_eq!(manifest["messages"][0]["version"], 2);
    assert!(manifest["messages"][0].get("body").is_none());
    assert_eq!(manifest["messages"][1]["id"], other.message_id);
    let input: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |row| row.get(0),
        )
        .unwrap();
    let input: Value = serde_json::from_str(&input).unwrap();
    assert_eq!(
        input["manifest"]["messages"][0]["body"],
        "Answer this corrected posted question"
    );
    reply(
        &app,
        &fixture.conversation_id,
        "LATER COMMENT MUST NOT ENTER THE CAPTURE",
    );
    assert!(matches!(
        app.correct_message(&trigger.id, 2, "A newer correction after admission"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(
        std::fs::read(directory.join("context.json")).unwrap(),
        captured
    );
    assert_eq!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &run.run_id,
            run.captured_message_version,
            &trigger.id,
            AgentActionIntent::Answer,
            None
        )
        .unwrap()
        .capture,
        run.capture
    );
    assert!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &run.run_id,
            run.captured_message_version,
            &other.message_id,
            AgentActionIntent::Answer,
            None
        )
        .is_err()
    );
    assert!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &run.run_id,
            run.captured_message_version,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None
        )
        .is_err()
    );
    assert!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &fixture.run_id,
            1,
            &trigger.id,
            AgentActionIntent::Answer,
            None
        )
        .is_err()
    );
    let second = start_action(
        &app,
        &fixture.conversation_id,
        &trigger.id,
        AgentActionIntent::Answer,
    );
    assert_eq!(second.context_id, run.context_id);
    let retained: (String, Option<String>) = fixture
        .database()
        .query_row(
            "SELECT context_id,provider_thread_id FROM agent_contexts WHERE conversation_id=?1",
            [&fixture.conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(retained, (run.context_id, None));
}

#[test]
fn stale_or_nonhuman_action_triggers_refuse_admission_without_a_run_or_capture() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let human = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .remove(0);
    let agent_message_id = uuid::Uuid::new_v4().to_string();
    crate::conversations::append_agent_message(
        &app.writer().unwrap().store.connection,
        &fixture.conversation_id,
        &agent_message_id,
        "A fixture agent message",
        "codex:fixture",
        &human.id,
        &[],
    )
    .unwrap();
    let unknown = uuid::Uuid::new_v4().to_string();
    for (version, trigger) in [
        (1, human.id.as_str()),
        (2, agent_message_id.as_str()),
        (2, unknown.as_str()),
    ] {
        let run_id = uuid::Uuid::new_v4().to_string();
        assert!(
            app.begin_agent_action(
                &fixture.conversation_id,
                &run_id,
                version,
                trigger,
                AgentActionIntent::Answer,
                None
            )
            .is_err()
        );
        assert!(app.agent_run(&run_id).is_err());
        assert!(!fixture.root.join("state/agent-runs").join(&run_id).exists());
    }
    let prior = fixture.propose(&app);
    assert!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &unknown,
            2,
            &human.id,
            AgentActionIntent::Answer,
            Some(&prior.summary.proposal_id)
        )
        .is_err()
    );
    assert!(app.agent_run_proposal(&unknown).is_err());
}

#[test]
fn isolated_result_permissions_and_run_specific_results_are_atomic_and_leave_source_unchanged() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let human = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .remove(0);
    let earlier = fixture.propose(&app);
    let answer_run = active_result(
        &app,
        start_action(
            &app,
            &fixture.conversation_id,
            &human.id,
            AgentActionIntent::Answer,
        ),
    );
    let suggestion = FinalOutput::parse("Fixture changes ready").unwrap();
    let answer = FinalOutput::parse("Fixture answer only").unwrap();
    commit(&app.core, &answer_run, &answer).unwrap();
    assert!(
        crate::review::test_support::publish_edits(
            &app,
            &answer_run.run_id,
            &uuid::Uuid::new_v4().to_string(),
            None,
            "Forbidden after Answer",
            fixture.edits()
        )
        .is_err()
    );
    assert!(
        app.agent_run_proposal(&answer_run.run_id)
            .unwrap()
            .is_none()
    );
    // This output test exercises the historical isolated-copy review path. Ordinary current
    // admissions edit in place and publish through the Git checkpoint path tested separately.
    let edit_run = fixture.turn(&app, &uuid::Uuid::new_v4().to_string(), "RequestEdit");
    // Later human work remains independently durable when the old captured result is committed.
    let later = reply(
        &app,
        &fixture.conversation_id,
        "Later work excluded from that request",
    );
    fixture.edit_workspace(&app, &edit_run);
    commit(&app.core, &edit_run, &suggestion).unwrap();
    commit(&app.core, &edit_run, &suggestion).unwrap();
    let result = app.agent_run_proposal(&edit_run.run_id).unwrap().unwrap();
    assert_eq!(result.origin.run_id(), Some(edit_run.run_id.as_str()));
    assert_ne!(result.proposal_id, earlier.summary.proposal_id);
    assert!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|message| message.id == later.message_id)
    );
    let no_edit_run = fixture.turn(&app, &uuid::Uuid::new_v4().to_string(), "RequestEdit");
    // The turn holds its workspace and leaves it unchanged.
    crate::agent::workspace::prepare_held_for_test(&app.core, &no_edit_run);
    commit(&app.core, &no_edit_run, &answer).unwrap();
    assert_eq!(
        app.agent_run(&no_edit_run.run_id).unwrap().status,
        AgentRunStatus::Completed
    );
    assert!(
        app.agent_run_proposal(&no_edit_run.run_id)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        app.latest_proposal(&fixture.conversation_id)
            .unwrap()
            .unwrap()
            .proposal_id,
        result.proposal_id
    );
    assert_eq!(
        Some(std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap()),
        earlier.files[0].before_source
    );
    drop(app);
    let reopened = fixture.app();
    assert_eq!(
        reopened.agent_action(&edit_run.run_id).unwrap().intent,
        AgentActionIntent::RequestEdit
    );
    assert_eq!(
        reopened
            .agent_run_proposal(&edit_run.run_id)
            .unwrap()
            .unwrap()
            .proposal_id,
        result.proposal_id
    );
    assert!(
        reopened
            .agent_run_proposal(&no_edit_run.run_id)
            .unwrap()
            .is_none()
    );
}

#[test]
fn latest_human_trigger_is_independent_of_transcript_pages_and_agent_replies() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let first = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let mut newest = first.id.clone();
    for ordinal in 0..51 {
        newest = reply(
            &app,
            &fixture.conversation_id,
            &format!("Posted comment {ordinal}"),
        )
        .message_id;
    }
    crate::conversations::append_agent_message(
        &app.writer().unwrap().store.connection,
        &fixture.conversation_id,
        &uuid::Uuid::new_v4().to_string(),
        "Newest fixture agent answer",
        "codex:fixture",
        &newest,
        &[],
    )
    .unwrap();
    assert!(matches!(
        app.correct_message(&first.id, first.version, "Corrected older human comment"),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(app.message_history(&first.id, 0).unwrap().len(), 1);
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        50
    );
    let latest = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(latest.id, newest);
    let followup = reply(
        &app,
        &fixture.conversation_id,
        "New correction after the answer",
    );
    assert!(
        app.correct_message(&followup.message_id, 1, "Corrected new comment")
            .is_ok()
    );
    assert_eq!(latest.body, "Posted comment 50");
    assert_eq!(latest.actor, "local-human");
    assert!(
        !app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|message| message.id == latest.id)
    );
    assert!(
        app.latest_human_message(&uuid::Uuid::new_v4().to_string())
            .is_err()
    );
}

/// SCN-320: a context the schema 28 upgrade closed counts as absent; the next turn in its
/// discussion starts a fresh context, which later turns keep.
#[test]
fn a_closed_context_is_replaced_by_a_fresh_one_at_the_next_turn() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let trigger = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    let first = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::Answer,
    );
    let context = |fixture: &ProposalFixture| -> (String, Option<String>) {
        fixture
            .database()
            .query_row(
                "SELECT context_id,closed_reason FROM agent_contexts WHERE conversation_id=?1",
                [&fixture.conversation_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(context(&fixture), (first.context_id.clone(), None));
    fixture
        .database()
        .execute(
            "UPDATE agent_contexts SET closed_reason='PolicyUpgrade' WHERE conversation_id=?1",
            [&fixture.conversation_id],
        )
        .unwrap();
    let second = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::Answer,
    );
    assert_ne!(second.context_id, first.context_id);
    assert_eq!(context(&fixture), (second.context_id.clone(), None));
    let third = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::Answer,
    );
    assert_eq!(third.context_id, second.context_id);
}

#[test]
fn ask_and_request_edit_share_context_but_explicit_reset_and_other_discussions_do_not() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let trigger = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    let first = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::Answer,
    );
    let second = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::RequestEdit,
    );
    assert_eq!(first.context_id, second.context_id);
    app.reset_agent_context(&fixture.conversation_id).unwrap();
    let third = start_action(
        &app,
        &fixture.conversation_id,
        &trigger,
        AgentActionIntent::Answer,
    );
    assert_ne!(third.context_id, first.context_id);
    assert_eq!(
        app.agent_run(&first.run_id).unwrap().context_id,
        first.context_id
    );
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&fixture.specification_id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Other discussion",
            "Other question",
        )
        .unwrap();
    let receipt = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let other = start_action(
        &app,
        &receipt.conversation_id,
        &receipt.message_id,
        AgentActionIntent::Answer,
    );
    assert_ne!(other.context_id, third.context_id);
}

/// A turn whose outcome is saved but whose worker has not settled yet (no reservation, phase
/// still running) does not refuse the next action: admission waits a bounded time for it.
#[test]
fn an_action_waits_for_a_turn_that_is_ending_instead_of_refusing() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    configure(&fixture);
    let trigger = app.list_messages(&fixture.conversation_id, 0).unwrap()[0]
        .id
        .clone();
    let (commands, _receiver) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        Ok(())
    });
    app.agents.active.lock().unwrap().insert(
        "ending-turn".into(),
        crate::agent::ActiveRun {
            lane: crate::agent::RunLane::Turn,
            project_id: None,
            automatic: false,
            answer: false,
            phase: Default::default(),
            conversation_id: fixture.conversation_id.clone(),
            specification_id: Some(fixture.specification_id.clone()),
            cancellation: crate::Cancellation::new(),
            commands,
            worker,
        },
    );
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            version,
            &trigger,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    await_terminal(&app, &run.run_id);
    app.stop_all_agents().unwrap();
}

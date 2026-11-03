//! Real source copying and durable admission tests use disposable storage with no available provider.
use super::action_tests::{await_terminal, configure, reply};
use super::*;
use crate::{
    agent::{AgentActionIntent, AgentCaptureState},
    review::test_support::ProposalFixture,
};
use serde_json::Value;

#[test]
fn pending_capture_keeps_posting_and_reads_responsive_and_durable_stop_prevents_publication() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = Arc::new(fixture.app());
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap()
        .id;
    let (paused, pause) = mpsc::channel();
    let (release, released) = mpsc::channel();
    super::super::capture::AFTER_SOURCES_FROZEN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            paused.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(5)).unwrap();
        }))
    });
    let deletion_preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    let run_id = uuid::Uuid::new_v4().to_string();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &run_id,
            1,
            &trigger,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    assert_eq!(run.capture, crate::agent::AgentCaptureState::Pending);
    pause.recv_timeout(Duration::from_secs(5)).unwrap();
    let posting_app = app.clone();
    let conversation = fixture.conversation_id.clone();
    let (posted, post_result) = mpsc::channel();
    let poster = std::thread::spawn(move || {
        let receipt = reply(
            &posting_app,
            &conversation,
            "POSTED WHILE ACTUAL SOURCE COPY IS PAUSED",
        );
        let catalog = posting_app.list_catalog().unwrap();
        posted.send((receipt, catalog)).unwrap();
    });
    let (later, _) = post_result
        .recv_timeout(Duration::from_secs(2))
        .expect("posting/catalog must not wait for source copying");
    poster.join().unwrap();
    assert!(
        app.preview_discussion_deletion(&fixture.conversation_id)
            .is_err()
    );
    assert!(
        app.delete_discussion(&fixture.conversation_id, &deletion_preview.revision_token)
            .is_err()
    );
    // The data directory admits one workbench, so a second instance cannot observe this run.
    assert!(matches!(
        crate::Workbench::new(fixture.root.join("state").to_str().unwrap()),
        Err(WorkbenchError::StoreRefused(
            crate::StoreRefusal::InUse { .. }
        ))
    ));
    assert_eq!(
        app.agent_run(&run_id).unwrap().status,
        AgentRunStatus::Preparing
    );
    assert_eq!(
        app.find_agent_run(&run_id).unwrap().unwrap().capture,
        crate::agent::AgentCaptureState::Pending
    );
    assert_eq!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &run_id,
            1,
            &trigger,
            AgentActionIntent::Answer,
            None
        )
        .unwrap()
        .run_id,
        run_id
    );
    assert!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            2,
            &later.message_id,
            AgentActionIntent::Answer,
            None
        )
        .is_err()
    );
    assert!(app.reset_agent_context(&fixture.conversation_id).is_err());
    // Request the stop durably, as `stop_agent` does, without joining the paused worker:
    // a cancellation request is not termination acknowledgement.
    fixture
        .database()
        .execute(
            "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
            [&run_id],
        )
        .unwrap();
    assert_eq!(
        app.agent_run(&run_id).unwrap().status,
        AgentRunStatus::Preparing
    );
    release.send(()).unwrap();
    let stopped = await_terminal(&app, &run_id);
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    assert_eq!(stopped.capture, crate::agent::AgentCaptureState::Pending);
    assert!(stopped.effective_model.is_none());
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT COUNT(*) FROM agent_captures WHERE run_id=?1",
                [&run_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT COUNT(*) FROM agent_reservations WHERE run_id=?1",
                [&run_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        app.begin_agent_action(
            &fixture.conversation_id,
            &run_id,
            1,
            &trigger,
            AgentActionIntent::Answer,
            None
        )
        .unwrap()
        .status,
        AgentRunStatus::Stopped
    );
    let frozen: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!frozen.contains("POSTED WHILE ACTUAL SOURCE COPY"));
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn ready_publication_uses_frozen_discussion_and_rolls_back_all_capture_evidence_on_storage_failure()
{
    use std::sync::mpsc;
    use std::time::Duration;
    for refuse_publication in [false, true] {
        let fixture = ProposalFixture::new();
        configure(&fixture);
        let app = fixture.app();
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let (paused, pause) = mpsc::channel();
        let (release, released) = mpsc::channel();
        super::super::capture::AFTER_SOURCES_FROZEN.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                paused.send(()).unwrap();
                released.recv_timeout(Duration::from_secs(5)).unwrap();
            }))
        });
        let run_id = uuid::Uuid::new_v4().to_string();
        let run = app
            .begin_agent_action(
                &fixture.conversation_id,
                &run_id,
                1,
                &trigger.id,
                AgentActionIntent::Answer,
                None,
            )
            .unwrap();
        assert_eq!(run.capture, AgentCaptureState::Pending);
        pause.recv_timeout(Duration::from_secs(5)).unwrap();
        reply(&app, &fixture.conversation_id, "LATER POST WHILE COPYING");
        assert!(matches!(
            app.correct_message(&trigger.id, trigger.version, "LATER TRIGGER CORRECTION"),
            Err(WorkbenchError::Conflict(_))
        ));
        let database = fixture.database();
        let frozen: String = database
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&run_id],
                |r| r.get(0),
            )
            .unwrap();
        if refuse_publication {
            database.execute_batch("CREATE TRIGGER refuse_capture BEFORE INSERT ON agent_captures BEGIN SELECT RAISE(ABORT,'injected capture publication failure'); END;").unwrap();
        }
        release.send(()).unwrap();
        let terminal = await_terminal(&app, &run_id);
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(std::time::Duration::from_secs(10))
                .unwrap()
        );
        assert_eq!(
            terminal.status,
            AgentRunStatus::Failed,
            "fixture has no provider"
        );
        assert!(terminal.effective_model.is_none());
        assert_eq!(
            database
                .query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let captured: Option<String> = database
            .query_row(
                "SELECT manifest FROM agent_captures WHERE run_id=?1",
                [&run_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap();
        let root = fixture.root.join("state/agent-runs").join(&run_id);
        if refuse_publication {
            assert_eq!(terminal.capture, AgentCaptureState::Pending);
            assert!(captured.is_none());
            assert!(!root.exists());
        } else {
            let captured = captured.unwrap();
            assert_eq!(
                terminal.capture.digest().unwrap(),
                files::digest(captured.as_bytes())
            );
            assert_eq!(
                std::fs::read_to_string(root.join("capture/context.json")).unwrap(),
                captured
            );
            assert!(!captured.contains("LATER POST") && !captured.contains("LATER TRIGGER"));
            let manifest: Value = serde_json::from_str(&captured).unwrap();
            // The capture names the trigger's version; its text stays in the admission input.
            assert_eq!(manifest["messages"][0]["id"], trigger.id);
            assert!(manifest["messages"][0].get("body").is_none());
            assert_eq!(manifest["messages"].as_array().unwrap().len(), 1);
        }
        assert_eq!(
            database
                .query_row(
                    "SELECT input FROM agent_admissions WHERE run_id=?1",
                    [&run_id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            frozen
        );
        assert_eq!(
            app.begin_agent_action(
                &fixture.conversation_id,
                &run_id,
                1,
                &trigger.id,
                AgentActionIntent::Answer,
                None
            )
            .unwrap()
            .capture,
            terminal.capture
        );
    }
}

#[test]
fn abandoned_actual_preparation_is_interrupted_and_same_id_never_recaptures() {
    use std::sync::mpsc;
    use std::time::Duration;
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let (paused, pause) = mpsc::channel();
    super::super::capture::AFTER_SOURCES_FROZEN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            paused.send(()).unwrap();
            panic!("injected worker interruption after actual source copy");
        }))
    });
    let run_id = uuid::Uuid::new_v4().to_string();
    app.begin_agent_action(
        &fixture.conversation_id,
        &run_id,
        1,
        &trigger.id,
        AgentActionIntent::Answer,
        None,
    )
    .unwrap();
    pause.recv_timeout(Duration::from_secs(5)).unwrap();
    let worker = app.agents.active.lock().unwrap().remove(&run_id).unwrap();
    assert!(
        worker.worker.join().is_err(),
        "the test explicitly interrupts the owner"
    );
    let root = fixture.root.join("state/agent-runs").join(&run_id);
    assert!(root.join("capture").is_dir());
    let frozen: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run_id],
            |r| r.get(0),
        )
        .unwrap();
    drop(app);
    let reopened = fixture.app();
    let retained = reopened.agent_run(&run_id).unwrap();
    assert_eq!(retained.status, AgentRunStatus::Interrupted);
    assert_eq!(retained.capture, AgentCaptureState::Pending);
    assert!(retained.effective_model.is_none());
    assert!(!root.exists());
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Changed after interruption\n",
    )
    .unwrap();
    let retry = reopened
        .begin_agent_action(
            &fixture.conversation_id,
            &run_id,
            1,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    assert_eq!(retry.status, AgentRunStatus::Interrupted);
    assert_eq!(retry.capture, AgentCaptureState::Pending);
    assert!(!root.exists());
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&run_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        frozen
    );
    assert_eq!(
        fixture
            .database()
            .query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        reopened
            .list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn durable_project_reservation_blocks_closure_until_owner_stops() {
    use std::sync::mpsc;
    use std::time::Duration;
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let project_path = fixture.root.join("project");
    std::fs::create_dir_all(project_path.join("specs/Review")).unwrap();
    std::fs::write(
        project_path.join("specs/Review/README.md"),
        "# Project source\n",
    )
    .unwrap();
    let added = app
        .add_project(
            project_path.to_str().unwrap(),
            "Preparing project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let project = added
        .catalog
        .projects
        .iter()
        .find(|p| p.id == added.project_id)
        .unwrap();
    let draft = app
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(&project.specifications[0].id),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            "Question",
            "Inspect the posted question",
        )
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let (paused, pause) = mpsc::channel();
    let (release, released) = mpsc::channel();
    super::super::capture::AFTER_SOURCES_FROZEN.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            paused.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(5)).unwrap();
        }))
    });
    let run_id = uuid::Uuid::new_v4().to_string();
    app.begin_agent_action(
        &posted.conversation_id,
        &run_id,
        1,
        &posted.message_id,
        AgentActionIntent::Answer,
        None,
    )
    .unwrap();
    pause.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(
        app.remove_project(&project.id, project.catalog_generation),
        Err(WorkbenchError::Conflict(_))
    ));
    // Request the stop durably, as `stop_agent` does, without joining the paused worker.
    fixture
        .database()
        .execute(
            "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
            [&run_id],
        )
        .unwrap();
    release.send(()).unwrap();
    assert_eq!(
        await_terminal(&app, &run_id).status,
        AgentRunStatus::Stopped
    );
    app.stop_all_agents().unwrap();
    assert!(
        app.wait_for_agents_to_stop(std::time::Duration::from_secs(10))
            .unwrap()
    );
    app.remove_project(&project.id, project.catalog_generation)
        .unwrap();
    assert_eq!(
        app.list_messages(&posted.conversation_id, 0).unwrap().len(),
        1
    );
    app.stop_all_agents().unwrap();
    assert!(
        app.wait_for_agents_to_stop(std::time::Duration::from_secs(10))
            .unwrap()
    );
}

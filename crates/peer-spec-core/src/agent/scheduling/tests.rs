//! Disposable queue/state/source checks do not invoke a model. Deliberately missing providers only capture input.
use super::*;
use crate::agent::output::{self, action_tests};
use crate::review::test_support::ProposalFixture;

#[test]
fn scheduling_startup_releases_legacy_pauses_and_dispatches_retained_input_once() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for reason in [
            None,
            Some("Queue paused"),
            Some("Queue restored paused"),
            Some("Queue paused after restart"),
            Some("Queue paused during shutdown"),
        ] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let first = enqueue(&app, &fixture.conversation_id, None);
            let other = new_conversation(&app, &fixture.specification_id, "Waiting successor");
            let second = enqueue(&app, &other, None);
            drop(app);
            fixture
                .database()
                .execute(
                    "UPDATE editing_specs SET paused=1,reason=?2 WHERE specification_id=?1",
                    params![fixture.specification_id, reason],
                )
                .unwrap();

            let app = fixture.app();
            let active = app.editing_activity(&fixture.specification_id).unwrap();
            assert!(!active.paused);
            assert!(active.reason.is_none());
            assert_eq!(
                app.agent_run(&first.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
            assert_eq!(active.jobs[0].instruction, "Suggest exact changes");
            app.start_editing_queues().unwrap();
            app.start_editing_queues().unwrap();
            assert_eq!(
                await_queue_attempt(&app, &first.run_id).status,
                AgentRunStatus::Failed
            );
            // Wait for the dispatcher to retain the failure before checking successor exclusion.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !app
                .editing_activity(&fixture.specification_id)
                .unwrap()
                .paused
            {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            app.scheduling.stop_and_join().unwrap();
            app.start_editing_queues().unwrap();
            app.scheduling.stop_and_join().unwrap();
            assert_eq!(
                app.agent_run(&second.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
            let runs = app.list_agent_runs(&fixture.conversation_id).unwrap();
            assert_eq!(
                runs.iter().filter(|run| run.run_id == first.run_id).count(),
                1
            );
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
                "# Original\r\nCafé 🚀\r\n"
            );
            app.stop_all_agents().unwrap();
            let held = app.editing_activity(&fixture.specification_id).unwrap();
            drop(app);
            let app = fixture.app();
            let restored = app.editing_activity(&fixture.specification_id).unwrap();
            assert!(restored.paused);
            assert_eq!(restored.reason, held.reason);
        }
    }
}

#[test]
fn scheduling_startup_preserves_error_holds_and_never_replays_interrupted_work() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for interrupted in [false, true] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let mut first = enqueue(&app, &fixture.conversation_id, None);
            let other = new_conversation(&app, &fixture.specification_id, "Waiting after recovery");
            let second = enqueue(&app, &other, None);
            app.scheduling.stop_and_join().unwrap();
            if interrupted {
                first.status = AgentRunStatus::Running;
                persistence::save(&fixture.database(), &first).unwrap();
                fixture
                    .database()
                    .execute(
                        "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                        [&first.run_id],
                    )
                    .unwrap();
                fixture.database().execute("UPDATE editing_specs SET reason='Queue paused after restart' WHERE specification_id=?1", [&fixture.specification_id]).unwrap();
            } else {
                fixture.database().execute("UPDATE editing_specs SET reason='Source recovery requires manual intervention' WHERE specification_id=?1", [&fixture.specification_id]).unwrap();
            }
            drop(app);
            let app = fixture.app();
            app.start_editing_queues().unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let view = app.editing_activity(&fixture.specification_id).unwrap();
                if view.paused {
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            app.scheduling.stop_and_join().unwrap();
            assert_eq!(
                app.agent_run(&first.run_id).unwrap().status,
                if interrupted {
                    AgentRunStatus::Interrupted
                } else {
                    AgentRunStatus::Queued
                }
            );
            assert_eq!(
                app.agent_run(&second.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
            assert!(!!app.prepare_shutdown().unwrap().running_turns.is_empty());
            if interrupted {
                assert_eq!(
                    app.editing_activity(&fixture.specification_id)
                        .unwrap()
                        .jobs[0]
                        .state,
                    EditingJobState::RecoveryRequired
                );
            }
        }
    }
}

#[test]
fn scheduling_startup_settles_expired_session_stop_and_shutdown_keeps_queue_active() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let mut first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(
            &app,
            &fixture.specification_id,
            "Independent work after restart",
        );
        let second = enqueue(&app, &other, None);
        app.scheduling.stop_and_join().unwrap();
        first.status = AgentRunStatus::Stopped;
        persistence::save(&fixture.database(), &first).unwrap();
        fixture.database().execute("UPDATE editing_jobs SET state='Cancelled',session_stop_until=julianday('now')-1 WHERE id=?1", [&first.run_id]).unwrap();
        unpause_without_dispatch(&app, &fixture.specification_id);
        app.stop_all_agents().unwrap();
        assert!(
            !app.editing_activity(&fixture.specification_id)
                .unwrap()
                .paused
        );
        drop(app);
        let app = fixture.app();
        app.start_editing_queues().unwrap();
        await_queue_attempt(&app, &second.run_id);
        app.scheduling.stop_and_join().unwrap();
        assert_eq!(
            app.agent_run(&first.run_id).unwrap().status,
            AgentRunStatus::Stopped
        );
        assert_eq!(
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .jobs[0]
                .state,
            EditingJobState::Skipped
        );
    }
}

#[test]
fn scheduling_cancelled_waiting_job_advances_automatically_and_preserves_dependencies() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for dependent in [false, true] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let first = enqueue(&app, &fixture.conversation_id, None);
            let other = new_conversation(&app, &fixture.specification_id, "Next queued work");
            let second = enqueue(&app, &other, dependent.then_some(first.run_id.as_str()));
            unpause_without_dispatch(&app, &fixture.specification_id);
            let job = app
                .editing_activity(&fixture.specification_id)
                .unwrap()
                .jobs[0]
                .clone();
            assert!(
                app.cancel_queued_edit(&job.job_id, job.version + 1)
                    .is_err()
            );
            assert_eq!(
                app.agent_run(&first.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
            app.cancel_queued_edit(&job.job_id, job.version).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let view = app.editing_activity(&fixture.specification_id).unwrap();
                if dependent
                    && view.reason.as_deref()
                        == Some("A required predecessor result is not fulfilled")
                {
                    break;
                }
                if !dependent
                    && app.agent_run(&second.run_id).unwrap().status != AgentRunStatus::Queued
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Cancellation failed to wake the dispatcher"
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            app.scheduling.stop_and_join().unwrap();
            let view = app.editing_activity(&fixture.specification_id).unwrap();
            assert_eq!(view.jobs[0].state, EditingJobState::Cancelled);
            assert_eq!(
                app.agent_run(&first.run_id).unwrap().status,
                AgentRunStatus::Stopped
            );
            if dependent {
                assert_eq!(
                    app.agent_run(&second.run_id).unwrap().status,
                    AgentRunStatus::Queued
                );
            }
            assert_eq!(
                std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
                "# Original\r\nCafé 🚀\r\n"
            );
        }
    }
}

#[test]
fn scheduling_confirmed_cancellation_releases_queue_only_after_owner_exit() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let mut first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(
            &app,
            &fixture.specification_id,
            "Independent work after stop",
        );
        let second = enqueue(&app, &other, None);
        unpause_without_dispatch(&app, &fixture.specification_id);
        let lease = ownership::RunLease::acquire(&fixture.root.join("state"), &first.run_id)
            .unwrap()
            .unwrap();
        first.status = AgentRunStatus::Stopped;
        persistence::save(&fixture.database(), &first).unwrap();
        fixture
            .database()
            .execute(
                "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                [&first.run_id],
            )
            .unwrap();
        assert!(
            app.dispatch_editing_head(&fixture.specification_id)
                .unwrap()
        );
        assert_eq!(
            app.agent_run(&second.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        drop(lease);
        assert!(
            app.dispatch_editing_head(&fixture.specification_id)
                .unwrap()
        );
        let view = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(!view.paused);
        assert_eq!(view.jobs[0].state, EditingJobState::Cancelled);
        action_tests::await_terminal(&app, &second.run_id);
        let receipt: String = fixture
            .database()
            .query_row(
                "SELECT receipt FROM editing_worker_receipts WHERE job_id=?1",
                [&first.run_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&receipt).unwrap()["source_outcome"],
            "Cancelled"
        );
    }
}

#[test]
fn scheduling_legacy_cancellation_pause_repairs_only_confirmed_cancelled_blockers() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for reason in [
            "Predecessor needs attention: Cancelled",
            "Predecessor needs attention",
            "Queue paused",
            "Queue restored paused",
        ] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let mut first = enqueue(&app, &fixture.conversation_id, None);
            let other = new_conversation(&app, &fixture.specification_id, "Next queued request");
            let second = enqueue(&app, &other, None);
            app.scheduling.stop_and_join().unwrap();
            first.status = AgentRunStatus::Stopped;
            persistence::save(&fixture.database(), &first).unwrap();
            fixture
                .database()
                .execute(
                    "UPDATE editing_jobs SET state='Cancelled' WHERE id=?1",
                    [&first.run_id],
                )
                .unwrap();
            fixture
                .database()
                .execute(
                    "UPDATE editing_specs SET paused=1,reason=?2 WHERE specification_id=?1",
                    params![fixture.specification_id, reason],
                )
                .unwrap();
            let automatic = reason.starts_with("Predecessor");
            if automatic {
                let lease =
                    ownership::RunLease::acquire(&fixture.root.join("state"), &first.run_id)
                        .unwrap()
                        .unwrap();
                assert!(
                    app.dispatch_editing_head(&fixture.specification_id)
                        .unwrap()
                );
                assert_eq!(
                    app.agent_run(&second.run_id).unwrap().status,
                    AgentRunStatus::Queued
                );
                drop(lease);
            }
            assert_eq!(
                app.dispatch_editing_head(&fixture.specification_id)
                    .unwrap(),
                automatic
            );
            if automatic {
                assert!(
                    !app.editing_activity(&fixture.specification_id)
                        .unwrap()
                        .paused
                );
                action_tests::await_terminal(&app, &second.run_id);
            } else {
                assert_eq!(
                    app.agent_run(&second.run_id).unwrap().status,
                    AgentRunStatus::Queued
                );
                assert!(
                    app.editing_activity(&fixture.specification_id)
                        .unwrap()
                        .paused
                );
            }
        }
    }
}

#[test]
fn scheduling_legacy_cancelled_history_does_not_release_other_failure_or_source_recovery() {
    for barrier in ["failure", "source"] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
        let mut first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(&app, &fixture.specification_id, "Still waiting work");
        let second = enqueue(&app, &other, None);
        app.scheduling.stop_and_join().unwrap();
        let db = fixture.database();
        first.status = AgentRunStatus::Stopped;
        persistence::save(&db, &first).unwrap();
        db.execute(
            "UPDATE editing_jobs SET state='Cancelled' WHERE id=?1",
            [&first.run_id],
        )
        .unwrap();
        db.execute("UPDATE editing_specs SET paused=1,reason='Predecessor needs attention' WHERE specification_id=?1", [&fixture.specification_id]).unwrap();
        if barrier == "failure" {
            let mut failed = second.clone();
            failed.status = AgentRunStatus::Failed;
            persistence::save(&db, &failed).unwrap();
            db.execute(
                "UPDATE editing_jobs SET state='Failed' WHERE id=?1",
                [&second.run_id],
            )
            .unwrap();
        } else {
            let proposal = fixture.propose(&app);
            fixture.accept(&app, &proposal).unwrap();
            let operation: String = db
                .query_row("SELECT id FROM source_operations", [], |r| r.get(0))
                .unwrap();
            db.execute(
                "INSERT INTO source_reservations VALUES(?1,?2)",
                params![fixture.specification_id, operation],
            )
            .unwrap();
        }
        assert!(
            !app.dispatch_editing_head(&fixture.specification_id)
                .unwrap()
        );
        assert!(
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .paused
        );
        assert_eq!(
            app.agent_run(&second.run_id).unwrap().status,
            if barrier == "failure" {
                AgentRunStatus::Failed
            } else {
                AgentRunStatus::Queued
            }
        );
    }
}

#[test]
fn scheduling_session_controls_owned_stop_cancels_capture_before_provider_and_holds_prerequisite() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let run = enqueue(&app, &fixture.conversation_id, None);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Requires the stopped result",
    );
    let dependent = enqueue(&app, &other, Some(&run.run_id));
    unpause_without_dispatch(&app, &fixture.specification_id);
    let (arrived, capture_paused) = std::sync::mpsc::channel();
    let (release, capture_release) = std::sync::mpsc::channel();
    capture::AFTER_SOURCE_COPY.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            arrived.send(()).unwrap();
            capture_release
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        }))
    });
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    capture_paused
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    let version = view
        .jobs
        .iter()
        .find(|j| j.job_id == run.run_id)
        .unwrap()
        .version;
    std::thread::scope(|scope| {
        let stop = scope.spawn(|| app.stop_editing_session(&run.run_id, version));
        let db = fixture.database();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !db
            .query_row(
                "SELECT cancel_requested FROM agent_reservations WHERE run_id=?1",
                [&run.run_id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap()
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        release.send(()).unwrap();
        stop.join().unwrap().unwrap();
        await_session_condition(|| {
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .jobs
                .iter()
                .any(|j| j.job_id == run.run_id && j.resume_available)
        });
        let stopped = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(
            stopped
                .jobs
                .iter()
                .find(|j| j.job_id == run.run_id)
                .unwrap()
                .resume_available
        );
    });
    app.scheduling.stop_and_join().unwrap();
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Stopped
    );
    fixture
        .database()
        .execute(
            "UPDATE editing_jobs SET session_stop_until=julianday('now')-1 WHERE id=?1",
            [&run.run_id],
        )
        .unwrap();
    assert!(
        !app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(view.jobs[0].state, EditingJobState::Skipped);
    assert!(view.paused);
    assert_eq!(
        app.agent_run(&dependent.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n"
    );
}

#[test]
fn scheduling_session_controls_dequeue_ask_is_atomic_and_preserves_siblings() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(&app, &fixture.specification_id, "Independent work");
        let second = enqueue(&app, &other, None);
        app.scheduling.stop_and_join().unwrap();
        let view = app.editing_activity(&fixture.specification_id).unwrap();
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let ask_id = uuid::Uuid::new_v4().to_string();
        if mode == EditingMode::SequentialSessions {
            assert!(
                app.begin_agent_action(
                    &fixture.conversation_id,
                    &ask_id,
                    first.captured_message_version,
                    &trigger.id,
                    AgentActionIntent::Answer,
                    None
                )
                .is_err()
            );
            assert!(app.find_agent_run(&ask_id).unwrap().is_none());
        } else {
            let ask = app
                .begin_agent_action(
                    &fixture.conversation_id,
                    &ask_id,
                    first.captured_message_version,
                    &trigger.id,
                    AgentActionIntent::Answer,
                    None,
                )
                .unwrap();
            action_tests::await_terminal(&app, &ask.run_id);
            assert_eq!(
                app.agent_run(&first.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
        }
        assert!(
            app.dequeue_editing_session(&fixture.conversation_id, view.revision - 1)
                .is_err()
        );
        assert_eq!(
            app.agent_run(&first.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        let updated = app
            .dequeue_editing_session(&fixture.conversation_id, view.revision)
            .unwrap();
        assert_eq!(
            updated
                .jobs
                .iter()
                .find(|j| j.job_id == first.run_id)
                .unwrap()
                .state,
            EditingJobState::Skipped
        );
        assert_eq!(
            app.agent_run(&second.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        let ask = app
            .begin_agent_action(
                &fixture.conversation_id,
                &ask_id,
                first.captured_message_version,
                &trigger.id,
                AgentActionIntent::Answer,
                None,
            )
            .unwrap();
        action_tests::await_terminal(&app, &ask.run_id);
    }
}

#[test]
fn scheduling_session_controls_stop_waits_for_owner_then_resumes_or_skips() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for resume in [false, true] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let mut first = enqueue(&app, &fixture.conversation_id, None);
            let other = new_conversation(&app, &fixture.specification_id, "Next independent job");
            let second = enqueue(&app, &other, None);
            app.scheduling.stop_and_join().unwrap();
            let db = fixture.database();
            let original: String = db
                .query_row(
                    "SELECT input FROM agent_admissions WHERE run_id=?1",
                    [&first.run_id],
                    |r| r.get(0),
                )
                .unwrap();
            let lease = ownership::RunLease::acquire(&fixture.root.join("state"), &first.run_id)
                .unwrap()
                .unwrap();
            first.status = AgentRunStatus::Running;
            persistence::save(&db, &first).unwrap();
            db.execute(
                "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                [&first.run_id],
            )
            .unwrap();
            db.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,editing_worker) VALUES(?1,?2,?3,'fixture',?4)", params![first.run_id,first.conversation_id,first.specification_id,mode==EditingMode::SingleWorker]).unwrap();
            assert!(app.stop_editing_session(&first.run_id, 99).is_err());
            let view = app.stop_editing_session(&first.run_id, 0).unwrap();
            assert!(!view.jobs[0].resume_available);
            assert!(
                app.dequeue_editing_session(&fixture.conversation_id, view.revision)
                    .is_err()
            );
            app.scheduling.stop_and_join().unwrap();
            assert!(
                db.query_row(
                    "SELECT cancel_requested FROM agent_reservations WHERE run_id=?1",
                    [&first.run_id],
                    |r| r.get::<_, bool>(0)
                )
                .unwrap()
            );
            assert!(
                session_controls::settle_stops(&app.writer().unwrap(), &fixture.specification_id)
                    .unwrap()
            );
            first.status = AgentRunStatus::Stopped;
            persistence::save(&db, &first).unwrap();
            db.execute(
                "DELETE FROM agent_reservations WHERE run_id=?1",
                [&first.run_id],
            )
            .unwrap();
            drop(lease);
            assert!(
                session_controls::settle_stops(&app.writer().unwrap(), &fixture.specification_id)
                    .unwrap()
            );
            let view = app.editing_activity(&fixture.specification_id).unwrap();
            let stopped = view.jobs.iter().find(|j| j.job_id == first.run_id).unwrap();
            assert!(stopped.resume_available);
            if resume {
                let new_id = uuid::Uuid::new_v4().to_string();
                let resumed = app
                    .resume_editing_session(&first.run_id, stopped.version, &new_id)
                    .unwrap();
                assert_eq!(
                    resumed
                        .jobs
                        .iter()
                        .filter(|j| j.state == EditingJobState::Queued)
                        .map(|j| j.job_id.as_str())
                        .collect::<Vec<_>>(),
                    vec![new_id.as_str(), second.run_id.as_str()]
                );
                assert_eq!(
                    db.query_row(
                        "SELECT input FROM agent_admissions WHERE run_id=?1",
                        [&new_id],
                        |r| r.get::<_, String>(0)
                    )
                    .unwrap(),
                    original
                );
                assert_eq!(
                    app.agent_run(&first.run_id).unwrap().status,
                    AgentRunStatus::Stopped
                );
                assert!(resumed.paused);
            } else {
                db.execute(
                    "UPDATE editing_jobs SET session_stop_until=julianday('now')-1 WHERE id=?1",
                    [&first.run_id],
                )
                .unwrap();
                assert!(
                    app.resume_editing_session(
                        &first.run_id,
                        stopped.version,
                        &uuid::Uuid::new_v4().to_string()
                    )
                    .is_err()
                );
                assert!(
                    !session_controls::settle_stops(
                        &app.writer().unwrap(),
                        &fixture.specification_id
                    )
                    .unwrap()
                );
                assert_eq!(
                    app.editing_activity(&fixture.specification_id)
                        .unwrap()
                        .jobs[0]
                        .state,
                    EditingJobState::Skipped
                );
                unpause_without_dispatch(&app, &fixture.specification_id);
                app.dispatch_editing_head(&fixture.specification_id)
                    .unwrap();
                assert_ne!(
                    app.agent_run(&second.run_id).unwrap().status,
                    AgentRunStatus::Queued
                );
                action_tests::await_terminal(&app, &second.run_id);
            }
        }
    }
}

#[test]
fn scheduling_session_controls_baseline_eleven_upgrades_without_changing_admissions() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let run = enqueue(&app, &fixture.conversation_id, None);
    drop(app);
    let db = fixture.database();
    let input: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |r| r.get(0),
        )
        .unwrap();
    db.execute_batch(
        "ALTER TABLE editing_jobs DROP COLUMN session_stop_until; PRAGMA user_version=11;",
    )
    .unwrap();
    let app = fixture.app();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        12
    );
    assert_eq!(
        db.query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        input
    );
    assert!(
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .paused
    );
}

pub(super) fn restart_in_mode(fixture: &ProposalFixture, mode: EditingMode) -> Workbench {
    let app = fixture.app();
    action_tests::configure(fixture);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let activity = app
        .select_editing_mode(&fixture.specification_id, mode, activity.revision)
        .unwrap();
    hold_queue(&app, &fixture.specification_id, activity.revision);
    drop(app);
    fixture.app()
}
fn await_queue_attempt(app: &Workbench, id: &str) -> AgentRun {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let run = app.agent_run(id).unwrap();
        if run.status != AgentRunStatus::Queued && !run.status.is_active() {
            return run;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Retained queue did not dispatch"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

// Hold disposable admissions without exposing a user pause command in the product.
fn hold_queue(app: &Workbench, id: &str, revision: i64) {
    assert_eq!(app.writer().unwrap().store.connection.execute(
        "UPDATE editing_specs SET paused=1,reason='Test requires manual intervention',revision=revision+1 WHERE specification_id=?1 AND revision=?2",
        params![id, revision],
    ).unwrap(), 1);
}
pub(super) fn enqueue(app: &Workbench, conversation: &str, dependency: Option<&str>) -> AgentRun {
    let message = app.latest_human_message(conversation).unwrap().unwrap();
    app.enqueue_editing_action(
        conversation,
        &uuid::Uuid::new_v4().to_string(),
        app.read_conversation(conversation).unwrap().message_version,
        &message.id,
        None,
        dependency,
    )
    .unwrap()
}
pub(super) fn new_conversation(app: &Workbench, spec: &str, text: &str) -> String {
    let draft = app
        .start_chat_draft(spec, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Queued request", text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id
}
fn unpause_without_dispatch(app: &Workbench, id: &str) {
    // Paused admissions may still have an exiting dispatcher. Join it before manually stepping
    // the queue so test scheduling cannot race the background lifetime that admission created.
    app.scheduling.stop_and_join().unwrap();
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE editing_specs SET paused=0 WHERE specification_id=?1",
            [id],
        )
        .unwrap();
}

fn remove_admission_time(fixture: &ProposalFixture, run_id: &str) {
    let db = fixture.database();
    let input: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [run_id],
            |row| row.get(0),
        )
        .unwrap();
    let mut input: serde_json::Value = serde_json::from_str(&input).unwrap();
    input.as_object_mut().unwrap().remove("submitted_at");
    let input = serde_json::to_string(&input).unwrap();
    db.execute(
        "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
        params![run_id, input, crate::files::digest(input.as_bytes())],
    )
    .unwrap();
}

#[test]
fn scheduling_activity_retains_legacy_deleted_discussion_with_unknown_time() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let legacy = enqueue(&app, &fixture.conversation_id, None);
    remove_admission_time(&fixture, &legacy.run_id);
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(initial.jobs[0].submitted_at.is_some());
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Retain another activity row",
    );
    let current = enqueue(&app, &other, None);
    let preview = app
        .preview_discussion_deletion(&fixture.conversation_id)
        .unwrap();
    app.delete_discussion(&fixture.conversation_id, &preview.revision_token)
        .unwrap();

    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let deleted = activity
        .jobs
        .iter()
        .find(|job| job.job_id == legacy.run_id)
        .unwrap();
    assert_eq!(deleted.submitted_at, None);
    assert_eq!(deleted.instruction, initial.jobs[0].instruction);
    assert!(
        activity
            .jobs
            .iter()
            .find(|job| job.job_id == current.run_id)
            .unwrap()
            .submitted_at
            .is_some()
    );
    assert_eq!(
        app.agent_run(&legacy.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    drop(app);
    assert_eq!(
        fixture
            .app()
            .editing_activity(&fixture.specification_id)
            .unwrap()
            .jobs
            .iter()
            .find(|job| job.job_id == legacy.run_id)
            .unwrap()
            .submitted_at,
        None
    );
}

#[test]
fn scheduling_activity_refuses_missing_legacy_time_for_live_discussion() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let legacy = enqueue(&app, &fixture.conversation_id, None);
    remove_admission_time(&fixture, &legacy.run_id);
    fixture.database().execute(
        "DELETE FROM message_versions WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
        [&fixture.conversation_id],
    ).unwrap();
    assert!(matches!(
        app.editing_activity(&fixture.specification_id),
        Err(WorkbenchError::RecoveryRequired(message)) if message.contains("recorded submission time")
    ));
}

#[test]
fn scheduling_history_preserves_admission_order_and_time_after_queue_reordering() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let second = enqueue(
        &app,
        &new_conversation(&app, &fixture.specification_id, "Second instruction"),
        None,
    );
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(initial.jobs[0].submission_order < initial.jobs[1].submission_order);
    assert!(
        initial.jobs[0]
            .submitted_at
            .as_ref()
            .is_some_and(|time| !time.is_empty())
    );
    let reordered = app
        .reorder_editing_queue(
            &fixture.specification_id,
            initial.revision,
            vec![second.run_id.clone(), first.run_id.clone()],
        )
        .unwrap();
    assert_eq!(reordered.jobs[0].job_id, second.run_id);
    assert_eq!(reordered.jobs[1].submitted_at, initial.jobs[0].submitted_at);
    assert_eq!(
        reordered.jobs[1].submission_order,
        initial.jobs[0].submission_order
    );
    drop(app);
    let restored = fixture
        .app()
        .editing_activity(&fixture.specification_id)
        .unwrap();
    assert_eq!(restored.jobs[0].submitted_at, initial.jobs[1].submitted_at);
    assert_eq!(
        restored.jobs[0].submission_order,
        initial.jobs[1].submission_order
    );
}

#[test]
fn scheduling_idle_mode_switch_activates_without_restart_in_existing_instances() {
    let fixture = ProposalFixture::new();
    let old = fixture.app();
    let initial = old.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(initial.effective_mode, EditingMode::ParallelSessions);
    let selected = old
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SequentialSessions,
            initial.revision,
        )
        .unwrap();
    assert_eq!(selected.effective_mode, EditingMode::SequentialSessions);
    assert!(!selected.mode_change_pending);
    assert!(!selected.paused);
    let reverted = old
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::ParallelSessions,
            selected.revision,
        )
        .unwrap();
    assert!(!reverted.mode_change_pending);
    old.select_editing_mode(
        &fixture.specification_id,
        EditingMode::SingleWorker,
        reverted.revision,
    )
    .unwrap();
    let old_generation = generation(&old.writer().unwrap(), &fixture.specification_id).unwrap();
    drop(old);
    let new = fixture.app();
    let current = new.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(current.effective_mode, EditingMode::SingleWorker);
    assert!(!current.paused);
    assert!(!current.mode_change_pending);
    assert_eq!(old_generation, current.generation);
    assert_eq!(
        new.writer()
            .unwrap()
            .store
            .connection
            .query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn scheduling_mode_switch_preserves_waiting_jobs_and_blocks_only_new_editing_input() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let original = app.editing_activity(&fixture.specification_id).unwrap();
    let selected = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SequentialSessions,
            original.revision,
        )
        .unwrap();
    assert!(selected.mode_change_pending);
    assert_eq!(selected.effective_mode, EditingMode::SingleWorker);
    assert_eq!(selected.generation, original.generation);
    assert_eq!(selected.jobs[0].instruction, original.jobs[0].instruction);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "New editing input waits for the selected mode",
    );
    let trigger = app.latest_human_message(&other).unwrap().unwrap();
    let version = app.read_conversation(&other).unwrap().message_version;
    assert!(matches!(
        app.begin_agent_action(&other, &uuid::Uuid::new_v4().to_string(), version, &trigger.id, AgentActionIntent::RequestEdit, None),
        Err(WorkbenchError::ModeChangePending(message)) if message.contains("existing editing requests")
    ));
    let ask = app
        .begin_agent_action(
            &other,
            &uuid::Uuid::new_v4().to_string(),
            version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    action_tests::await_terminal(&app, &ask.run_id);
    let revised_id = uuid::Uuid::new_v4().to_string();
    let revised = app
        .revise_queued_edit(
            &first.run_id,
            selected.jobs[0].version,
            selected.revision,
            &revised_id,
            "Finish this revised existing request",
            None,
        )
        .unwrap();
    assert_eq!(revised.effective_mode, EditingMode::SingleWorker);
    assert!(revised.mode_change_pending);
    let waiting = revised
        .jobs
        .iter()
        .find(|job| job.job_id == revised_id)
        .unwrap();
    assert_eq!(waiting.mode, EditingMode::SingleWorker);
    app.cancel_queued_edit(&waiting.job_id, waiting.version)
        .unwrap();
    let activated = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activated.mode_change_pending);
    assert_eq!(activated.effective_mode, EditingMode::SequentialSessions);
    assert_eq!(activated.generation, original.generation + 1);
    assert!(activated.paused, "mode changes do not resume paused queues");
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        b"# Original\r\nCaf\xc3\xa9 \xf0\x9f\x9a\x80\r\n"
    );
}

#[test]
fn scheduling_pending_mode_preserves_parallel_review_through_restart_and_acceptance() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    let pending = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SingleWorker,
            initial.revision,
        )
        .unwrap();
    assert!(pending.mode_change_pending);
    assert_eq!(pending.effective_mode, EditingMode::ParallelSessions);
    assert_eq!(pending.generation, initial.generation);
    require_source_authority(&app.writer().unwrap().store.connection, &fixture.run_id).unwrap();
    drop(app);
    let app = fixture.app();
    let pending = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(pending.mode_change_pending);
    assert_eq!(pending.effective_mode, EditingMode::ParallelSessions);
    fixture.accept(&app, &proposal).unwrap();
    let activated = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activated.mode_change_pending);
    assert_eq!(activated.effective_mode, EditingMode::SingleWorker);
    assert_eq!(activated.generation, initial.generation + 1);
    assert_eq!(
        app.read_proposal(&proposal.summary.proposal_id)
            .unwrap()
            .summary
            .status,
        crate::review::ProposalStatus::Accepted
    );
}

#[test]
fn scheduling_pending_queue_mode_survives_reopen_and_can_be_cancelled_without_rewriting_jobs() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let run = enqueue(&app, &fixture.conversation_id, None);
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    app.select_editing_mode(
        &fixture.specification_id,
        EditingMode::SequentialSessions,
        initial.revision,
    )
    .unwrap();
    drop(app);
    let app = fixture.app();
    let pending = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(pending.mode_change_pending);
    assert_eq!(pending.effective_mode, EditingMode::SingleWorker);
    assert_eq!(pending.generation, initial.generation);
    assert!(pending.paused);
    let job = pending
        .jobs
        .iter()
        .find(|job| job.job_id == run.run_id)
        .unwrap();
    let reverted = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SingleWorker,
            pending.revision,
        )
        .unwrap();
    assert!(!reverted.mode_change_pending);
    assert_eq!(reverted.generation, initial.generation);
    let retained = reverted
        .jobs
        .iter()
        .find(|entry| entry.job_id == job.job_id)
        .unwrap();
    assert_eq!(
        (retained.version, retained.mode, retained.state),
        (job.version, job.mode, job.state)
    );
    assert_eq!(retained.instruction, job.instruction);
}

#[test]
fn scheduling_running_edit_keeps_source_generation_until_terminal_settlement() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    let pending = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SequentialSessions,
            initial.revision,
        )
        .unwrap();
    assert!(pending.mode_change_pending);
    assert_eq!(pending.generation, initial.generation);
    require_source_authority(&app.writer().unwrap().store.connection, &run.run_id).unwrap();
    run.status = AgentRunStatus::Completed;
    let state = app.writer().unwrap();
    persistence::save(&state.store.connection, &run).unwrap();
    settle_mode_transition(&state.store, &fixture.specification_id).unwrap();
    drop(state);
    let activated = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activated.mode_change_pending);
    assert_eq!(activated.effective_mode, EditingMode::SequentialSessions);
}

#[test]
fn scheduling_mode_switch_preserves_a_claim_between_queue_and_provider_admission() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let run = enqueue(&app, &fixture.conversation_id, None);
    app.scheduling.stop_and_join().unwrap();
    fixture
        .database()
        .execute(
            "UPDATE editing_jobs SET state='Running' WHERE id=?1",
            [&run.run_id],
        )
        .unwrap();
    let claimed = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(claimed.jobs[0].run.status, AgentRunStatus::Queued);
    let pending = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::SequentialSessions,
            claimed.revision,
        )
        .unwrap();
    assert!(pending.mode_change_pending);
    assert_eq!(pending.effective_mode, EditingMode::SingleWorker);
    assert_eq!(pending.generation, claimed.generation);
    assert_eq!(pending.jobs[0].state, EditingJobState::Running);
}
#[test]
fn scheduling_receipt_retry_freezes_input_and_waiting_jobs_hold_no_capacity() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let identity = app.agent_action(&first.run_id).unwrap();
    action_tests::reply(
        &app,
        &fixture.conversation_id,
        "Do not include this later message in the queued input",
    );
    let retry = app
        .enqueue_editing_action(
            &fixture.conversation_id,
            &first.run_id,
            first.captured_message_version,
            &identity.trigger_message_id,
            None,
            None,
        )
        .unwrap();
    assert_eq!(retry.run_id, first.run_id);
    let state = app.writer().unwrap();
    let frozen = persistence::admission(&state.store.connection, &first.run_id).unwrap();
    assert_eq!(frozen.instruction().unwrap(), "Suggest exact changes");
    assert!(
        !serde_json::to_string(&frozen)
            .unwrap()
            .contains("Do not include this later message")
    );
    assert_eq!(
        state
            .store
            .connection
            .query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(state);
    let rows = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(rows.jobs.len(), 1);
    assert!(rows.paused);
    assert!(
        app.cancel_queued_edit(&first.run_id, rows.jobs[0].version + 1)
            .is_err()
    );
    app.cancel_queued_edit(&first.run_id, rows.jobs[0].version)
        .unwrap();
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn scheduling_dependencies_reject_inverted_order_and_specifications_are_independent() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let conversation = new_conversation(
        &app,
        &fixture.specification_id,
        "Update examples after the first result",
    );
    let second = enqueue(&app, &conversation, Some(&first.run_id));
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(
        app.reorder_editing_queue(
            &fixture.specification_id,
            view.revision,
            vec![second.run_id.clone(), first.run_id.clone()]
        )
        .is_err()
    );
    let other = fixture.root.join("another-spec");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("README.md"), "# Other\n").unwrap();
    let spec = app.open_specification(other.to_str().unwrap()).unwrap();
    assert_eq!(
        app.editing_activity(&spec.id).unwrap().effective_mode,
        EditingMode::ParallelSessions
    );
    assert_eq!(
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .jobs
            .len(),
        2
    );
    assert!(app.editing_activity(&spec.id).unwrap().jobs.is_empty());
}
#[test]
fn scheduling_dispatch_captures_predecessor_saved_source_and_waits_for_full_review() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let second_chat = new_conversation(&app, &fixture.specification_id, "Inspect the saved result");
    let second = enqueue(&app, &second_chat, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    let mut run = action_tests::await_terminal(&app, &first.run_id);
    assert!(matches!(run.capture, AgentCaptureState::Ready { .. }));
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    let output=output::CompletedOutput::parse(&serde_json::json!({"answer":"Proposed first change","proposal":{"rationale":"Update title","predecessor_id":null,"edits":[{"relative_path":"README.md","expected_revision":crate::files::digest(b"# Original\r\nCaf\xc3\xa9 \xf0\x9f\x9a\x80\r\n"),"after_source":"# First saved result\r\nCafé 🚀\r\n"}]}}).to_string()).unwrap();
    output::commit(&app.core, &run, &output).unwrap();
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    let proposal = app.agent_run_proposal(&first.run_id).unwrap().unwrap();
    app.accept_proposal(
        &proposal.proposal_id,
        &proposal.group_digest,
        &proposal.base_revision,
    )
    .unwrap();
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    let second = action_tests::await_terminal(&app, &second.run_id);
    let captured = fixture
        .root
        .join("state/agent-runs")
        .join(&second.run_id)
        .join("capture/specification/README.md");
    assert_eq!(
        std::fs::read_to_string(captured).unwrap(),
        "# First saved result\r\nCafé 🚀\r\n"
    );
}
#[test]
fn scheduling_single_worker_includes_origin_history_and_keeps_ask_context_separate() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    action_tests::reply(&app, &fixture.conversation_id, "Exact worker instruction");
    let job = enqueue(&app, &fixture.conversation_id, None);
    let state = app.writer().unwrap();
    let frozen = persistence::admission(&state.store.connection, &job.run_id).unwrap();
    let value = serde_json::to_value(&frozen).unwrap();
    assert_eq!(value["manifest"]["messages"].as_array().unwrap().len(), 2);
    assert_eq!(frozen.instruction().unwrap(), "Exact worker instruction");
    let context = worker_context(&state, &job.run_id, &frozen.configuration)
        .unwrap()
        .unwrap();
    assert_ne!(context, job.context_id);
    assert_eq!(
        state
            .store
            .connection
            .query_row(
                "SELECT COUNT(*) FROM agent_contexts WHERE conversation_id=?1",
                [&fixture.conversation_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}

#[test]
fn scheduling_revision_preserves_original_input_and_prerequisites_atomically() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let chat = new_conversation(&app, &fixture.specification_id, "Use first result");
    let second = enqueue(&app, &chat, Some(&first.run_id));
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    let replacement = uuid::Uuid::new_v4().to_string();
    assert!(
        app.revise_queued_edit(
            &first.run_id,
            view.jobs[0].version,
            view.revision + 1,
            &replacement,
            "Explicit revision",
            None
        )
        .is_err()
    );
    let view = app
        .revise_queued_edit(
            &first.run_id,
            view.jobs[0].version,
            view.revision,
            &replacement,
            "Explicit revision",
            None,
        )
        .unwrap();
    let original = view.jobs.iter().find(|j| j.job_id == first.run_id).unwrap();
    assert_eq!(original.instruction, "Suggest exact changes");
    assert_eq!(original.state, EditingJobState::Skipped);
    let new = view.jobs.iter().find(|j| j.job_id == replacement).unwrap();
    assert_eq!(new.instruction, "Explicit revision");
    assert_eq!(new.state, EditingJobState::Queued);
    assert_eq!(
        view.jobs
            .iter()
            .find(|j| j.job_id == second.run_id)
            .unwrap()
            .requires_job_id
            .as_deref(),
        Some(replacement.as_str())
    );
    assert!(
        app.cancel_queued_edit(&first.run_id, original.version - 1)
            .is_err()
    );
    assert_eq!(
        app.list_messages(&fixture.conversation_id, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn scheduling_waiting_receipts_survive_cleanup_and_read_only_restarts() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let job = enqueue(&app, &fixture.conversation_id, None);
    drop(app);
    let app = fixture.app();
    assert!(
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .paused
    );
    let frozen =
        persistence::admission(&app.writer().unwrap().store.connection, &job.run_id).unwrap();
    assert_eq!(frozen.instruction().unwrap(), "Suggest exact changes");
    assert_eq!(
        app.agent_run(&job.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    assert_eq!(
        fixture
            .database()
            .query_row("SELECT COUNT(*) FROM agent_reservations", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn scheduling_clean_merge_preserves_current_changes_and_identical_results_make_no_revision() {
    for identical in [false, true] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let proposal = fixture.propose(&app);
        if identical {
            std::fs::write(
                fixture.root.join("spec/README.md"),
                "# Revised\r\nCafé 🚀\r\n",
            )
            .unwrap();
            std::fs::write(fixture.root.join("spec/rules.yaml"), "enabled: true\n").unwrap();
        } else {
            std::fs::write(
                fixture.root.join("spec/README.md"),
                "# Original\r\nCafé 🚀\r\nIndependent addition\r\n",
            )
            .unwrap();
        }
        let satisfied = crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            ConflictPolicy::CleanMerge,
        )
        .unwrap();
        assert_eq!(
            satisfied == crate::review::AutomaticApplication::AlreadySatisfied,
            identical
        );
        assert_eq!(
            std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
            if identical {
                "# Revised\r\nCafé 🚀\r\n"
            } else {
                "# Revised\r\nCafé 🚀\r\nIndependent addition\r\n"
            }
        );
        assert_eq!(
            fixture
                .database()
                .query_row("SELECT COUNT(*) FROM source_operations", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            if identical { 0 } else { 1 }
        );
        assert_eq!(
            app.read_proposal(&proposal.summary.proposal_id)
                .unwrap()
                .summary
                .status,
            crate::review::ProposalStatus::Accepted
        );
    }
}

#[test]
fn automatic_application_reports_a_filesystem_fault_apart_from_an_edit_conflict() {
    use crate::journal::{Phase, StepKind, faults};
    use std::os::unix::fs::PermissionsExt;
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let specification = fixture.root.join("spec");
    // The staging directory cannot be created: a permission fault, not an edit of an affected file.
    let locked = specification.clone();
    let fault = faults::arm_action(
        app.data_directory(),
        StepKind::StagingIntent,
        Phase::AfterRecord,
        1,
        move || std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap(),
    );
    let outcome = crate::review::apply_agent_proposal_with_policy(
        &app.core,
        &proposal.summary.proposal_id,
        None,
        ConflictPolicy::CleanMerge,
    );
    std::fs::set_permissions(&specification, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(fault.fired());
    assert!(
        matches!(
            outcome,
            Ok(crate::review::AutomaticApplication::StoppedOnError(_))
        ),
        "{outcome:?}"
    );
    assert_eq!(
        std::fs::read_to_string(specification.join("README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n",
        "no file changed"
    );
}

#[test]
fn scheduling_only_bounded_correspondence_failures_authorize_reconciliation() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Competing title\r\nCafé 🚀\r\n",
    )
    .unwrap();
    assert!(
        crate::review::permits_agent_reconciliation(&app.core, &proposal.summary.proposal_id)
            .unwrap()
    );
    assert!(
        crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            None,
            ConflictPolicy::CleanMerge
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    std::fs::write(fixture.root.join("spec/README.md"), [0xff, 0x00]).unwrap();
    assert!(
        !crate::review::permits_agent_reconciliation(&app.core, &proposal.summary.proposal_id)
            .unwrap()
    );
    std::fs::remove_file(fixture.root.join("spec/README.md")).unwrap();
    assert!(
        !crate::review::permits_agent_reconciliation(&app.core, &proposal.summary.proposal_id)
            .unwrap()
    );
}

#[test]
fn scheduling_uncertain_worker_context_requires_explicit_fresh_request() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let job = enqueue(&app, &fixture.conversation_id, None);
    let state = app.writer().unwrap();
    let mut input = persistence::admission(&state.store.connection, &job.run_id).unwrap();
    let context = worker_context(&state, &job.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    state
        .store
        .connection
        .execute(
            "INSERT INTO agent_continuity(context_id,pending_run_id) VALUES(?1,?2)",
            params![context, job.run_id],
        )
        .unwrap();
    input.configuration.model = "different model".into();
    assert!(worker_context(&state, &job.run_id, &input.configuration).is_err());
    drop(state);
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    app.next_worker_context(&fixture.specification_id, view.revision, false)
        .unwrap();
    let next = enqueue(&app, &fixture.conversation_id, None);
    let state = app.writer().unwrap();
    let input = persistence::admission(&state.store.connection, &next.run_id).unwrap();
    let fresh = worker_context(&state, &next.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    assert_ne!(context, fresh);
}

#[test]
fn scheduling_reconciliation_is_one_fresh_attempt_and_rejects_scope_expansion() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    app.save_editing_options(EditingOptions {
        conflict_policy: ConflictPolicy::ReconcileOverlap,
        ..EditingOptions::default()
    })
    .unwrap();
    app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
        automatically_apply: true,
    })
    .unwrap();
    let job = enqueue(&app, &fixture.conversation_id, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    let mut run = action_tests::await_terminal(&app, &job.run_id);
    app.stop_all_agents().unwrap();
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Competing title\r\nCafé 🚀\r\n",
    )
    .unwrap();
    let output=output::CompletedOutput::parse(&serde_json::json!({"answer":"Original proposal","proposal":{"rationale":"Change title","predecessor_id":null,"edits":[{"relative_path":"README.md","expected_revision":crate::files::digest(b"# Original\r\nCaf\xc3\xa9 \xf0\x9f\x9a\x80\r\n"),"after_source":"# Requested title\r\nCafé 🚀\r\n"}]}}).to_string()).unwrap();
    output::commit(&app.core, &run, &output).unwrap();
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Failed
    );
    super::super::reconciliation::execute(&app.core, &run, &Cancellation::new()).unwrap();
    super::super::reconciliation::execute(&app.core, &run, &Cancellation::new()).unwrap();
    let db = fixture.database();
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM agent_reconciliation_requests",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    let replacement: String = db
        .query_row(
            "SELECT run_id FROM agent_reconciliation_requests",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let original_proposal: String = db
        .query_row(
            "SELECT proposal_id FROM agent_reconciliation_requests",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut child = app.agent_run(&replacement).unwrap();
    assert_ne!(child.context_id, run.context_id);
    assert_eq!(
        std::fs::read_to_string(
            fixture
                .root
                .join("state/agent-runs")
                .join(&replacement)
                .join("capture/specification/README.md")
        )
        .unwrap(),
        "# Competing title\r\nCafé 🚀\r\n"
    );
    let manifest: String = db
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&replacement],
            |r| r.get(0),
        )
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(
        manifest["reconciliation"]["eligible_paths"],
        serde_json::json!(["README.md"])
    );
    assert_eq!(manifest["conflict_policy"], "CleanMerge");
    child.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &child).unwrap();
    let expanded=output::CompletedOutput::parse(&serde_json::json!({"answer":"Invalid expansion","reconciliation_decision":"Compatible","proposal":{"rationale":"Expands scope","predecessor_id":original_proposal,"edits":[{"relative_path":"rules.yaml","expected_revision":crate::files::digest(b"enabled: false\n"),"after_source":"enabled: true\n"}]}}).to_string()).unwrap();
    assert!(output::commit(&app.core, &child, &expanded).is_err());
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    let clarify=output::CompletedOutput::parse(&serde_json::json!({"answer":"Which title must remain?","proposal":null,"reconciliation_decision":"NeedsClarification"}).to_string()).unwrap();
    output::commit(&app.core, &child, &clarify).unwrap();
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    let job = view.jobs.iter().find(|j| j.job_id == run.run_id).unwrap();
    assert_eq!(
        settlement(&app.writer().unwrap(), job).unwrap(),
        EditingJobState::NeedsClarification
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Competing title\r\nCafé 🚀\r\n"
    );
}

#[test]
fn scheduling_partial_review_and_rejection_retain_saved_subset_and_block_dependents() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let chat = new_conversation(&app, &fixture.specification_id, "Depend on complete result");
    let second = enqueue(&app, &chat, Some(&first.run_id));
    unpause_without_dispatch(&app, &fixture.specification_id);
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    let mut run = action_tests::await_terminal(&app, &first.run_id);
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    let output=output::CompletedOutput::parse(&serde_json::json!({"answer":"Review both files","proposal":{"rationale":"Complete result requires both changes","predecessor_id":null,"edits":fixture.edits()}}).to_string()).unwrap();
    output::commit(&app.core, &run, &output).unwrap();
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    let proposal = app.agent_run_proposal(&first.run_id).unwrap().unwrap();
    let preview = app.preview_proposal(&proposal.proposal_id).unwrap();
    let block = &preview.files[0].blocks[0];
    app.accept_proposal_block(
        &proposal.proposal_id,
        &proposal.group_digest,
        &proposal.base_revision,
        preview.acceptance_digest.as_deref().unwrap(),
        &preview.files[0].relative_path,
        &block.id,
    )
    .unwrap();
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    let revision = app
        .editing_activity(&fixture.specification_id)
        .unwrap()
        .revision;
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    assert_eq!(
        revision,
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .revision,
        "waiting review must not invalidate controls on every poll"
    );
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    app.reject_proposal(
        &proposal.proposal_id,
        &proposal.group_digest,
        &proposal.base_revision,
    )
    .unwrap();
    assert!(
        !app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Revised\r\nCafé 🚀\r\n"
    );
    let receipt: String = fixture
        .database()
        .query_row(
            "SELECT receipt FROM editing_worker_receipts WHERE job_id=?1",
            [&first.run_id],
            |r| r.get(0),
        )
        .unwrap();
    let receipt: serde_json::Value = serde_json::from_str(&receipt).unwrap();
    assert_eq!(receipt["source_operations"].as_array().unwrap().len(), 1);
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    app.resume_editing_queue(&fixture.specification_id, view.revision, true)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued,
        "explicit continuation cannot fulfill a required source result"
    );
}

#[test]
fn scheduling_final_source_admission_refuses_cancellation_and_obsolete_generations() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let proposal = fixture.propose(&app);
    let db = fixture.database();
    db.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id,cancel_requested) VALUES(?1,?2,?3,'cancelled-owner',1)",params![fixture.run_id,fixture.conversation_id,fixture.specification_id]).unwrap();
    assert!(
        crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            Some(&fixture.run_id),
            ConflictPolicy::CleanMerge
        )
        .is_err()
    );
    db.execute("DELETE FROM agent_reservations", []).unwrap();
    db.execute("UPDATE editing_specs SET generation=generation+1", [])
        .unwrap();
    assert!(
        crate::review::apply_agent_proposal_with_policy(
            &app.core,
            &proposal.summary.proposal_id,
            Some(&fixture.run_id),
            ConflictPolicy::CleanMerge
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n"
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM source_operations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn scheduling_run_now_retains_frozen_input_and_replays_while_another_edit_is_active() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Run this frozen instruction now",
    );
    let second = enqueue(&app, &other, None);
    app.scheduling.stop_and_join().unwrap();
    let frozen: String = fixture
        .database()
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&second.run_id],
            |r| r.get(0),
        )
        .unwrap();
    let (paused, pause) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    capture::AFTER_SOURCE_COPY.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            paused.send(()).unwrap();
            released
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        }))
    });
    unpause_without_dispatch(&app, &fixture.specification_id);
    app.dispatch_editing_head(&fixture.specification_id)
        .unwrap();
    pause
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    hold_queue(&app, &fixture.specification_id, activity.revision);
    action_tests::reply(
        &app,
        &other,
        "Later text must not replace the frozen instruction",
    );
    fixture.database().execute("UPDATE agent_settings SET configuration=json_set(configuration,'$.model','changed-after-queueing')",[]).unwrap();
    assert!(app.run_queued_edit_now(&second.run_id, 1).is_err());
    let admitted = app.run_queued_edit_now(&second.run_id, 0).unwrap();
    assert_eq!(admitted.run_id, second.run_id);
    assert_eq!(admitted.requested_model, second.requested_model);
    assert!(app.agent_run(&first.run_id).unwrap().status.is_active());
    let terminal = action_tests::await_terminal(&app, &second.run_id);
    assert!(matches!(terminal.capture, AgentCaptureState::Ready { .. }));
    assert_eq!(
        app.run_queued_edit_now(&second.run_id, 0).unwrap().run_id,
        second.run_id
    );
    assert!(app.run_queued_edit_now(&second.run_id, 1).is_err());
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(activity.paused);
    assert_eq!(activity.jobs[1].mode, EditingMode::ParallelSessions);
    assert_eq!(
        activity.jobs[1].instruction,
        "Run this frozen instruction now"
    );
    let db = fixture.database();
    assert_retained_dispatch_authority(&db, &second.run_id, &frozen);
    assert_eq!(db.query_row("SELECT COUNT(*) FROM editing_context_events WHERE run_id=?1 AND kind LIKE 'Queued request explicitly started in parallel%'",[&second.run_id],|r|r.get::<_,i64>(0)).unwrap(),1);
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM agent_captures WHERE run_id=?1",
            [&second.run_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    release.send(()).unwrap();
    action_tests::await_terminal(&app, &first.run_id);
}

#[test]
fn scheduling_run_now_refuses_ineligible_or_unavailable_admission_without_changing_queue() {
    for refusal in [
        "worker",
        "dependency",
        "running",
        "pending",
        "stale",
        "same-chat",
        "capacity",
        "source",
    ] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(
            &fixture,
            if refusal == "worker" {
                EditingMode::SingleWorker
            } else {
                EditingMode::SequentialSessions
            },
        );
        let first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(
            &app,
            &fixture.specification_id,
            "Retain queued input on refusal",
        );
        let run = enqueue(
            &app,
            &other,
            if refusal == "dependency" {
                Some(&first.run_id)
            } else {
                None
            },
        );
        app.scheduling.stop_and_join().unwrap();
        let db = fixture.database();
        let mut leases = Vec::new();
        match refusal {
            "running" => {
                db.execute(
                    "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                    [&run.run_id],
                )
                .unwrap();
            }
            "pending" => {
                let a = app.editing_activity(&fixture.specification_id).unwrap();
                app.select_editing_mode(
                    &fixture.specification_id,
                    EditingMode::SingleWorker,
                    a.revision,
                )
                .unwrap();
            }
            "same-chat" | "capacity" => {
                let count = if refusal == "capacity" { 4 } else { 1 };
                for i in 0..count {
                    let conversation = if i == 0 {
                        other.clone()
                    } else {
                        new_conversation(&app, &fixture.specification_id, "Hold capacity")
                    };
                    let reserved = enqueue(&app, &conversation, None);
                    app.scheduling.stop_and_join().unwrap();
                    let lease = crate::agent::ownership::RunLease::acquire(
                        &fixture.root.join("state"),
                        &reserved.run_id,
                    )
                    .unwrap()
                    .unwrap();
                    let mut active = reserved.clone();
                    active.status = AgentRunStatus::Running;
                    persistence::save(&db, &active).unwrap();
                    db.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)",params![reserved.run_id,conversation,fixture.specification_id,lease.token]).unwrap();
                    leases.push(lease);
                }
            }
            "source" => {
                let proposal = fixture.propose(&app);
                fixture.accept(&app, &proposal).unwrap();
                let operation: String = db
                    .query_row("SELECT id FROM source_operations", [], |r| r.get(0))
                    .unwrap();
                db.execute(
                    "INSERT INTO source_reservations VALUES(?1,?2)",
                    params![fixture.specification_id, operation],
                )
                .unwrap();
            }
            _ => {}
        }
        let before: (String, String, i64) = db
            .query_row(
                "SELECT mode,state,version FROM editing_jobs WHERE id=?1",
                [&run.run_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let revision: i64 = db
            .query_row("SELECT revision FROM editing_specs", [], |r| r.get(0))
            .unwrap();
        assert!(
            app.run_queued_edit_now(&run.run_id, if refusal == "stale" { 1 } else { 0 })
                .is_err(),
            "{refusal}"
        );
        assert_eq!(
            db.query_row(
                "SELECT mode,state,version FROM editing_jobs WHERE id=?1",
                [&run.run_id],
                |r| Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?
                ))
            )
            .unwrap(),
            before,
            "{refusal}"
        );
        assert_eq!(
            db.query_row("SELECT revision FROM editing_specs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            revision,
            "{refusal}"
        );
        assert_eq!(db.query_row("SELECT COUNT(*) FROM editing_context_events WHERE run_id=?1 AND kind LIKE 'Queued request explicitly started in parallel%'",[&run.run_id],|r|r.get::<_,i64>(0)).unwrap(),0,"{refusal}");
        assert!(
            !fixture
                .root
                .join("state/agent-runs")
                .join(&run.run_id)
                .exists(),
            "{refusal}"
        );
    }
}

#[test]
fn scheduling_run_now_parallel_review_does_not_block_independent_queue_and_retains_dependencies() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Independent queued request",
    );
    let independent = enqueue(&app, &other, None);
    let dependent_chat = new_conversation(
        &app,
        &fixture.specification_id,
        "Depends on accepted bypass result",
    );
    let dependent = enqueue(&app, &dependent_chat, Some(&first.run_id));
    app.scheduling.stop_and_join().unwrap();
    app.run_queued_edit_now(&first.run_id, 0).unwrap();
    let mut run = action_tests::await_terminal(&app, &first.run_id);
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    let result=output::CompletedOutput::parse(&serde_json::json!({"answer":"Proposed bypass change","proposal":{"rationale":"Update title","predecessor_id":null,"edits":[{"relative_path":"README.md","expected_revision":crate::files::digest("# Original\r\nCafé 🚀\r\n".as_bytes()),"after_source":"# Bypassed result\r\nCafé 🚀\r\n"}]}}).to_string()).unwrap();
    output::commit(&app.core, &run, &result).unwrap();
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert!(matches!(
        action_tests::await_terminal(&app, &independent.run_id).capture,
        AgentCaptureState::Ready { .. }
    ));
    fixture
        .database()
        .execute(
            "UPDATE editing_jobs SET state='Skipped' WHERE id=?1",
            [&independent.run_id],
        )
        .unwrap();
    assert!(
        !app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert_eq!(
        app.agent_run(&dependent.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    let proposal = app.agent_run_proposal(&first.run_id).unwrap().unwrap();
    app.accept_proposal(
        &proposal.proposal_id,
        &proposal.group_digest,
        &proposal.base_revision,
    )
    .unwrap();
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT state FROM editing_jobs WHERE id=?1",
                [&first.run_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "Applied"
    );
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert!(matches!(
        action_tests::await_terminal(&app, &dependent.run_id).capture,
        AgentCaptureState::Ready { .. }
    ));
    assert_eq!(
        std::fs::read_to_string(
            fixture
                .root
                .join("state/agent-runs")
                .join(&dependent.run_id)
                .join("capture/specification/README.md")
        )
        .unwrap(),
        "# Bypassed result\r\nCafé 🚀\r\n"
    );
}

#[test]
fn scheduling_run_now_paused_cancellation_and_recovery_settle_without_replay() {
    for cancelled in [true, false] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let run = enqueue(&app, &fixture.conversation_id, None);
        app.scheduling.stop_and_join().unwrap();
        let (paused, pause) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        capture::AFTER_SOURCE_COPY.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                paused.send(()).unwrap();
                released
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
                assert!(cancelled, "Injected owner interruption after source copy");
            }))
        });
        app.run_queued_edit_now(&run.run_id, 0).unwrap();
        pause
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let a = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(
            app.select_editing_mode(
                &fixture.specification_id,
                EditingMode::SingleWorker,
                a.revision
            )
            .unwrap()
            .mode_change_pending
        );
        if cancelled {
            fixture
                .database()
                .execute(
                    "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                    [&run.run_id],
                )
                .unwrap();
        }
        release.send(()).unwrap();
        if cancelled {
            // Stopping only signals the worker (T4.6); wait for it to settle before reading.
            app.stop_agent(&run.run_id).unwrap();
            assert!(
                app.wait_for_agents_to_stop(std::time::Duration::from_secs(10))
                    .unwrap()
            );
        } else {
            let owner = app
                .agents
                .active
                .lock()
                .unwrap()
                .remove(&run.run_id)
                .unwrap();
            assert!(owner.worker.join().is_err());
            let state = app.writer().unwrap();
            persistence::recover(&state.store).unwrap();
            settle_mode_transition(&state.store, &fixture.specification_id).unwrap();
        }
        let a = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(a.paused);
        assert_eq!(
            a.jobs[0].state,
            if cancelled {
                EditingJobState::Cancelled
            } else {
                EditingJobState::RecoveryRequired
            }
        );
        assert_eq!(a.mode_change_pending, !cancelled);
        assert_eq!(
            fixture
                .database()
                .query_row(
                    "SELECT state FROM editing_jobs WHERE id=?1",
                    [&run.run_id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
            if cancelled {
                "Cancelled"
            } else {
                "RecoveryRequired"
            }
        );
        drop(app);
        let app = fixture.app();
        assert!(!app.agent_run(&run.run_id).unwrap().status.is_active());
        assert_eq!(
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .mode_change_pending,
            !cancelled
        );
    }
}

#[test]
fn scheduling_session_update_preserves_order_history_dependencies_and_latest_authority() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(&app, &fixture.specification_id, "Other queued session");
        let second = enqueue(&app, &other, Some(&first.run_id));
        app.scheduling.stop_and_join().unwrap();
        let db = fixture.database();
        let original: String = db
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&first.run_id],
                |r| r.get(0),
            )
            .unwrap();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Update this waiting session in place",
        );
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: true,
        })
        .unwrap();
        let revision = app
            .editing_queue_revision(&fixture.specification_id)
            .unwrap();
        let latest = enqueue(&app, &fixture.conversation_id, None);
        app.scheduling.stop_and_join().unwrap();
        assert!(
            app.editing_queue_revision(&fixture.specification_id)
                .unwrap()
                > revision
        );
        assert_eq!(
            db.query_row(
                "SELECT ordinal FROM editing_jobs WHERE id=?1",
                [&latest.run_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.query_row(
                "SELECT ordinal FROM editing_jobs WHERE id=?1",
                [&second.run_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
        assert_eq!(
            db.query_row(
                "SELECT COUNT(*) FROM editing_jobs WHERE conversation_id=?1 AND state='Queued'",
                [&fixture.conversation_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.query_row(
                "SELECT requires_job_id FROM editing_jobs WHERE id=?1",
                [&second.run_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            latest.run_id
        );
        assert_eq!(
            db.query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&first.run_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            original
        );
        assert_eq!(
            app.agent_run(&first.run_id).unwrap().status,
            AgentRunStatus::Stopped
        );
        let frozen = persistence::admission(&db, &latest.run_id).unwrap();
        assert!(frozen.identity().automatically_apply_edits);
        assert_eq!(
            frozen.instruction().unwrap(),
            "Update this waiting session in place"
        );
        let trigger = app.agent_action(&latest.run_id).unwrap();
        assert_eq!(
            app.enqueue_editing_action(
                &fixture.conversation_id,
                &latest.run_id,
                latest.captured_message_version,
                &trigger.trigger_message_id,
                None,
                None
            )
            .unwrap()
            .run_id,
            latest.run_id
        );
        // A freshness poll must remain usable even when historical input requires recovery.
        db.execute(
            "UPDATE agent_admissions SET input='corrupt retained history' WHERE run_id=?1",
            [&first.run_id],
        )
        .unwrap();
        let stable = app
            .editing_queue_revision(&fixture.specification_id)
            .unwrap();
        let changes = app.writer().unwrap().store.connection.total_changes();
        for _ in 0..3 {
            assert_eq!(
                app.editing_queue_revision(&fixture.specification_id)
                    .unwrap(),
                stable
            );
        }
        assert_eq!(
            app.writer().unwrap().store.connection.total_changes(),
            changes
        );
        db.execute(
            "UPDATE agent_admissions SET input=?2 WHERE run_id=?1",
            params![first.run_id, original],
        )
        .unwrap();
    }
}

#[test]
fn scheduling_session_dispatch_includes_later_ask_answers_and_comments_under_frozen_authority() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let db = fixture.database();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Explain the cancellation plan before editing",
        );
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let ask = app
            .begin_agent_action(
                &fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&fixture.conversation_id)
                    .unwrap()
                    .message_version,
                &trigger.id,
                AgentActionIntent::Answer,
                None,
            )
            .unwrap();
        assert_ne!(ask.status, AgentRunStatus::Queued);
        let mut ask = action_tests::await_terminal(&app, &ask.run_id);
        ask.status = AgentRunStatus::Running;
        persistence::save(&db, &ask).unwrap();
        output::commit(
            &app.core,
            &ask,
            &output::CompletedOutput::parse(
                r#"{"answer":"Ask answer: cancellation keeps verified history","proposal":null}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let job = enqueue(&app, &fixture.conversation_id, None);
        app.scheduling.stop_and_join().unwrap();
        let original: String = db
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&job.run_id],
                |r| r.get(0),
            )
            .unwrap();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Comment: keep the original title",
        );
        app.save_agent_edit_preferences(crate::preferences::AgentEditPreferences {
            automatically_apply: true,
        })
        .unwrap();
        let version = app
            .read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version;
        unpause_without_dispatch(&app, &fixture.specification_id);
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        let dispatched = action_tests::await_terminal(&app, &job.run_id);
        assert!(matches!(
            dispatched.capture,
            AgentCaptureState::Ready { .. }
        ));
        let text: String = db
            .query_row(
                "SELECT manifest FROM agent_captures WHERE run_id=?1",
                [&job.run_id],
                |r| r.get(0),
            )
            .unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(manifest["message_version"], version);
        assert_eq!(
            dispatched.captured_message_version,
            job.captured_message_version
        );
        assert_eq!(manifest["automatically_apply_edits"], false);
        assert!(text.contains("Ask answer: cancellation keeps verified history"));
        assert!(text.contains("Comment: keep the original title"));
        assert_retained_dispatch_authority(&db, &job.run_id, &original);
        // Worker reuse includes unseen Ask answers, retaining the exact admission's authority.
        let mut input = persistence::admission(&db, &job.run_id).unwrap();
        input
            .refresh_queued_session(&app.writer().unwrap())
            .unwrap();
        let capture = capture::build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            input,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(&serde_json::json!([]), true)
            .unwrap();
        assert!(
            std::fs::read_to_string(capture.directory.join("turn-context.json"))
                .unwrap()
                .contains("Ask answer: cancellation keeps verified history")
        );
        assert!(
            capture.additional_context().unwrap()["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .contains("pending editing requests together")
        );
    }
}

#[test]
fn scheduling_session_pending_mode_allows_waiting_chat_updates_and_personal_ask_only() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let old = enqueue(&app, &fixture.conversation_id, None);
        app.scheduling.stop_and_join().unwrap();
        let a = app.editing_activity(&fixture.specification_id).unwrap();
        app.select_editing_mode(
            &fixture.specification_id,
            EditingMode::ParallelSessions,
            a.revision,
        )
        .unwrap();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Update existing waiting session during mode change",
        );
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let version = app
            .read_conversation(&fixture.conversation_id)
            .unwrap()
            .message_version;
        let updated = app
            .begin_agent_action(
                &fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                version,
                &trigger.id,
                AgentActionIntent::RequestEdit,
                None,
            )
            .unwrap();
        app.scheduling.stop_and_join().unwrap();
        assert_eq!(updated.status, AgentRunStatus::Queued);
        assert_eq!(
            app.agent_run(&old.run_id).unwrap().status,
            AgentRunStatus::Stopped
        );
        let chat = new_conversation(
            &app,
            &fixture.specification_id,
            "Do not extend the old queue with a new session",
        );
        assert!(
            app.enqueue_editing_action(
                &chat,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&chat).unwrap().message_version,
                &app.latest_human_message(&chat).unwrap().unwrap().id,
                None,
                None
            )
            .is_err()
        );
        if mode == EditingMode::SequentialSessions {
            assert!(matches!(app.begin_agent_action(
            &fixture.conversation_id, &uuid::Uuid::new_v4().to_string(), version,
            &trigger.id, AgentActionIntent::Answer, None,
        ), Err(WorkbenchError::Conflict(message)) if message.contains("scheduled editing work")));
        } else {
            let ask = app
                .begin_agent_action(
                    &fixture.conversation_id,
                    &uuid::Uuid::new_v4().to_string(),
                    version,
                    &trigger.id,
                    AgentActionIntent::Answer,
                    None,
                )
                .unwrap();
            action_tests::await_terminal(&app, &ask.run_id);
        }
        let other_trigger = app.latest_human_message(&chat).unwrap().unwrap();
        let ask = app
            .begin_agent_action(
                &chat,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&chat).unwrap().message_version,
                &other_trigger.id,
                AgentActionIntent::Answer,
                None,
            )
            .unwrap();
        action_tests::await_terminal(&app, &ask.run_id);
        let a = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(a.mode_change_pending);
        assert_eq!(a.effective_mode, mode);
        assert_eq!(
            a.jobs
                .iter()
                .filter(|j| j.state == EditingJobState::Queued)
                .count(),
            1
        );
    }
}

fn duplicate_legacy_session(
    fixture: &ProposalFixture,
    old: &AgentRun,
    ordinal: i64,
    requires: Option<&str>,
) -> AgentRun {
    let db = fixture.database();
    let mut run = old.clone();
    run.run_id = uuid::Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
        params![
            run.run_id,
            run.conversation_id,
            serde_json::to_string(&run).unwrap()
        ],
    )
    .unwrap();
    db.execute(
        "INSERT INTO agent_admissions SELECT ?1,input,digest FROM agent_admissions WHERE run_id=?2",
        params![run.run_id, old.run_id],
    )
    .unwrap();
    db.execute("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id) SELECT ?1,specification_id,conversation_id,mode,generation,?2,input,digest,?3 FROM editing_jobs WHERE id=?4",params![run.run_id,ordinal,requires,old.run_id]).unwrap();
    run
}

#[test]
fn scheduling_session_legacy_dependencies_combine_only_without_inversion_or_lost_prerequisites() {
    for conflict in [false, true] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let first = enqueue(&app, &fixture.conversation_id, None);
        let other = new_conversation(
            &app,
            &fixture.specification_id,
            "External prerequisite between legacy session rows",
        );
        let external = enqueue(&app, &other, None);
        app.scheduling.stop_and_join().unwrap();
        let later = duplicate_legacy_session(
            &fixture,
            &first,
            3,
            Some(if conflict {
                &external.run_id
            } else {
                &first.run_id
            }),
        );
        let dependent = new_conversation(
            &app,
            &fixture.specification_id,
            "Dependent on the legacy second row",
        );
        let dependent = enqueue(&app, &dependent, Some(&later.run_id));
        app.scheduling.stop_and_join().unwrap();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Consolidate the waiting session",
        );
        let trigger = app
            .latest_human_message(&fixture.conversation_id)
            .unwrap()
            .unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let result = app.enqueue_editing_action(
            &fixture.conversation_id,
            &id,
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &trigger.id,
            None,
            None,
        );
        let db = fixture.database();
        if conflict {
            assert!(matches!(result, Err(WorkbenchError::Conflict(_))));
            assert_eq!(
                db.query_row(
                    "SELECT COUNT(*) FROM editing_jobs WHERE conversation_id=?1 AND state='Queued'",
                    [&fixture.conversation_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                2
            );
            assert!(persistence::load(&db, &id).unwrap().is_none());
        } else {
            let run = result.unwrap();
            app.scheduling.stop_and_join().unwrap();
            assert_eq!(
                db.query_row(
                    "SELECT ordinal FROM editing_jobs WHERE id=?1",
                    [&run.run_id],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                1
            );
            assert_eq!(
                db.query_row(
                    "SELECT requires_job_id FROM editing_jobs WHERE id=?1",
                    [&dependent.run_id],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                run.run_id
            );
            assert_eq!(
                app.agent_run(&later.run_id).unwrap().status,
                AgentRunStatus::Stopped
            );
        }
    }
}

#[test]
fn scheduling_session_run_now_keeps_updated_admission_and_refreshes_only_authorized_context() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let old = enqueue(&app, &fixture.conversation_id, None);
    action_tests::reply(
        &app,
        &fixture.conversation_id,
        "Latest explicit editing instruction",
    );
    let updated = enqueue(&app, &fixture.conversation_id, None);
    app.scheduling.stop_and_join().unwrap();
    let db = fixture.database();
    let frozen: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&updated.run_id],
            |r| r.get(0),
        )
        .unwrap();
    action_tests::reply(
        &app,
        &fixture.conversation_id,
        "Later comment: preserve source history",
    );
    assert!(app.run_queued_edit_now(&old.run_id, 0).is_err());
    app.run_queued_edit_now(&updated.run_id, 0).unwrap();
    let final_run = action_tests::await_terminal(&app, &updated.run_id);
    assert_eq!(
        app.run_queued_edit_now(&updated.run_id, 0).unwrap().run_id,
        final_run.run_id
    );
    assert_retained_dispatch_authority(&db, &updated.run_id, &frozen);
    assert!(
        db.query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&updated.run_id],
            |r| r.get::<_, String>(0)
        )
        .unwrap()
        .contains("Later comment: preserve source history")
    );
}

#[test]
fn scheduling_session_legacy_admissions_keep_frozen_scope_until_explicit_update() {
    for update in [false, true] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
        action_tests::reply(&app, &fixture.conversation_id, "Legacy worker instruction");
        let old = enqueue(&app, &fixture.conversation_id, None);
        app.scheduling.stop_and_join().unwrap();
        let db = fixture.database();
        let raw: String = db
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&old.run_id],
                |r| r.get(0),
            )
            .unwrap();
        let mut legacy: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let action = app.agent_action(&old.run_id).unwrap();
        let manifest = legacy["manifest"].as_object_mut().unwrap();
        manifest.remove("queued_session_context");
        manifest.remove("requested_queue_dependency");
        manifest["messages"]
            .as_array_mut()
            .unwrap()
            .retain(|m| m["id"] == action.trigger_message_id);
        let bytes = serde_json::to_string(&legacy).unwrap();
        let digest = crate::files::digest(bytes.as_bytes());
        db.execute(
            "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
            params![old.run_id, bytes, digest],
        )
        .unwrap();
        db.execute(
            "UPDATE editing_jobs SET input=?2,digest=?3 WHERE id=?1",
            params![old.run_id, bytes, digest],
        )
        .unwrap();
        action_tests::reply(
            &app,
            &fixture.conversation_id,
            "Later session context explicitly authorized only by update",
        );
        let dispatched = if update {
            let latest = enqueue(&app, &fixture.conversation_id, None);
            app.scheduling.stop_and_join().unwrap();
            latest
        } else {
            old.clone()
        };
        unpause_without_dispatch(&app, &fixture.specification_id);
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        action_tests::await_terminal(&app, &dispatched.run_id);
        let captured: String = db
            .query_row(
                "SELECT manifest FROM agent_captures WHERE run_id=?1",
                [&dispatched.run_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            captured.contains("Later session context explicitly authorized only by update"),
            update
        );
        let stored: String = db
            .query_row(
                "SELECT input FROM agent_admissions WHERE run_id=?1",
                [&old.run_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stored).unwrap(),
            legacy
        );
    }
}

#[test]
fn scheduling_session_revision_tracks_paused_terminal_provider_transition_atomically_once() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let mut run = enqueue(&app, &fixture.conversation_id, None);
    app.scheduling.stop_and_join().unwrap();
    let db = fixture.database();
    let initial = app
        .editing_queue_revision(&fixture.specification_id)
        .unwrap();
    run.status = AgentRunStatus::Preparing;
    persistence::save(&db, &run).unwrap();
    run.status = AgentRunStatus::Running;
    run.provisional_text = "Partial provider text".into();
    persistence::save(&db, &run).unwrap();
    assert_eq!(
        app.editing_queue_revision(&fixture.specification_id)
            .unwrap(),
        initial
    );
    run.status = AgentRunStatus::Failed;
    persistence::save(&db, &run).unwrap();
    assert_eq!(
        app.editing_queue_revision(&fixture.specification_id)
            .unwrap(),
        initial + 1
    );
    persistence::save(&db, &run).unwrap();
    assert_eq!(
        app.editing_queue_revision(&fixture.specification_id)
            .unwrap(),
        initial + 1
    );
    assert_eq!(
        db.query_row(
            "SELECT state FROM editing_jobs WHERE id=?1",
            [&run.run_id],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "Queued"
    );
    assert!(
        app.editing_activity(&fixture.specification_id)
            .unwrap()
            .paused
    );
    run.status = AgentRunStatus::Running;
    persistence::save(&db, &run).unwrap();
    db.execute_batch("CREATE TRIGGER fail_terminal_snapshot BEFORE UPDATE ON agent_runs BEGIN SELECT RAISE(ABORT,'Injected terminal snapshot failure'); END;").unwrap();
    run.status = AgentRunStatus::Stopped;
    assert!(persistence::save(&db, &run).is_err());
    assert_eq!(
        app.editing_queue_revision(&fixture.specification_id)
            .unwrap(),
        initial + 1
    );
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Running
    );
}

#[test]
fn scheduling_session_dispatch_bounds_and_stale_versions_preserve_waiting_authority() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let job = enqueue(&app, &fixture.conversation_id, None);
    app.scheduling.stop_and_join().unwrap();
    action_tests::reply(
        &app,
        &fixture.conversation_id,
        "Late context keeps its posted version",
    );
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert!(
        app.enqueue_editing_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            job.captured_message_version,
            &trigger.id,
            None,
            None
        )
        .is_err()
    );
    let db = fixture.database();
    let input: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&job.run_id],
            |r| r.get(0),
        )
        .unwrap();
    let revision = app
        .editing_queue_revision(&fixture.specification_id)
        .unwrap();
    db.execute(
        "UPDATE message_versions SET body=?2 WHERE message_id=?1",
        params![trigger.id, "x".repeat(8 * 1024 * 1024 + 1)],
    )
    .unwrap();
    assert!(
        matches!(app.run_queued_edit_now(&job.run_id,0),Err(WorkbenchError::InvalidInput(message)) if message.contains("8 MiB"))
    );
    assert_eq!(
        app.editing_queue_revision(&fixture.specification_id)
            .unwrap(),
        revision
    );
    assert_eq!(
        db.query_row(
            "SELECT mode,state,version FROM editing_jobs WHERE id=?1",
            [&job.run_id],
            |r| Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?
            ))
        )
        .unwrap(),
        ("SequentialSessions".into(), "Queued".into(), 0)
    );
    assert_eq!(
        db.query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&job.run_id],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        input
    );
    assert!(
        !fixture
            .root
            .join("state/agent-runs")
            .join(&job.run_id)
            .exists()
    );
    db.execute("UPDATE message_versions SET body='Late context keeps its posted version' WHERE message_id=?1",[&trigger.id]).unwrap();
    let new_id = uuid::Uuid::new_v4().to_string();
    let revised = app
        .revise_queued_edit(
            &job.run_id,
            0,
            revision,
            &new_id,
            "Explicit Activity revision",
            None,
        )
        .unwrap();
    let latest = revised.jobs.iter().find(|j| j.job_id == new_id).unwrap();
    assert_eq!(latest.instruction, "Explicit Activity revision");
    app.run_queued_edit_now(&new_id, 0).unwrap();
    action_tests::await_terminal(&app, &new_id);
    let captured: String = db
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [&new_id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(captured.contains("Late context keeps its posted version"));
    assert!(captured.contains("Explicit Activity revision"));
}

#[test]
#[ignore = "Seeds a disposable paused Sequential Run-now UI fixture; no provider is started"]
fn seed_native_sequential_run_now_fixture() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let other = new_conversation(
        &app,
        &fixture.specification_id,
        "Review source independently before the queued changes",
    );
    enqueue(&app, &other, None);
    let dependent = new_conversation(
        &app,
        &fixture.specification_id,
        "Continue after the first request is accepted",
    );
    enqueue(&app, &dependent, Some(&first.run_id));
    drop(app);
    println!("NATIVE_EDITING_FIXTURE={}", fixture.root.display());
    std::mem::forget(fixture);
}

#[test]
#[ignore = "Seeds a disposable native UI fixture; no provider is started"]
fn seed_native_editing_fixture() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    enqueue(&app, &fixture.conversation_id, None);
    let second_chat = new_conversation(
        &app,
        &fixture.specification_id,
        "Update cancellation and ordering rules after source review",
    );
    enqueue(&app, &second_chat, None);
    let trigger = app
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
            &trigger.id,
            AgentActionIntent::PrepareWorkerRequest,
            None,
        )
        .unwrap();
    let mut run = action_tests::await_terminal(&app, &run.run_id);
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    output::commit(&app.core, &run, &output::CompletedOutput::parse(
        r###"{"answer":"## Goal\nRefine README.md cancellation and ordering rules.\n\n## Constraints\nPreserve source history and keep Ask context separate.\n\n## Acceptance criteria\nRetain rejected history and verify queue ordering.","proposal":null}"###).unwrap()).unwrap();
    let other = fixture.root.join("another-spec");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("README.md"), "# Independent specification\n").unwrap();
    app.open_specification(other.to_str().unwrap()).unwrap();
    drop(app);
    println!("NATIVE_EDITING_FIXTURE={}", fixture.root.display());
    std::mem::forget(fixture);
}

/// Bound for a dispatcher wake-up in the tests below. It is shorter than the dispatcher's
/// fallback re-check under test (60 s), so meeting it proves a commit woke the dispatcher.
const WAKE_BOUND: std::time::Duration = std::time::Duration::from_secs(30);

/// Waits on the change feed (no polling) until a notice after `after` matches, up to
/// [`WAKE_BOUND`]. Returns whether one arrived.
fn await_notice(app: &Workbench, after: u64, matches: impl Fn(&ChangeKind) -> bool) -> bool {
    let deadline = std::time::Instant::now() + WAKE_BOUND;
    let mut cursor = after;
    loop {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        let notices =
            crate::execution::tests::block_on(app.wait_for_changes(cursor, remaining)).unwrap();
        if notices.iter().any(|notice| matches(&notice.kind)) {
            return true;
        }
        if let Some(last) = notices.last() {
            cursor = last.sequence;
        }
    }
}

fn run_changed(run_id: &str) -> impl Fn(&ChangeKind) -> bool + '_ {
    move |kind| matches!(kind, ChangeKind::RunChanged { run_id: id, .. } if id == run_id)
}

/// REQ-050.10, SCN-246: a dispatcher waiting for its running head is woken by the commit that
/// settles that run and starts the next job, without a fixed-interval re-check.
#[test]
fn scheduling_dispatcher_starts_the_next_job_when_the_running_one_settles() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let second_chat = new_conversation(&app, &fixture.specification_id, "The next request");
    let second = enqueue(&app, &second_chat, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    // The first job was dispatched and its provider turn is still running.
    let mut running = first.clone();
    running.status = AgentRunStatus::Running;
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                [&first.run_id],
            )
            .unwrap();
        persistence::save(&state.store.connection, &running).unwrap();
    }
    let lease = ownership::RunLease::acquire(&fixture.root.join("state"), &first.run_id)
        .unwrap()
        .unwrap();
    app.wake_editing_queue(&fixture.specification_id).unwrap();
    assert!(
        app.core
            .queue_wakeups()
            .await_waiting(&fixture.specification_id, WAKE_BOUND)
    );
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    let after = app.latest_change_sequence();
    // The run worker's terminal save: committed, then published under the same writer section.
    running.status = AgentRunStatus::Completed;
    persistence::save_published(&app.writer().unwrap(), &running).unwrap();
    drop(lease);
    assert!(
        await_notice(&app, after, run_changed(&second.run_id)),
        "the next job was not started after the running job settled"
    );
    assert_ne!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    assert_eq!(
        fixture
            .database()
            .query_row(
                "SELECT state FROM editing_jobs WHERE id=?1",
                [&first.run_id],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "NoChanges"
    );
}

/// Failure-path obligation (T2.5): a dispatcher waiting for provider capacity is woken when a turn
/// of another specification ends and releases its reservation.
#[test]
fn scheduling_dispatcher_wakes_when_another_specification_releases_capacity() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let job = enqueue(&app, &fixture.conversation_id, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    let other = fixture.root.join("capacity-holder");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("README.md"), "# Capacity holder\n").unwrap();
    let other = app.open_specification(other.to_str().unwrap()).unwrap().id;
    // Personal turns of the other specification hold all four provider reservations.
    let mut holders = Vec::new();
    let mut leases = Vec::new();
    for index in 0..4 {
        let conversation = new_conversation(&app, &other, &format!("Personal ask {index}"));
        let mut holder = job.clone();
        holder.run_id = uuid::Uuid::new_v4().to_string();
        holder.conversation_id = conversation;
        holder.specification_id = other.clone();
        holder.status = AgentRunStatus::Running;
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![
                    holder.run_id,
                    holder.conversation_id,
                    serde_json::to_string(&holder).unwrap()
                ],
            )
            .unwrap();
        state.store.connection.execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'capacity-test')",
            params![holder.run_id, holder.conversation_id, other],
        ).unwrap();
        leases.push(
            ownership::RunLease::acquire(&fixture.root.join("state"), &holder.run_id)
                .unwrap()
                .unwrap(),
        );
        holders.push(holder);
    }
    app.wake_editing_queue(&fixture.specification_id).unwrap();
    assert!(
        app.core
            .queue_wakeups()
            .await_waiting(&fixture.specification_id, WAKE_BOUND)
    );
    assert_eq!(
        app.agent_run(&job.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
    let after = app.latest_change_sequence();
    let mut finished = holders.pop().unwrap();
    finished.status = AgentRunStatus::Completed;
    drop(leases.pop().unwrap());
    persistence::save_published(&app.writer().unwrap(), &finished).unwrap();
    assert!(
        await_notice(&app, after, run_changed(&job.run_id)),
        "the queued job was not started after capacity was released"
    );
    assert_ne!(
        app.agent_run(&job.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
}

/// REQ-050.10, SCN-246: reading activity or the queue revision, and raising every wake signal,
/// start no dispatcher; a queue paused after restart stays paused until Resume.
#[test]
fn scheduling_reads_and_wake_signals_start_no_dispatch() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let job = enqueue(&app, &fixture.conversation_id, None);
    drop(app);
    let app = fixture.app();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(activity.paused);
    app.editing_queue_revision(&fixture.specification_id)
        .unwrap();
    app.editing_activity_for_conversation(&fixture.conversation_id)
        .unwrap();
    app.core.queue_wakeups().raise_all();
    app.core.queue_wakeups().raise(&fixture.specification_id);
    assert!(
        app.scheduling.dispatchers() == 0,
        "a read or a wake signal started a dispatcher"
    );
    unpause_without_dispatch(&app, &fixture.specification_id);
    app.editing_activity(&fixture.specification_id).unwrap();
    app.editing_queue_revision(&fixture.specification_id)
        .unwrap();
    app.core.queue_wakeups().raise_all();
    assert!(app.scheduling.dispatchers() == 0);
    assert_eq!(
        app.agent_run(&job.run_id).unwrap().status,
        AgentRunStatus::Queued
    );
}

/// A dispatcher whose dispatch fails and whose pause cannot be recorded reports
/// `RecoveryChanged` for its specification and keeps the failure as a diagnostic; nothing is
/// dropped silently.
#[test]
fn scheduling_failed_pause_write_is_reported_as_recovery_changed() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    enqueue(&app, &fixture.conversation_id, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    {
        // The head can no longer be dispatched: its specification became unavailable.
        let mut state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "UPDATE specifications SET available=0 WHERE id=?1",
                [&fixture.specification_id],
            )
            .unwrap();
        state.publish_catalog().unwrap();
        state
            .store
            .connection
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_pause BEFORE UPDATE OF paused ON editing_specs WHEN NEW.paused=1 BEGIN SELECT RAISE(ABORT,'Injected pause failure'); END;",
            )
            .unwrap();
    }
    let after = app.latest_change_sequence();
    app.wake_editing_queue(&fixture.specification_id).unwrap();
    let specification = fixture.specification_id.clone();
    assert!(await_notice(&app, after, move |kind| matches!(
        kind,
        ChangeKind::RecoveryChanged { specification_id } if *specification_id == specification
    )));
    let diagnostic = app
        .editing_dispatch_failure(&fixture.specification_id)
        .unwrap();
    assert!(
        diagnostic.contains("Injected pause failure"),
        "{diagnostic}"
    );
    assert!(
        !app.editing_activity(&fixture.specification_id)
            .unwrap()
            .paused
    );
}

/// Execution may refresh conversation context; retained input and all other authority stay immutable.
fn assert_retained_dispatch_authority(db: &rusqlite::Connection, run_id: &str, original: &str) {
    let record = |sql| {
        db.query_row(sql, [run_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
    };
    let (retained, digest) = record("SELECT input,digest FROM editing_jobs WHERE id=?1");
    assert_eq!(retained, original);
    assert_eq!(digest, crate::files::digest(retained.as_bytes()));
    let (executed, digest) = record("SELECT input,digest FROM agent_admissions WHERE run_id=?1");
    assert_eq!(digest, crate::files::digest(executed.as_bytes()));
    let mut executed: serde_json::Value = serde_json::from_str(&executed).unwrap();
    let mut submitted: serde_json::Value = serde_json::from_str(original).unwrap();
    for value in [&mut executed, &mut submitted] {
        let manifest = value["manifest"].as_object_mut().unwrap();
        manifest.remove("messages");
        manifest.remove("message_version");
    }
    assert_eq!(executed, submitted);
}

/// Waits for asynchronously published session settlement without changing provider state.
fn await_session_condition(mut ready: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !ready() {
        assert!(
            std::time::Instant::now() < deadline,
            "session cancellation did not settle"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

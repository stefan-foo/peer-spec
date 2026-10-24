//! Disposable queue/state/source checks do not invoke a model. Deliberately missing providers only capture input.
use super::*;
use crate::agent::output::{self, action_tests};
use crate::review::test_support::ProposalFixture;

/// Queue evidence retains the acknowledged bytes in editing_jobs; agent_admissions records
/// the input that actually ran, including the session context authorized for dispatch.
fn assert_retained_queue_authority(db: &rusqlite::Connection, id: &str, original: &str) {
    let retained: String = db
        .query_row("SELECT input FROM editing_jobs WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(retained, original);
    let executed: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [id],
            |row| row.get(0),
        )
        .unwrap();
    let original: serde_json::Value = serde_json::from_str(original).unwrap();
    let executed: serde_json::Value = serde_json::from_str(&executed).unwrap();
    for field in [
        "configuration",
        "source_path",
        "source_identity",
        "submitted_at",
        "refinement",
        "review_comments",
    ] {
        assert_eq!(
            executed[field], original[field],
            "immutable input field {field}"
        );
    }
    for field in [
        "repository",
        "action",
        "submitted_instruction",
        "automatically_apply_edits",
        "conflict_policy",
        "selected_refinement_proposal_id",
        "reconciliation",
    ] {
        assert_eq!(
            executed["manifest"][field], original["manifest"][field],
            "immutable authority field {field}"
        );
    }
}

/// SCN-251: kill an owner at the durable Applying boundary while it holds the dispatcher and
/// run leases. Restart must recover the run, pause the queue and leave the next request untouched.
#[test]
fn scn_251_killed_applying_owner_releases_dispatcher_lease_without_replay() {
    const CHILD: &str = "PEER_SPEC_APPLYING_LEASE_CHILD";
    const RUN: &str = "PEER_SPEC_APPLYING_LEASE_RUN";
    const SPEC: &str = "PEER_SPEC_APPLYING_LEASE_SPEC";
    use std::time::Duration;
    if let Some(root) = std::env::var_os(CHILD) {
        let root = std::path::PathBuf::from(root);
        let directory = root.join("state");
        let run_id = std::env::var(RUN).unwrap();
        let specification_id = std::env::var(SPEC).unwrap();
        let dispatcher = crate::agent::RunLease::acquire(&directory, &specification_id)
            .unwrap()
            .unwrap();
        let owner = crate::agent::RunLease::acquire(&directory, &run_id)
            .unwrap()
            .unwrap();
        let app = Workbench::new(directory.to_str().unwrap()).unwrap();
        let frozen =
            persistence::admission(&app.writer().unwrap().store.connection, &run_id).unwrap();
        let capture = capture::build(
            &directory,
            &run_id,
            frozen,
            None,
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        {
            let state = app.writer().unwrap();
            let tx = state.store.connection.unchecked_transaction().unwrap();
            let mut run = persistence::load(&tx, &run_id).unwrap().unwrap();
            run.capture = AgentCaptureState::Ready {
                digest: capture.digest.clone(),
            };
            run.status = AgentRunStatus::Applying;
            persistence::save(&tx, &run).unwrap();
            tx.execute(
                "INSERT INTO agent_captures(run_id,manifest,digest) VALUES(?1,?2,?3)",
                params![run_id, capture.manifest, capture.digest],
            )
            .unwrap();
            tx.execute(
                "UPDATE editing_jobs SET state='Running' WHERE id=?1",
                [&run_id],
            )
            .unwrap();
            tx.execute(
                "UPDATE editing_specs SET paused=0,reason=NULL WHERE specification_id=?1",
                [&specification_id],
            )
            .unwrap();
            tx.execute("INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)", params![run_id,run.conversation_id,specification_id,owner.token]).unwrap();
            tx.commit().unwrap();
        }
        std::fs::write(root.join("applying-ready"), "Applying").unwrap();
        let mut release = String::new();
        std::io::stdin().read_line(&mut release).unwrap();
        drop((app, dispatcher, owner));
        return;
    }
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let applying = enqueue(&app, &fixture.conversation_id, None);
    let next_conversation = new_conversation(&app, &fixture.specification_id, "Must stay queued");
    let next = enqueue(&app, &next_conversation, None);
    let before = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
    drop(app);
    let mut child = crate::test_support::TestChild(std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "agent::scheduling::tests::scn_251_killed_applying_owner_releases_dispatcher_lease_without_replay", "--nocapture"])
        .env(CHILD, &fixture.root).env(RUN, &applying.run_id).env(SPEC, &fixture.specification_id)
        .stdin(std::process::Stdio::piped()).spawn().unwrap());
    assert!(crate::test_support::wait_until(
        Duration::from_secs(10),
        || {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "the lease owner exited before Applying"
            );
            fixture.root.join("applying-ready").exists()
        }
    ));
    let directory = fixture.root.join("state");
    for id in [&fixture.specification_id, &applying.run_id] {
        assert!(
            crate::agent::RunLease::acquire(&directory, id)
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(
        persistence::load(&fixture.database(), &applying.run_id)
            .unwrap()
            .unwrap()
            .status,
        AgentRunStatus::Applying
    );
    child.0.kill().unwrap();
    child.0.wait().unwrap();
    for id in [&fixture.specification_id, &applying.run_id] {
        assert!(
            crate::agent::RunLease::acquire(&directory, id)
                .unwrap()
                .is_some()
        );
    }
    for _restart in 0..2 {
        let app = fixture.app();
        let activity = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(activity.paused);
        assert_eq!(activity.pause_reason, Some(QueuePauseReason::Restart));
        let recovered = activity
            .jobs
            .iter()
            .find(|job| job.job_id == applying.run_id)
            .unwrap();
        assert_eq!(recovered.run.status, AgentRunStatus::Interrupted);
        assert_eq!(recovered.state, EditingJobState::RecoveryRequired);
        assert!(matches!(
            recovered.run.capture,
            AgentCaptureState::Ready { .. }
        ));
        assert_eq!(
            activity
                .jobs
                .iter()
                .find(|job| job.job_id == next.run_id)
                .unwrap()
                .state,
            EditingJobState::Queued
        );
        assert_eq!(
            app.agent_run(&next.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        assert_eq!(
            std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
            before
        );
        assert_eq!(
            fixture
                .database()
                .query_row(
                    "SELECT COUNT(*) FROM agent_result_receipts WHERE run_id IN(?1,?2)",
                    params![applying.run_id, next.run_id],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        assert!(!directory.join("agent-runs").join(&next.run_id).exists());
    }
}

pub(super) fn restart_in_mode(fixture: &ProposalFixture, mode: EditingMode) -> Workbench {
    let app = fixture.app();
    action_tests::configure(fixture);
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    let activity = app
        .select_editing_mode(&fixture.specification_id, mode, activity.revision)
        .unwrap();
    app.pause_editing_queue(&fixture.specification_id, activity.revision)
        .unwrap();
    drop(app);
    fixture.app()
}
/// Prepares `run`'s workspace as a turn start does, held by the run, and writes `files` into it as
/// the agent's own tools would. Returns the workspace.
fn edit_workspace(app: &Workbench, run: &AgentRun, files: &[(&str, &str)]) -> std::path::PathBuf {
    let workspace = crate::agent::workspace::prepare_held_for_test(&app.core, run);
    for (path, text) in files {
        std::fs::write(workspace.join(path), text).unwrap();
    }
    workspace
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
        .start_chat_draft(
            &crate::conversations::DiscussionOwner::specification(spec),
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, "Queued request", text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap()
        .conversation_id
}
pub(super) fn unpause_without_dispatch(app: &Workbench, id: &str) {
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
fn scheduling_activity_reads_admissions_without_captured_authors_without_rewriting_them() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SingleWorker);
    let run = enqueue(&app, &fixture.conversation_id, None);
    let initial = app.editing_activity(&fixture.specification_id).unwrap();
    let db = fixture.database();
    let input: String = db
        .query_row(
            "SELECT input FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |row| row.get(0),
        )
        .unwrap();
    let mut input: serde_json::Value = serde_json::from_str(&input).unwrap();
    let messages = input["manifest"]["messages"].as_array_mut().unwrap();
    assert!(!messages.is_empty());
    for message in messages {
        assert!(message.as_object_mut().unwrap().remove("author").is_some());
    }
    let input = serde_json::to_string(&input).unwrap();
    let digest = crate::files::digest(input.as_bytes());
    db.execute(
        "UPDATE agent_admissions SET input=?2,digest=?3 WHERE run_id=?1",
        params![run.run_id, input, digest],
    )
    .unwrap();

    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(activity.jobs.len(), initial.jobs.len());
    assert_eq!(activity.jobs[0].instruction, initial.jobs[0].instruction);
    assert_eq!(activity.jobs[0].submitted_at, initial.jobs[0].submitted_at);
    assert_eq!(activity.jobs[0].run.status, AgentRunStatus::Queued);
    assert_eq!(
        db.query_row(
            "SELECT input,digest FROM agent_admissions WHERE run_id=?1",
            [&run.run_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .unwrap(),
        (input, digest),
        "reading activity preserves the immutable admission and its digest"
    );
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
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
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
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let original = app.editing_activity(&fixture.specification_id).unwrap();
    let selected = app
        .select_editing_mode(
            &fixture.specification_id,
            EditingMode::ParallelSessions,
            original.revision,
        )
        .unwrap();
    assert!(selected.mode_change_pending);
    assert_eq!(selected.effective_mode, EditingMode::SequentialSessions);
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
    assert_eq!(revised.effective_mode, EditingMode::SequentialSessions);
    assert!(revised.mode_change_pending);
    let waiting = revised
        .jobs
        .iter()
        .find(|job| job.job_id == revised_id)
        .unwrap();
    assert_eq!(waiting.mode, EditingMode::SequentialSessions);
    app.cancel_queued_edit(&waiting.job_id, waiting.version)
        .unwrap();
    let activated = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activated.mode_change_pending);
    assert_eq!(activated.effective_mode, EditingMode::ParallelSessions);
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
    assert!(!pending.mode_change_pending);
    assert_eq!(pending.effective_mode, EditingMode::SequentialSessions);
    assert_eq!(pending.generation, initial.generation + 1);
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
    assert_eq!(reverted.generation, initial.generation + 2);
    let retained = reverted
        .jobs
        .iter()
        .find(|entry| entry.job_id == job.job_id)
        .unwrap();
    assert_eq!(
        (retained.version, retained.mode, retained.state),
        (job.version + 1, EditingMode::SingleWorker, job.state)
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
    edit_workspace(
        &app,
        &run,
        &[("README.md", "# First saved result\r\nCafé 🚀\r\n")],
    );
    let output = output::FinalOutput::parse("Proposed first change", false).unwrap();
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
    assert_eq!(
        captured_digest(&fixture, &second.run_id, "README.md"),
        crate::files::digest("# First saved result\r\nCafé 🚀\r\n".as_bytes())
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
    use crate::platform::{self, AccessMode};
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
        move || platform::set_access_mode(&locked, AccessMode::OWNER_READ_EXECUTE).unwrap(),
    );
    let outcome = crate::review::apply_agent_proposal_with_policy(
        &app.core,
        &proposal.summary.proposal_id,
        None,
        ConflictPolicy::CleanMerge,
    );
    platform::set_access_mode(&specification, AccessMode::OWNER_ONLY_DIRECTORY).unwrap();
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

/// A provider context is bound to its provider: another model of the same provider continues the
/// worker's context, while another provider, or a context fenced by an uncertain delivery of a
/// turn that has ended, starts a new context on its own instead of refusing the job.
#[test]
fn scheduling_worker_context_rotates_only_for_a_provider_or_an_unusable_context() {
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
    // The same configuration continues; the fence of this very run is judged by continuity.
    let same = worker_context(&state, &job.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    assert_eq!(same, context);
    // Another model and reasoning effort of the same provider continue the context and are saved.
    input.configuration.model = crate::agent::ModelRef::codex("different model");
    input.configuration.reasoning_effort = "high".into();
    let remodelled = worker_context(&state, &job.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    assert_eq!(remodelled, context);
    let saved: String = state
        .store
        .connection
        .query_row(
            "SELECT worker_configuration FROM editing_specs WHERE specification_id=?1",
            [&fixture.specification_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(saved, serde_json::to_string(&input.configuration).unwrap());
    // Another provider starts a new context.
    input.configuration.model = crate::agent::ModelRef {
        provider: crate::agent::ProviderKind::ClaudeCode,
        ..input.configuration.model.clone()
    };
    let rotated = worker_context(&state, &job.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    assert_ne!(rotated, context);

    // Another turn that sent into the context ended without an acknowledgement: the context is
    // replaced although nothing else changed.
    state
        .store
        .connection
        .execute(
            "INSERT INTO agent_continuity(context_id,pending_run_id) VALUES(?1,?2)",
            params![rotated, fixture.run_id],
        )
        .unwrap();
    state
        .store
        .connection
        .execute(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'$.status','Failed') WHERE id=?1",
            [&fixture.run_id],
        )
        .unwrap();
    let replaced = worker_context(&state, &job.run_id, &input.configuration)
        .unwrap()
        .unwrap();
    assert_ne!(replaced, rotated);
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
    edit_workspace(
        &app,
        &run,
        &[("README.md", "# Requested title\r\nCafé 🚀\r\n")],
    );
    std::fs::write(
        fixture.root.join("spec/README.md"),
        "# Competing title\r\nCafé 🚀\r\n",
    )
    .unwrap();
    let output = output::FinalOutput::parse("Original proposal", false).unwrap();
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
    assert_eq!(
        Some(original_proposal),
        app.agent_run_proposal(&run.run_id)
            .unwrap()
            .map(|proposal| proposal.proposal_id)
    );
    let mut child = app.agent_run(&replacement).unwrap();
    assert_ne!(child.context_id, run.context_id);
    assert_eq!(
        captured_digest(&fixture, &replacement, "README.md"),
        crate::files::digest("# Competing title\r\nCafé 🚀\r\n".as_bytes())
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
    // A derived entry outside the original proposal's files expands its scope.
    let workspace = edit_workspace(&app, &child, &[("rules.yaml", "enabled: true\n")]);
    let expanded=output::FinalOutput::parse(&serde_json::json!({"answer": "Invalid expansion", "reconciliation_decision": "Compatible", "proposal": {"rationale": "Expands scope"}}).to_string(), true).unwrap();
    assert!(matches!(
        output::commit(&app.core, &child, &expanded),
        Err(crate::WorkbenchError::Conflict(_))
    ));
    std::fs::write(workspace.join("rules.yaml"), "enabled: false\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/rules.yaml")).unwrap(),
        "enabled: false\n"
    );
    let clarify=output::FinalOutput::parse(&serde_json::json!({"answer": "Which title must remain?", "proposal": null, "reconciliation_decision": "NeedsClarification"}).to_string(), true).unwrap();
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
    fixture.edit_workspace(&app, &run);
    let output = output::FinalOutput::parse("Review both files", false).unwrap();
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
    assert_eq!(view.pause_reason, Some(QueuePauseReason::ResultRejected));
    let after = app.latest_change_sequence();
    app.resume_editing_queue(&fixture.specification_id, view.revision, true)
        .unwrap();
    // Explicit continuation cannot fulfill a required source result: the dependent fails
    // visibly and pauses the queue for Retry or Resume instead of holding it with no action.
    assert!(await_notice(&app, after, run_changed(&second.run_id)));
    assert_eq!(
        app.agent_run(&second.run_id).unwrap().status,
        AgentRunStatus::Failed
    );
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(view.pause_reason, Some(QueuePauseReason::RequestFailed));
    assert_eq!(
        view.blocker.map(|blocker| blocker.job_ids),
        Some(vec![second.run_id.clone()])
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
    capture::AFTER_SOURCES_FROZEN.with(|hook| {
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
    app.pause_editing_queue(&fixture.specification_id, activity.revision)
        .unwrap();
    action_tests::reply(
        &app,
        &other,
        "Later text must not replace the frozen instruction",
    );
    let settings = fixture.root.join("state/settings.toml");
    let saved = std::fs::read_to_string(&settings).unwrap();
    std::fs::write(
        &settings,
        saved.replace("model = \"fixture\"", "model = \"changed-after-queueing\""),
    )
    .unwrap();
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
    assert_retained_queue_authority(&db, &second.run_id, &frozen);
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
    edit_workspace(
        &app,
        &run,
        &[("README.md", "# Bypassed result\r\nCafé 🚀\r\n")],
    );
    let result = output::FinalOutput::parse("Proposed bypass change", false).unwrap();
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
    // The prerequisite's review is still open: the dependent waits for it without pausing.
    assert!(
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    assert!(
        !app.editing_activity(&fixture.specification_id)
            .unwrap()
            .paused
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
        captured_digest(&fixture, &dependent.run_id, "README.md"),
        crate::files::digest("# Bypassed result\r\nCafé 🚀\r\n".as_bytes())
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
        capture::AFTER_SOURCES_FROZEN.with(|hook| {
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
    for mode in [EditingMode::SequentialSessions] {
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
    for mode in [EditingMode::SequentialSessions] {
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
            &output::FinalOutput::parse("Ask answer: cancellation keeps verified history", false)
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
        assert_retained_queue_authority(&db, &job.run_id, &original);
        // Worker reuse includes unseen Ask answers, retaining the exact admission's authority.
        let mut input = persistence::admission(&db, &job.run_id).unwrap();
        input
            .refresh_queued_session(&app.writer().unwrap())
            .unwrap();
        let capture = capture::build(
            &fixture.root.join("state"),
            &uuid::Uuid::new_v4().to_string(),
            input,
            Some(capture::WorkspaceContext {
                path: fixture.root.join("workspace"),
                notes: Vec::new(),
                base: Vec::new(),
            }),
            &Cancellation::new(),
            &|| Ok(()),
        )
        .unwrap();
        capture
            .write_turn_context(
                &crate::agent::continuity::Continuation::new_context(),
                true,
                true,
                &[],
            )
            .unwrap();
        assert!(
            std::fs::read_to_string(capture.directory.join("turn-context.json"))
                .unwrap()
                .contains("Ask answer: cancellation keeps verified history")
        );
        assert!(
            capture
                .additional_context(
                    crate::agent::providers::EditingMeans::ConfinedCommands,
                    None
                )
                .unwrap()["peerspec_action"]["value"]
                .as_str()
                .unwrap()
                .contains("pending editing requests together")
        );
    }
}

#[test]
fn scheduling_session_pending_mode_allows_waiting_chat_updates_and_personal_ask_only() {
    for mode in [EditingMode::SequentialSessions] {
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
        // An ask beside the discussion's waiting work runs now in every mode (`agent::asks`).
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
    assert_retained_queue_authority(&db, &updated.run_id, &frozen);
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
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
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
        assert_retained_queue_authority(&db, &old.run_id, &bytes);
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
    output::commit(&app.core, &run, &output::FinalOutput::parse("## Goal\nRefine README.md cancellation and ordering rules.\n\n## Constraints\nPreserve source history and keep Ask context separate.\n\n## Acceptance criteria\nRetain rejected history and verify queue ordering.", false).unwrap()).unwrap();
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
    let owner = crate::agent::RunLease::acquire(&fixture.root.join("state"), &first.run_id)
        .unwrap()
        .unwrap();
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
    {
        let state = app.writer().unwrap();
        drop(owner);
        persistence::save_published(&state, &running).unwrap();
    }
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
    for index in 0..4 {
        let conversation = new_conversation(&app, &other, &format!("Personal ask {index}"));
        let mut holder = job.clone();
        holder.run_id = uuid::Uuid::new_v4().to_string();
        holder.conversation_id = conversation;
        holder.specification_id = Some(other.clone());
        holder.status = AgentRunStatus::Running;
        let owner = crate::agent::RunLease::acquire(&fixture.root.join("state"), &holder.run_id)
            .unwrap()
            .unwrap();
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
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,?4)",
            params![holder.run_id, holder.conversation_id, other, owner.token],
        ).unwrap();
        holders.push((holder, owner));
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
    let (mut finished, owner) = holders.pop().unwrap();
    finished.status = AgentRunStatus::Completed;
    {
        let state = app.writer().unwrap();
        drop(owner);
        persistence::save_published(&state, &finished).unwrap();
    }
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
        // The claim itself fails: the head's stored state cannot be read. (An unavailable
        // specification no longer fails a dispatch; the head waits for it.)
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "UPDATE editing_jobs SET state='Unreadable' WHERE specification_id=?1",
                [&fixture.specification_id],
            )
            .unwrap();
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
        !fixture
            .database()
            .query_row(
                "SELECT paused FROM editing_specs WHERE specification_id=?1",
                [&fixture.specification_id],
                |row| row.get::<_, bool>(0),
            )
            .unwrap()
    );
}

/// Sets the stored state of `job` and the status of its run, as a dispatched job that ended.
pub(super) fn ended(app: &Workbench, job: &AgentRun, state: &str, status: AgentRunStatus) {
    let writer = app.writer().unwrap();
    writer
        .store
        .connection
        .execute(
            "UPDATE editing_jobs SET state=?2 WHERE id=?1",
            params![job.run_id, state],
        )
        .unwrap();
    let mut run = job.clone();
    run.status = status;
    persistence::save(&writer.store.connection, &run).unwrap();
}

/// Takes one claim on the queue head without admitting a provider.
pub(super) fn claim(app: &Workbench, id: &str) -> dispatch::HeadClaim {
    dispatch::claim_head(&app.writer().unwrap(), id).unwrap()
}

/// Makes the specification unavailable, so a dispatcher only ever waits.
fn make_unavailable(app: &Workbench, id: &str) {
    let mut state = app.writer().unwrap();
    state
        .store
        .connection
        .execute("UPDATE specifications SET available=0 WHERE id=?1", [id])
        .unwrap();
    state.publish_catalog().unwrap();
}

fn job_of<'a>(activity: &'a EditingActivity, id: &str) -> &'a EditingJob {
    activity.jobs.iter().find(|job| job.job_id == id).unwrap()
}

/// Decision 3 of the queue simplification (SPEC-008 D41): a request stopped by Stop or Quit ends
/// as Cancelled without pausing, and the next request is claimed at once; the stopped one offers
/// Retry.
#[test]
fn scheduling_stopped_request_lets_the_next_one_start() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let chat = new_conversation(&app, &fixture.specification_id, "The next request");
    let second = enqueue(&app, &chat, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    ended(&app, &first, "Running", AgentRunStatus::Stopped);
    match claim(&app, &fixture.specification_id) {
        dispatch::HeadClaim::Dispatch(claimed) => assert_eq!(claimed.0.job_id, second.run_id),
        _ => panic!("the request after a stopped one was not claimed"),
    }
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activity.paused);
    assert_eq!(activity.blocker, None);
    let stopped = job_of(&activity, &first.run_id);
    assert_eq!(stopped.state, EditingJobState::Cancelled);
    assert!(stopped.can_retry);
}

/// A failure pauses the queue with a typed reason; Retry queues the same input again at the same
/// position and resumes the queue. The specification is unavailable meanwhile, so the woken
/// dispatcher waits instead of pausing (a temporary refusal).
#[test]
fn scheduling_failure_pauses_with_its_reason_and_retry_resumes() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let chat = new_conversation(&app, &fixture.specification_id, "The next request");
    let second = enqueue(&app, &chat, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    ended(&app, &first, "Running", AgentRunStatus::Failed);
    assert!(matches!(
        claim(&app, &fixture.specification_id),
        dispatch::HeadClaim::Idle
    ));
    let paused = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(paused.paused && paused.needs_attention);
    assert_eq!(paused.pause_reason, Some(QueuePauseReason::RequestFailed));
    assert_eq!(
        paused.blocker.as_ref().map(|blocker| &blocker.job_ids),
        Some(&vec![first.run_id.clone()])
    );
    let failed = job_of(&paused, &first.run_id);
    assert!(failed.can_retry);
    // A stale version is refused and changes nothing.
    let retry_id = uuid::Uuid::new_v4().to_string();
    assert!(
        app.retry_editing_job(&first.run_id, failed.version + 1, &retry_id)
            .is_err()
    );

    make_unavailable(&app, &fixture.specification_id);
    let retried = app
        .retry_editing_job(&first.run_id, failed.version, &retry_id)
        .unwrap();
    assert!(!retried.paused);
    assert_eq!(retried.pause_reason, None);
    assert_eq!(retried.blocker, None);
    let old = job_of(&retried, &first.run_id);
    assert_eq!(old.state, EditingJobState::Skipped);
    assert_eq!(old.diagnostic.as_deref(), Some("Retried as a new request"));
    let again = job_of(&retried, &retry_id);
    assert_eq!(again.instruction, failed.instruction);
    assert_eq!(again.queue_position, Some(1));
    assert_eq!(job_of(&retried, &second.run_id).queue_position, Some(2));

    // The woken dispatcher waits for the specification and neither pauses nor fails anything.
    assert!(
        app.core
            .queue_wakeups()
            .await_waiting(&fixture.specification_id, WAKE_BOUND)
    );
    let waiting = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!waiting.paused);
    assert_eq!(job_of(&waiting, &retry_id).state, EditingJobState::Queued);
    assert_eq!(
        app.agent_run(&retry_id).unwrap().status,
        AgentRunStatus::Queued
    );
}

/// Dismissing a queued request's failure restarts it: the request runs again under a new identity
/// at its position and the paused queue resumes, in Sequential sessions and for the Single
/// worker's runs alike; the dismissed failure no longer pauses the queue.
#[test]
fn dismissing_a_queued_failure_retries_the_request_and_resumes_the_queue() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, mode);
        let first = enqueue(&app, &fixture.conversation_id, None);
        unpause_without_dispatch(&app, &fixture.specification_id);
        ended(&app, &first, "Running", AgentRunStatus::Failed);
        assert!(matches!(
            claim(&app, &fixture.specification_id),
            dispatch::HeadClaim::Idle
        ));
        let paused = app.editing_activity(&fixture.specification_id).unwrap();
        assert_eq!(paused.pause_reason, Some(QueuePauseReason::RequestFailed));

        make_unavailable(&app, &fixture.specification_id);
        app.dismiss_run_failure(&first.run_id).unwrap();
        let resumed = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(!resumed.paused, "{mode:?}");
        assert_eq!(resumed.pause_reason, None);
        assert_eq!(
            job_of(&resumed, &first.run_id).state,
            EditingJobState::Skipped
        );
        let again = resumed
            .jobs
            .iter()
            .find(|job| job.job_id != first.run_id)
            .expect("the request runs again");
        assert_eq!(again.state, EditingJobState::Queued);
        assert_eq!(again.queue_position, Some(1));
        // A repeated Dismiss changes nothing: no second retry, no refusal.
        app.dismiss_run_failure(&first.run_id).unwrap();
        let repeated = app.editing_activity(&fixture.specification_id).unwrap();
        assert_eq!(repeated.jobs.len(), resumed.jobs.len(), "{mode:?}");
        assert!(
            app.core
                .queue_wakeups()
                .await_waiting(&fixture.specification_id, WAKE_BOUND)
        );
        assert!(
            !app.editing_activity(&fixture.specification_id)
                .unwrap()
                .paused
        );
    }
}

/// Cancel-only removes one settled blocker, preserves immutable run/input/message evidence, and
/// makes an unpaused failed queue explicitly paused before any later request can be admitted.
#[test]
fn scheduling_cancel_settled_request_preserves_pause_history_and_dependencies() {
    for mode in [EditingMode::SequentialSessions, EditingMode::SingleWorker] {
        for (job_state, run_status, reason) in [
            (
                EditingJobState::Failed,
                AgentRunStatus::Failed,
                QueuePauseReason::RequestFailed,
            ),
            (
                EditingJobState::Rejected,
                AgentRunStatus::Completed,
                QueuePauseReason::ResultRejected,
            ),
            (
                EditingJobState::NeedsClarification,
                AgentRunStatus::Completed,
                QueuePauseReason::NeedsClarification,
            ),
        ] {
            let fixture = ProposalFixture::new();
            let app = restart_in_mode(&fixture, mode);
            let first = enqueue(&app, &fixture.conversation_id, None);
            let chat = new_conversation(
                &app,
                &fixture.specification_id,
                "Requires the skipped result",
            );
            let next = enqueue(&app, &chat, Some(&first.run_id));
            ended(&app, &first, &encoded(&job_state).unwrap(), run_status);
            {
                let writer = app.writer().unwrap();
                let mut retained = persistence::load(&writer.store.connection, &first.run_id)
                    .unwrap()
                    .unwrap();
                retained.provisional_text = "Retained provider response".into();
                if run_status == AgentRunStatus::Failed {
                    retained.error = Some("Original failure diagnostic".into());
                }
                persistence::save(&writer.store.connection, &retained).unwrap();
                pause_queue(&writer.store.connection, &fixture.specification_id, reason).unwrap();
            }
            if job_state == EditingJobState::Failed {
                unpause_without_dispatch(&app, &fixture.specification_id);
            }
            let before = app.editing_activity(&fixture.specification_id).unwrap();
            let version = job_of(&before, &first.run_id).version;
            let run = serde_json::to_string(&app.agent_run(&first.run_id).unwrap()).unwrap();
            let messages =
                serde_json::to_string(&app.list_messages(&fixture.conversation_id, 0).unwrap())
                    .unwrap();
            let input: String = fixture
                .database()
                .query_row(
                    "SELECT input FROM editing_jobs WHERE id=?1",
                    [&first.run_id],
                    |row| row.get(0),
                )
                .unwrap();
            let source = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
            assert!(app.cancel_queued_edit(&first.run_id, version + 1).is_err());
            assert_eq!(
                serde_json::to_string(&before).unwrap(),
                serde_json::to_string(&app.editing_activity(&fixture.specification_id).unwrap())
                    .unwrap()
            );

            let sequence = app.latest_change_sequence();
            app.cancel_queued_edit(&first.run_id, version).unwrap();
            let after = app.editing_activity(&fixture.specification_id).unwrap();
            assert!(after.paused);
            assert_eq!(after.pause_reason, Some(QueuePauseReason::User));
            assert_eq!(after.revision, before.revision + 1);
            assert!(after.blocker.is_none());
            let skipped = job_of(&after, &first.run_id);
            assert_eq!(skipped.state, EditingJobState::Skipped);
            assert_eq!(skipped.version, version + 1);
            assert_eq!(serde_json::to_string(&skipped.run).unwrap(), run);
            assert_eq!(
                serde_json::to_string(&app.list_messages(&fixture.conversation_id, 0).unwrap())
                    .unwrap(),
                messages
            );
            assert_eq!(
                fixture
                    .database()
                    .query_row(
                        "SELECT input FROM editing_jobs WHERE id=?1",
                        [&first.run_id],
                        |row| row.get::<_, String>(0)
                    )
                    .unwrap(),
                input
            );
            assert!(app.latest_change_sequence() > sequence);
            let queued = job_of(&after, &next.run_id);
            assert_eq!(queued.state, EditingJobState::Queued);
            assert_eq!(
                queued.requires_job_id.as_deref(),
                Some(first.run_id.as_str())
            );
            assert!(matches!(
                claim(&app, &fixture.specification_id),
                dispatch::HeadClaim::Idle
            ));
            assert_eq!(
                app.agent_run(&next.run_id).unwrap().status,
                AgentRunStatus::Queued
            );
            assert_eq!(
                std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
                source
            );
            assert!(
                !fixture
                    .root
                    .join("state/agent-runs")
                    .join(&next.run_id)
                    .exists()
            );

            // Only explicit continuation examines the dependency; skipping never fulfills it.
            unpause_without_dispatch(&app, &fixture.specification_id);
            assert!(matches!(
                claim(&app, &fixture.specification_id),
                dispatch::HeadClaim::Idle
            ));
            let dependent = app.editing_activity(&fixture.specification_id).unwrap();
            assert_eq!(
                job_of(&dependent, &next.run_id).state,
                EditingJobState::Failed
            );
            assert!(dependent.paused);
        }
    }
}

#[test]
fn scheduling_cancel_settled_request_preserves_other_blockers_and_pause_reasons() {
    for (other_state, pause_reason) in [
        (EditingJobState::Failed, QueuePauseReason::RequestFailed),
        (
            EditingJobState::RecoveryRequired,
            QueuePauseReason::RecoveryRequired,
        ),
        (
            EditingJobState::NeedsResubmission,
            QueuePauseReason::NeedsResubmission,
        ),
        (EditingJobState::Queued, QueuePauseReason::User),
        (EditingJobState::Queued, QueuePauseReason::Restart),
        (EditingJobState::Queued, QueuePauseReason::RestoreFailed),
    ] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let first = enqueue(&app, &fixture.conversation_id, None);
        let chat = new_conversation(&app, &fixture.specification_id, "Other request");
        let other = enqueue(&app, &chat, None);
        ended(&app, &first, "Failed", AgentRunStatus::Failed);
        if other_state != EditingJobState::Queued {
            ended(
                &app,
                &other,
                &encoded(&other_state).unwrap(),
                AgentRunStatus::Failed,
            );
        }
        pause_queue(
            &app.writer().unwrap().store.connection,
            &fixture.specification_id,
            pause_reason,
        )
        .unwrap();
        let before = app.editing_activity(&fixture.specification_id).unwrap();
        app.cancel_queued_edit(&first.run_id, job_of(&before, &first.run_id).version)
            .unwrap();
        let after = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(after.paused);
        assert_eq!(after.pause_reason, Some(pause_reason));
        assert_eq!(
            job_of(&after, &first.run_id).state,
            EditingJobState::Skipped
        );
        let unchanged = job_of(&after, &other.run_id);
        let original = job_of(&before, &other.run_id);
        assert_eq!(unchanged.state, original.state);
        assert_eq!(unchanged.version, original.version);
        assert_eq!(unchanged.instruction, original.instruction);
        assert_eq!(unchanged.requires_job_id, original.requires_job_id);
        assert_eq!(
            serde_json::to_string(&unchanged.run).unwrap(),
            serde_json::to_string(&original.run).unwrap()
        );
        assert!(matches!(
            claim(&app, &fixture.specification_id),
            dispatch::HeadClaim::Idle
        ));
    }
}

#[test]
fn scheduling_cancel_settled_request_refuses_active_review_recovery_and_parallel_work() {
    for (job_state, run_status, parallel) in [
        (EditingJobState::Running, AgentRunStatus::Running, false),
        (
            EditingJobState::WaitingForReview,
            AgentRunStatus::Completed,
            false,
        ),
        (
            EditingJobState::RecoveryRequired,
            AgentRunStatus::Interrupted,
            false,
        ),
        (EditingJobState::Failed, AgentRunStatus::Running, false),
        (EditingJobState::Failed, AgentRunStatus::Queued, false),
        (EditingJobState::Failed, AgentRunStatus::Interrupted, false),
        (EditingJobState::Failed, AgentRunStatus::Failed, true),
    ] {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let first = enqueue(&app, &fixture.conversation_id, None);
        // Enqueueing woke a dispatcher whose pass recovers runs without an owner; join it so it
        // cannot mark the run below Interrupted between the two activity reads.
        app.scheduling.stop_and_join().unwrap();
        ended(&app, &first, &encoded(&job_state).unwrap(), run_status);
        if parallel {
            app.writer()
                .unwrap()
                .store
                .connection
                .execute(
                    "UPDATE editing_jobs SET mode='ParallelSessions' WHERE id=?1",
                    [&first.run_id],
                )
                .unwrap();
        }
        let before = app.editing_activity(&fixture.specification_id).unwrap();
        assert!(
            app.cancel_queued_edit(&first.run_id, job_of(&before, &first.run_id).version)
                .is_err()
        );
        let after = app.editing_activity(&fixture.specification_id).unwrap();
        assert_eq!(
            serde_json::to_string(&after).unwrap(),
            serde_json::to_string(&before).unwrap()
        );
    }
}

/// A request whose required result was removed fails visibly when it reaches the head instead of
/// holding the queue with no action; Retry drops the prerequisite that can no longer arrive.
#[test]
fn scheduling_removed_prerequisite_fails_its_dependent_for_retry() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let first = enqueue(&app, &fixture.conversation_id, None);
    let chat = new_conversation(&app, &fixture.specification_id, "Depends on the first");
    let dependent = enqueue(&app, &chat, Some(&first.run_id));
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.cancel_queued_edit(&first.run_id, job_of(&activity, &first.run_id).version)
        .unwrap();
    unpause_without_dispatch(&app, &fixture.specification_id);
    assert!(matches!(
        claim(&app, &fixture.specification_id),
        dispatch::HeadClaim::Idle
    ));
    let paused = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(paused.pause_reason, Some(QueuePauseReason::RequestFailed));
    let failed = job_of(&paused, &dependent.run_id);
    assert_eq!(failed.state, EditingJobState::Failed);
    assert!(failed.can_retry);
    assert_eq!(
        app.agent_run(&dependent.run_id).unwrap().status,
        AgentRunStatus::Failed
    );
    make_unavailable(&app, &fixture.specification_id);
    let retry_id = uuid::Uuid::new_v4().to_string();
    let retried = app
        .retry_editing_job(&dependent.run_id, failed.version, &retry_id)
        .unwrap();
    assert!(!retried.paused);
    assert_eq!(job_of(&retried, &retry_id).requires_job_id, None);
}

/// A temporary refusal (an unavailable specification) leaves the head waiting: no pause, no
/// failure, nothing claimed.
#[test]
fn scheduling_temporary_refusal_waits_without_pausing() {
    let fixture = ProposalFixture::new();
    let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
    let job = enqueue(&app, &fixture.conversation_id, None);
    unpause_without_dispatch(&app, &fixture.specification_id);
    make_unavailable(&app, &fixture.specification_id);
    assert!(matches!(
        claim(&app, &fixture.specification_id),
        dispatch::HeadClaim::Wait
    ));
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert!(!activity.paused);
    assert_eq!(
        job_of(&activity, &job.run_id).state,
        EditingJobState::Queued
    );
}

/// Resume clears the session's "queue could not be restored" blocker of its specification.
#[test]
fn scheduling_resume_clears_the_restart_notice() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let spec = fixture.specification_id.clone();
    drop(app);
    // An unreadable mode makes the next activation fail for this specification.
    fixture
        .database()
        .execute(
            "UPDATE editing_specs SET selected_mode='Unreadable' WHERE specification_id=?1",
            [&spec],
        )
        .unwrap();
    let app = fixture.app();
    let is_activation = |blocker: &crate::RecoveryBlocker| {
        blocker.kind == crate::recovery::RecoveryBlockerKind::QueueActivation
            && blocker.scope
                == crate::recovery::RecoveryScope::Specification {
                    specification_id: spec.clone(),
                }
    };
    assert!(app.recovery_blockers().unwrap().iter().any(is_activation));
    fixture
        .database()
        .execute(
            "UPDATE editing_specs SET selected_mode=effective_mode WHERE specification_id=?1",
            [&spec],
        )
        .unwrap();
    let activity = app.editing_activity(&spec).unwrap();
    assert_eq!(activity.pause_reason, Some(QueuePauseReason::RestoreFailed));
    app.resume_editing_queue(&spec, activity.revision, false)
        .unwrap();
    assert!(!app.recovery_blockers().unwrap().iter().any(is_activation));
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
    capture::AFTER_SOURCES_FROZEN.with(|hook| {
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
        await_session_condition(|| {
            db.query_row(
                "SELECT cancel_requested FROM agent_reservations WHERE run_id=?1",
                [&run.run_id],
                |r| r.get::<_, bool>(0),
            )
            .unwrap()
        });
        release.send(()).unwrap();
        stop.join().unwrap().unwrap();
        await_session_condition(|| {
            app.editing_activity(&fixture.specification_id)
                .unwrap()
                .jobs
                .iter()
                .any(|j| j.job_id == run.run_id && j.can_resume)
        });
    });
    app.scheduling.stop_and_join().unwrap();
    assert_eq!(
        app.agent_run(&run.run_id).unwrap().status,
        AgentRunStatus::Stopped
    );
    expire_session_stop(&fixture.database(), &run.run_id);
    assert!(
        !app.dispatch_editing_head(&fixture.specification_id)
            .unwrap()
    );
    let view = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(view.jobs[0].state, EditingJobState::Skipped);
    // A skipped prerequisite fails its dependent visibly, offering Retry without it.
    assert!(view.paused);
    assert_eq!(view.pause_reason, Some(QueuePauseReason::RequestFailed));
    assert!(job_of(&view, &dependent.run_id).can_retry);
    assert_eq!(
        app.agent_run(&dependent.run_id).unwrap().status,
        AgentRunStatus::Failed
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("spec/README.md")).unwrap(),
        "# Original\r\nCafé 🚀\r\n"
    );
}

#[test]
fn scheduling_session_controls_dequeue_ask_is_atomic_and_preserves_siblings() {
    for mode in [EditingMode::SequentialSessions] {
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
        // An ask runs beside the discussion's queued work and leaves it queued (`agent::asks`).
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
        // A Single worker job runs in its own context, so Ask leaves it queued.
        let withdrawn = if mode == EditingMode::SequentialSessions {
            EditingJobState::Skipped
        } else {
            EditingJobState::Queued
        };
        assert_eq!(job_of(&updated, &first.run_id).state, withdrawn);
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
            assert!(!view.jobs[0].can_resume);
            // Ask shares only a Sequential chat's context; Single worker jobs never block it.
            if mode == EditingMode::SequentialSessions {
                assert!(
                    app.dequeue_editing_session(&fixture.conversation_id, view.revision)
                        .is_err()
                );
            }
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
            assert!(stopped.can_resume);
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
                expire_session_stop(&db, &first.run_id);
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

/// Moves a job's session-stop deadline into the past, as if its continuation window elapsed.
fn expire_session_stop(db: &rusqlite::Connection, job_id: &str) {
    db.execute(
        "UPDATE editing_jobs SET session_stop_until=julianday('now')-1 WHERE id=?1",
        [job_id],
    )
    .unwrap();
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

/// Posts a person's follow-up in `conversation`.
fn post_reply(app: &Workbench, conversation: &str, text: &str) {
    let draft = app
        .start_reply_draft(conversation, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, text)
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
}

/// Runs the queue head's claimed job to a completed Request edit result that writes `files` into
/// its workspace, as the provider would (the configured provider is missing, so the admitted run
/// ends first and is set running again).
fn complete_job(app: &Workbench, job: &AgentRun, files: &[(&str, &str)]) {
    let mut run = action_tests::await_terminal(app, &job.run_id);
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    edit_workspace(app, &run, files);
    let output = output::FinalOutput::parse("Revised", false).unwrap();
    output::commit(&app.core, &run, &output).unwrap();
}

/// Sequential sessions: discussion A's job waits for review with a pending proposal, discussion
/// B's job is queued behind it, and A's follow-up is enqueued as A's revision job. Returns
/// (A's waiting job, B's job, A's revision job).
fn revision_queue(fixture: &ProposalFixture, app: &Workbench) -> (AgentRun, AgentRun, AgentRun) {
    let spec = &fixture.specification_id;
    let waiting = enqueue(app, &fixture.conversation_id, None);
    let other = new_conversation(app, spec, "Edit after A");
    let queued = enqueue(app, &other, None);
    unpause_without_dispatch(app, spec);
    app.dispatch_editing_head(spec).unwrap();
    complete_job(app, &waiting, &[("README.md", "# First\r\n")]);
    app.dispatch_editing_head(spec).unwrap();
    let activity = app.editing_activity(spec).unwrap();
    assert_eq!(
        job_of(&activity, &waiting.run_id).state,
        EditingJobState::WaitingForReview
    );
    // The follow-up is enqueued while the queue is paused, so no background dispatcher claims it.
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "UPDATE editing_specs SET paused=1 WHERE specification_id=?1",
            [spec],
        )
        .unwrap();
    post_reply(app, &fixture.conversation_id, "Shorter title, please");
    let revision = enqueue(app, &fixture.conversation_id, None);
    unpause_without_dispatch(app, spec);
    let (supersedes, ordinal, waiting_ordinal): (Option<String>, i64, i64) = fixture
        .database()
        .query_row(
            "SELECT supersedes_job_id,ordinal,(SELECT ordinal FROM editing_jobs WHERE id=?2)
             FROM editing_jobs WHERE id=?1",
            params![revision.run_id, waiting.run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(supersedes.as_deref(), Some(waiting.run_id.as_str()));
    assert_eq!(ordinal, waiting_ordinal);
    (waiting, queued, revision)
}

fn job_state(fixture: &ProposalFixture, id: &str) -> String {
    fixture
        .database()
        .query_row("SELECT state FROM editing_jobs WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .unwrap()
}

/// Revision jobs at the queue head (SPEC-016 REQ-102.8).
mod revision_dispatch {
    use super::*;

    /// SCN-325 (REQ-102.8): a follow-up in a discussion whose job waits for review runs ahead of the
    /// queue as that job's revision; its proposal replaces the pending one, the waiting job becomes
    /// Superseded and the next discussion keeps waiting behind the revision.
    #[test]
    fn a_revision_job_runs_ahead_of_its_waiting_job() {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let (waiting, queued, revision) = revision_queue(&fixture, &app);
        let pending = app.agent_run_proposal(&waiting.run_id).unwrap().unwrap();

        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        assert_ne!(
            app.agent_run(&revision.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        assert_eq!(
            app.agent_run(&queued.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        complete_job(&app, &revision, &[("README.md", "# Second\r\n")]);

        let revised = app.agent_run_proposal(&revision.run_id).unwrap().unwrap();
        assert_eq!(
            revised.predecessor_id.as_deref(),
            Some(pending.proposal_id.as_str())
        );
        assert_eq!(job_state(&fixture, &waiting.run_id), "Superseded");
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        let activity = app.editing_activity(&fixture.specification_id).unwrap();
        assert_eq!(
            job_of(&activity, &revision.run_id).state,
            EditingJobState::WaitingForReview
        );
        assert_eq!(
            job_of(&activity, &queued.run_id).state,
            EditingJobState::Queued
        );
        assert!(matches!(
            claim(&app, &fixture.specification_id),
            dispatch::HeadClaim::Wait
        ));
    }

    /// A stopped revision keeps its workspace changes as a suggestion; like a completed revision's,
    /// it replaces the pending one and the waiting job becomes Superseded, so only one version of
    /// the job waits for review.
    #[test]
    fn a_stopped_revision_supersedes_its_waiting_job() {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let (waiting, _, revision) = revision_queue(&fixture, &app);
        let pending = app.agent_run_proposal(&waiting.run_id).unwrap().unwrap();

        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        let mut run = action_tests::await_terminal(&app, &revision.run_id);
        run.status = AgentRunStatus::Running;
        persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
        edit_workspace(&app, &run, &[("README.md", "# Stopped\r\n")]);
        run.status = AgentRunStatus::Stopped;
        assert!(output::commit_stopped(&app.core, &run).unwrap());

        let revised = app.agent_run_proposal(&revision.run_id).unwrap().unwrap();
        assert_eq!(
            revised.predecessor_id.as_deref(),
            Some(pending.proposal_id.as_str())
        );
        assert_eq!(job_state(&fixture, &waiting.run_id), "Superseded");
    }

    /// SCN-332 (REQ-102.8): a revision that publishes nothing leaves the waiting job and its pending
    /// proposal as they were, and the next discussion still waits behind it.
    #[test]
    fn a_revision_that_publishes_nothing_keeps_the_queue_waiting() {
        let fixture = ProposalFixture::new();
        let app = restart_in_mode(&fixture, EditingMode::SequentialSessions);
        let (waiting, queued, revision) = revision_queue(&fixture, &app);
        let pending = app.agent_run_proposal(&waiting.run_id).unwrap().unwrap();

        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        complete_job(&app, &revision, &[]);

        assert!(app.agent_run_proposal(&revision.run_id).unwrap().is_none());
        assert_eq!(
            app.read_proposal(&pending.proposal_id)
                .unwrap()
                .summary
                .status,
            crate::review::ProposalStatus::Pending
        );
        app.dispatch_editing_head(&fixture.specification_id)
            .unwrap();
        assert_eq!(job_state(&fixture, &waiting.run_id), "WaitingForReview");
        assert_eq!(
            app.agent_run(&queued.run_id).unwrap().status,
            AgentRunStatus::Queued
        );
        assert!(matches!(
            claim(&app, &fixture.specification_id),
            dispatch::HeadClaim::Wait
        ));
    }
}

/// The digest the run's frozen context records for `path`: its workspace base (SPEC-016 DD-02),
/// which the capture keeps as `sources` without copying the specification.
fn captured_digest(fixture: &ProposalFixture, run_id: &str, path: &str) -> String {
    let manifest: String = fixture
        .database()
        .query_row(
            "SELECT manifest FROM agent_captures WHERE run_id=?1",
            [run_id],
            |r| r.get(0),
        )
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    manifest["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|source| source["relative_path"] == path)
        .unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_owned()
}

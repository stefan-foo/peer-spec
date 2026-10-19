//! Worker-run filtering, ported from `AgentRunPresentation.isWorkerRun`, `activeRun` and
//! `latestRun`: a Single worker's runs are not the discussion's own.
use super::*;
use crate::agent::{AgentCaptureState, AgentRunStatus};
use crate::review::test_support::ProposalFixture;
use rusqlite::params;

fn insert_run(
    app: &Workbench,
    fixture: &ProposalFixture,
    id: &str,
    status: AgentRunStatus,
) -> AgentRun {
    let run = AgentRun {
        run_id: id.into(),
        conversation_id: fixture.conversation_id.clone(),
        specification_id: Some(fixture.specification_id.clone()),
        project_id: None,
        captured_message_version: 1,
        context_id: uuid::Uuid::new_v4().to_string(),
        excluded_files: Vec::new(),
        discarded_files: Vec::new(),
        workspace_notes: Vec::new(),
        trailer_issue: None,
        context_refused: false,
        status,
        requested_model: crate::agent::ModelRef::codex("fixture"),
        requested_reasoning_effort: "high".into(),
        effective_model: None,
        effective_reasoning_effort: None,
        provisional_text: String::new(),
        provisional_html: None,
        error: None,
        question_request: None,
        capture: AgentCaptureState::Pending,
    };
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
            params![
                id,
                fixture.conversation_id,
                serde_json::to_string(&run).unwrap()
            ],
        )
        .unwrap();
    run
}

fn insert_job(
    app: &Workbench,
    fixture: &ProposalFixture,
    id: &str,
    mode: &str,
    reconciliation_run: Option<&str>,
) {
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,reconciliation_run_id)
             VALUES(?1,?2,?3,?4,0,(SELECT COALESCE(MAX(ordinal),0)+1 FROM editing_jobs),'{}','digest',?5)",
            params![
                id,
                fixture.specification_id,
                fixture.conversation_id,
                mode,
                reconciliation_run
            ],
        )
        .unwrap();
}

fn worker_flags(app: &Workbench, conversation: &str) -> Vec<(String, bool)> {
    app.list_agent_run_summaries(conversation)
        .unwrap()
        .into_iter()
        .map(|summary| (summary.run.run_id, summary.is_worker_run))
        .collect()
}

fn ids(app: &Workbench, conversation: &str) -> (Option<String>, Option<String>) {
    let snapshot = app.conversation_snapshot(conversation).unwrap();
    (snapshot.active_run_id, snapshot.latest_run_id)
}

#[test]
fn a_discussion_with_only_a_settled_run_has_that_run_as_latest_and_none_active() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    assert_eq!(
        ids(&app, &fixture.conversation_id),
        (None, Some(fixture.run_id.clone()))
    );
    assert_eq!(
        worker_flags(&app, &fixture.conversation_id),
        [(fixture.run_id.clone(), false)]
    );
}

#[test]
fn the_newest_active_personal_run_is_active_and_the_newest_personal_run_is_latest() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    insert_run(&app, &fixture, "personal-running", AgentRunStatus::Running);
    insert_run(&app, &fixture, "personal-queued", AgentRunStatus::Queued);
    // A queued run is not in progress, but it is the newest personal run.
    assert_eq!(
        ids(&app, &fixture.conversation_id),
        (
            Some("personal-running".into()),
            Some("personal-queued".into())
        )
    );
}

#[test]
fn every_status_that_runs_a_provider_turn_is_active() {
    for (status, active) in [
        (AgentRunStatus::Preparing, true),
        (AgentRunStatus::Running, true),
        (AgentRunStatus::WaitingForAnswers, true),
        (AgentRunStatus::Applying, true),
        (AgentRunStatus::Queued, false),
        (AgentRunStatus::Completed, false),
        (AgentRunStatus::Stopped, false),
        (AgentRunStatus::Failed, false),
        (AgentRunStatus::Interrupted, false),
    ] {
        assert_eq!(status.is_active(), active, "{status:?}");
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        insert_run(&app, &fixture, "subject", status);
        assert_eq!(
            ids(&app, &fixture.conversation_id).0.as_deref(),
            active.then_some("subject"),
            "{status:?}"
        );
    }
}

#[test]
fn single_worker_runs_are_marked_and_never_active_or_latest() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    insert_run(&app, &fixture, "worker-run", AgentRunStatus::Running);
    insert_job(&app, &fixture, "worker-run", "SingleWorker", None);
    assert_eq!(
        ids(&app, &fixture.conversation_id),
        (None, Some(fixture.run_id.clone()))
    );
    assert_eq!(
        worker_flags(&app, &fixture.conversation_id),
        [
            ("worker-run".to_owned(), true),
            (fixture.run_id.clone(), false)
        ]
    );
}

#[test]
fn a_reconciliation_run_of_a_worker_job_is_a_worker_run() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    insert_run(&app, &fixture, "worker-job", AgentRunStatus::Completed);
    insert_run(&app, &fixture, "worker-reconcile", AgentRunStatus::Running);
    insert_job(
        &app,
        &fixture,
        "worker-job",
        "SingleWorker",
        Some("worker-reconcile"),
    );
    assert_eq!(
        ids(&app, &fixture.conversation_id),
        (None, Some(fixture.run_id.clone()))
    );
    assert_eq!(
        worker_flags(&app, &fixture.conversation_id)
            .into_iter()
            .filter(|(_, worker)| *worker)
            .count(),
        2
    );
}

#[test]
fn queued_sequential_and_parallel_jobs_are_the_discussions_own_runs() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    insert_run(&app, &fixture, "sequential", AgentRunStatus::Queued);
    insert_job(&app, &fixture, "sequential", "SequentialSessions", None);
    insert_run(&app, &fixture, "parallel", AgentRunStatus::Running);
    insert_job(&app, &fixture, "parallel", "ParallelSessions", None);
    assert_eq!(
        ids(&app, &fixture.conversation_id),
        (Some("parallel".into()), Some("parallel".into()))
    );
    assert!(
        worker_flags(&app, &fixture.conversation_id)
            .iter()
            .all(|(_, worker)| !worker)
    );
}

#[test]
fn summaries_list_the_newest_runs_first_and_carry_the_exact_snapshot() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let newest = insert_run(&app, &fixture, "newest", AgentRunStatus::Running);
    let summaries = app
        .list_agent_run_summaries(&fixture.conversation_id)
        .unwrap();
    assert_eq!(summaries[0].run.run_id, newest.run_id);
    assert_eq!(summaries[0].run.status, AgentRunStatus::Running);
    assert_eq!(summaries.len(), 2);
    let legacy = app.list_agent_runs(&fixture.conversation_id).unwrap();
    assert_eq!(
        legacy
            .iter()
            .map(|run| run.run_id.clone())
            .collect::<Vec<_>>(),
        summaries
            .iter()
            .map(|summary| summary.run.run_id.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn an_unknown_conversation_is_an_error() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    assert!(app.list_agent_run_summaries("missing").is_err());
    assert!(app.conversation_snapshot("missing").is_err());
}

//! Asks beside the discussion's turn: admitted while the turn cooks in every editing mode, kept
//! apart from the discussion's context, fence and workspace, one at a time per discussion, a
//! queued follow-up switched to ask, and the running-agent capacity. The fixture's run stands for
//! the discussion's turn (its lease is held so recovery leaves it running); the configured
//! executable is missing, so an admitted ask fails after capture.
use crate::agent::output::action_tests::{await_terminal, configure, reply};
use crate::agent::scheduling::EditingMode;
use crate::agent::{
    AgentActionIntent, AgentRun, AgentRunStatus, FollowUpAsked, FollowUpMode, FollowUpReceipt,
    FollowUpRequest, RunLease, SubmitAction, persistence,
};
use crate::review::test_support::ProposalFixture;
use crate::{Workbench, WorkbenchError};

/// The fixture's run as the discussion's turn in progress; keep the lease while it runs.
fn cooking(app: &Workbench, fixture: &ProposalFixture) -> RunLease {
    let lease = RunLease::acquire(&fixture.root.join("state"), &fixture.run_id)
        .unwrap()
        .unwrap();
    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Running;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    lease
}

/// Posts `text` in the fixture's discussion and admits an answer-only turn for it.
fn ask(app: &Workbench, fixture: &ProposalFixture, text: &str) -> Result<AgentRun, WorkbenchError> {
    reply(app, &fixture.conversation_id, text);
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    app.begin_agent_action(
        &fixture.conversation_id,
        &uuid::Uuid::new_v4().to_string(),
        version,
        &trigger.id,
        AgentActionIntent::Answer,
        None,
    )
}

/// Every row of `sql`, each column in its debug form, for an unchanged-state comparison.
fn rows(app: &Workbench, sql: &str, parameter: &str) -> Vec<Vec<String>> {
    let state = app.writer().unwrap();
    let mut query = state.store.connection.prepare(sql).unwrap();
    let columns = query.column_count();
    query
        .query_map([parameter], |row| {
            (0..columns)
                .map(|column| Ok(format!("{:?}", row.get_ref(column)?)))
                .collect()
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn count(app: &Workbench, sql: &str, parameter: &str) -> i64 {
    app.writer()
        .unwrap()
        .store
        .connection
        .query_row(sql, [parameter], |row| row.get(0))
        .unwrap()
}

fn select_mode(app: &Workbench, fixture: &ProposalFixture, mode: EditingMode) {
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    app.select_editing_mode(&fixture.specification_id, mode, activity.revision)
        .unwrap();
    let activity = app.editing_activity(&fixture.specification_id).unwrap();
    assert_eq!(activity.effective_mode, mode);
}

/// An ask is admitted while the discussion's turn cooks, in every editing mode, and runs in an
/// ask context of its own: the discussion's open context, its continuity fence and its agent
/// workspace are untouched, the turn stays the discussion's turn and nothing reserves the
/// discussion's personal slot for the ask.
#[test]
fn an_ask_runs_beside_a_cooking_turn_in_every_mode_and_keeps_out_of_its_context() {
    for mode in [
        EditingMode::ParallelSessions,
        EditingMode::SequentialSessions,
        EditingMode::SingleWorker,
    ] {
        let fixture = ProposalFixture::new();
        configure(&fixture);
        let app = fixture.app();
        select_mode(&app, &fixture, mode);
        let _turn = cooking(&app, &fixture);
        let main_context = app.agent_run(&fixture.run_id).unwrap().context_id;
        let contexts = |app: &Workbench| {
            rows(
                app,
                "SELECT * FROM agent_contexts WHERE conversation_id=?1",
                &fixture.conversation_id,
            )
        };
        let fence = |app: &Workbench| {
            rows(
                app,
                "SELECT * FROM agent_continuity WHERE context_id=?1",
                &main_context,
            )
        };
        let workspace = |app: &Workbench| {
            rows(
                app,
                "SELECT * FROM agent_workspaces WHERE context_id=?1",
                &main_context,
            )
        };
        let before = (contexts(&app), fence(&app), workspace(&app));

        let asked = ask(&app, &fixture, "Why this heading?")
            .unwrap_or_else(|error| panic!("{mode:?}: the ask is refused: {error}"));
        assert_ne!(asked.context_id, main_context, "{mode:?}");
        assert_eq!(
            count(
                &app,
                "SELECT COUNT(*) FROM agent_asks WHERE run_id=?1",
                &asked.run_id
            ),
            1,
            "{mode:?}: the run is an ask beside the turn"
        );
        assert_eq!(
            super::super::discussion_turn_id(&app.core.reads().unwrap(), &fixture.conversation_id)
                .unwrap()
                .as_deref(),
            Some(fixture.run_id.as_str()),
            "{mode:?}: the turn stays the discussion's turn"
        );
        let ended = await_terminal(&app, &asked.run_id);
        assert_eq!(ended.status, AgentRunStatus::Failed, "{mode:?}");
        assert_eq!(
            count(
                &app,
                "SELECT COUNT(*) FROM agent_workspaces WHERE context_id=?1 OR running_run_id=?1",
                &asked.context_id
            ),
            0,
            "{mode:?}: an ask reserves no agent workspace"
        );
        assert_eq!(
            count(
                &app,
                "SELECT COUNT(*) FROM editing_jobs WHERE id=?1",
                &asked.run_id
            ),
            0,
            "{mode:?}: an ask joins no editing queue"
        );
        assert_eq!(
            (contexts(&app), fence(&app), workspace(&app)),
            before,
            "{mode:?}: the discussion's context, fence and workspace are unchanged"
        );
    }
}

/// While an ask is in progress, a new ask of the discussion is refused at admission and a
/// queued ask waits for it, beside the turn's own follow-ups; the ask's end delivers it, and the
/// turn's follow-up still waits for the turn.
#[test]
fn a_second_ask_waits_for_the_first_and_runs_when_it_ends() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    // The fixture's run is the ask in progress.
    let lease = cooking(&app, &fixture);
    app.writer()
        .unwrap()
        .store
        .connection
        .execute(
            "INSERT INTO agent_asks(run_id,conversation_id) VALUES(?1,?2)",
            [&fixture.run_id, &fixture.conversation_id],
        )
        .unwrap();
    assert!(matches!(
        ask(&app, &fixture, "And this one?"),
        Err(WorkbenchError::Conflict(message)) if message.contains("already answering")
    ));
    let queue = |text: &str, mode: FollowUpMode| {
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, text)
            .unwrap();
        app.queue_follow_up(FollowUpRequest {
            draft_id: draft.id.clone(),
            draft_revision: draft.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: crate::files::digest(draft.body.as_bytes()),
            answer_only: mode == FollowUpMode::Ask,
            choice: None,
            steer: false,
        })
        .unwrap()
    };
    let FollowUpReceipt::Queued {
        follow_up_id: waiting_ask,
        ..
    } = queue("What about the rules?", FollowUpMode::Ask)
    else {
        panic!("a second ask waits for the first");
    };

    let mut run = app.agent_run(&fixture.run_id).unwrap();
    run.status = AgentRunStatus::Completed;
    persistence::save(&app.writer().unwrap().store.connection, &run).unwrap();
    drop(lease);
    app.settle_follow_ups(
        &fixture.run_id,
        false,
        &super::super::WorkerPhase::default(),
    );

    let listed = app.list_follow_ups(&fixture.conversation_id).unwrap();
    assert!(
        listed.follow_ups.iter().all(|f| f.id != waiting_ask),
        "the ask's end delivers the waiting ask"
    );
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "What about the rules?");
    let delivered = &app.list_agent_runs(&fixture.conversation_id).unwrap()[0];
    assert_ne!(delivered.run_id, fixture.run_id);
    await_terminal(&app, &delivered.run_id);
}

/// A follow-up waiting for the cooking turn that is switched to ask leaves the queue and runs at
/// once as an ask beside the turn; while another ask is in progress it becomes a waiting ask.
#[test]
fn a_queued_follow_up_switched_to_ask_runs_at_once() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let _turn = cooking(&app, &fixture);
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, "Explain the order")
        .unwrap();
    let receipt = app
        .queue_follow_up(FollowUpRequest {
            draft_id: draft.id.clone(),
            draft_revision: draft.revision,
            submission_id: uuid::Uuid::new_v4().to_string(),
            content_digest: crate::files::digest(draft.body.as_bytes()),
            answer_only: false,
            choice: None,
            steer: false,
        })
        .unwrap();
    let FollowUpReceipt::Queued { follow_up_id, .. } = receipt else {
        panic!("a message to the agent waits for its turn: {receipt:?}");
    };
    let version = app
        .list_follow_ups(&fixture.conversation_id)
        .unwrap()
        .follow_ups[0]
        .version;

    let FollowUpAsked::Sent(delivery) = app.ask_follow_up_now(&follow_up_id, version).unwrap()
    else {
        panic!("no ask is in progress, so the follow-up runs now");
    };
    let SubmitAction::TurnStarted { run_id } = delivery.action else {
        panic!("the ask starts now: {:?}", delivery.action);
    };
    assert!(
        app.list_follow_ups(&fixture.conversation_id)
            .unwrap()
            .follow_ups
            .is_empty()
    );
    assert_eq!(
        count(
            &app,
            "SELECT COUNT(*) FROM agent_asks WHERE run_id=?1",
            &run_id
        ),
        1,
        "it runs beside the cooking turn"
    );
    let posted = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    assert_eq!(posted.body, "Explain the order");
    await_terminal(&app, &run_id);
}

/// An ask written while the turn cooks runs now beside it, sent with Enter or as a steer: it never
/// waits for the turn and never steers a turn that does not answer only.
#[test]
fn an_ask_written_during_a_cooking_turn_runs_now() {
    for steer in [false, true] {
        let fixture = ProposalFixture::new();
        configure(&fixture);
        let app = fixture.app();
        let _turn = cooking(&app, &fixture);
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, "Why this order?")
            .unwrap();
        let receipt = app
            .queue_follow_up(FollowUpRequest {
                draft_id: draft.id.clone(),
                draft_revision: draft.revision,
                submission_id: uuid::Uuid::new_v4().to_string(),
                content_digest: crate::files::digest(draft.body.as_bytes()),
                answer_only: true,
                choice: None,
                steer,
            })
            .unwrap();
        let FollowUpReceipt::Submitted { receipt } = receipt else {
            panic!("steer {steer}: the ask waited: {receipt:?}");
        };
        let SubmitAction::TurnStarted { run_id } = receipt.action else {
            panic!("steer {steer}: the ask did not start: {:?}", receipt.action);
        };
        assert_eq!(
            count(
                &app,
                "SELECT COUNT(*) FROM agent_asks WHERE run_id=?1",
                &run_id
            ),
            1
        );
        await_terminal(&app, &run_id);
    }
}

/// An ask counts toward the running-agent capacity like any run.
#[test]
fn an_ask_counts_toward_the_running_agent_capacity() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let _turn = cooking(&app, &fixture);
    {
        let state = app.writer().unwrap();
        for index in 0..super::super::AGENT_CAPACITY {
            let run = format!("elsewhere-{index}");
            state
                .store
                .connection
                .execute(
                    "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,'{}')",
                    [&run, &fixture.conversation_id],
                )
                .unwrap();
            state
                .store
                .connection
                .execute(
                    "INSERT INTO agent_reservations(run_id,conversation_id,editing_worker,
                         specification_id,owner_id) VALUES(?1,?2,1,?3,'self')",
                    [&run, &fixture.conversation_id, &fixture.specification_id],
                )
                .unwrap();
        }
    }
    let refused = ask(&app, &fixture, "Is there room?").unwrap_err();
    assert_eq!(
        refused.to_string(),
        super::super::capacity_reached().to_string()
    );
}

//! Retries of a failed run: the person's Retry resends their words even when the context received
//! them, a newer run supersedes it, and the automatic retry goes on for a passing failure and runs
//! once for any other. The configured executable is missing, so every admitted turn fails after
//! capture; no provider runs.
use super::*;
use crate::agent::output::action_tests::{await_terminal, configure};
use crate::agent::{AgentActionIntent, RunFailureKind};
use crate::review::test_support::ProposalFixture;
use std::time::Duration;

/// A failed run of the fixture discussion's comment, admitted and ended as a real turn is.
fn failed_turn(app: &Workbench, fixture: &ProposalFixture) -> (AgentRun, String) {
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    let ended = await_terminal(app, &run.run_id);
    assert_eq!(ended.status, AgentRunStatus::Failed, "{:?}", ended.error);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    (ended, trigger.body)
}

/// The request and the repeat flag a run's admission froze.
fn frozen_request(app: &Workbench, run_id: &str) -> (String, bool) {
    let frozen = serde_json::to_value(
        persistence::admission(&app.writer().unwrap().store.connection, run_id).unwrap(),
    )
    .unwrap();
    (
        frozen["manifest"]["prompt_input"]["request"]
            .as_str()
            .unwrap()
            .to_owned(),
        frozen["manifest"]["repeats_request"] == true,
    )
}

/// Retry after a turn whose context already received the message (the provider acknowledged it,
/// then failed) sends the person's words again, not "Continue", and keeps the message among the
/// turn's messages; once the discussion went on, the failed run is not retried.
#[test]
fn retry_resends_the_persons_words_and_a_newer_run_supersedes_it() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let (failed, body) = failed_turn(&app, &fixture);
    let trigger = app.agent_action(&failed.run_id).unwrap().trigger_message_id;
    let version = app
        .list_messages(&fixture.conversation_id, 0)
        .unwrap()
        .into_iter()
        .find(|message| message.id == trigger)
        .unwrap()
        .version;
    {
        let state = app.writer().unwrap();
        state
            .store
            .connection
            .execute(
                "INSERT INTO agent_continuity(context_id,sent_messages) VALUES(?1,?2)
                 ON CONFLICT(context_id) DO UPDATE SET sent_messages=excluded.sent_messages,pending_run_id=NULL",
                params![
                    failed.context_id,
                    serde_json::to_string(&vec![(&trigger, version)]).unwrap()
                ],
            )
            .unwrap();
    }
    let retry_id = uuid::Uuid::new_v4().to_string();
    let retried = app.retry_failed_run(&failed.run_id, &retry_id).unwrap();
    assert_eq!(retried.run_id, retry_id);
    assert_eq!(
        app.retry_failed_run(&failed.run_id, &retry_id)
            .unwrap()
            .run_id,
        retry_id,
        "an identical retry returns the admitted run"
    );
    assert_eq!(frozen_request(&app, &retry_id), (body, true));
    assert_eq!(
        app.agent_action(&retry_id).unwrap().trigger_message_id,
        trigger
    );
    await_terminal(&app, &retry_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    let refused = app
        .retry_failed_run(&failed.run_id, &uuid::Uuid::new_v4().to_string())
        .unwrap_err();
    assert!(matches!(refused, WorkbenchError::Conflict(_)), "{refused}");
}

/// A turn that ended without output is retried once on its own, repeating the request and
/// recording which run it retries; the retry's own failure is not retried again, and a failure
/// that would repeat (a provider that is not set up) or a turn that asked a question is not
/// retried at all.
#[test]
fn a_failure_before_any_output_is_retried_automatically_once() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let (mut failed, body) = failed_turn(&app, &fixture);
    failed.failure_kind = Some(RunFailureKind::ProviderSetup);
    persistence::save(&app.writer().unwrap().store.connection, &failed).unwrap();
    assert!(!app.start_automatic_retry(&failed.run_id, false).unwrap());
    failed.failure_kind = Some(RunFailureKind::NoOutput);
    persistence::save(&app.writer().unwrap().store.connection, &failed).unwrap();
    assert!(
        !app.start_automatic_retry(&failed.run_id, true).unwrap(),
        "a stop ends it"
    );
    let question = |sql: &str| {
        app.writer()
            .unwrap()
            .store
            .connection
            .execute(sql, [&failed.run_id])
            .unwrap();
    };
    question(
        "INSERT INTO agent_question_drafts(run_id,request_id,request,answers) VALUES(?1,'q','{}','{}')",
    );
    assert!(
        !app.start_automatic_retry(&failed.run_id, false).unwrap(),
        "a turn that asked a question"
    );
    question("DELETE FROM agent_question_drafts WHERE run_id=?1");
    let before = app.core.changes().latest_sequence();
    assert!(app.start_automatic_retry(&failed.run_id, false).unwrap());
    assert!(
        app.core.changes().notices_after(before).into_iter().any(|notice| matches!(
            &notice.kind,
            crate::ChangeKind::ConversationChanged { conversation_id, .. } if *conversation_id == fixture.conversation_id
        )),
        "the discussion's readers learn of the retry"
    );
    let retry = app.list_agent_runs(&fixture.conversation_id).unwrap()[0].clone();
    assert_ne!(retry.run_id, failed.run_id);
    assert_eq!(frozen_request(&app, &retry.run_id), (body, true));
    assert_eq!(
        automatic_retry_reason(&*app.core.reads().unwrap(), &retry.run_id).unwrap(),
        Some((failed.error.clone().unwrap(), 0))
    );
    app.stop_agent(&retry.run_id).unwrap();
    let mut ended = await_terminal(&app, &retry.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
    ended.status = AgentRunStatus::Failed;
    ended.failure_kind = Some(RunFailureKind::NoOutput);
    persistence::save(&app.writer().unwrap().store.connection, &ended).unwrap();
    assert!(
        !app.start_automatic_retry(&ended.run_id, false).unwrap(),
        "one automatic retry per action"
    );
}

#[test]
fn retries_wait_twice_as_long_each_time_up_to_two_minutes() {
    let waits: Vec<u64> = (1..=8).map(|attempt| delay(attempt).as_secs()).collect();
    assert_eq!(waits, [5, 10, 20, 40, 80, 120, 120, 120]);
    assert_eq!(delay(u32::MAX), LONGEST_DELAY);
}

/// A passing failure is retried again after its retry failed too, counting the attempts across the
/// runs, and a message sent meanwhile waits for the retries instead of ending them. A failure of
/// another kind ends them.
#[test]
fn a_passing_failure_is_retried_until_it_passes() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let (mut failed, body) = failed_turn(&app, &fixture);
    for attempt in 1..=3 {
        failed.status = AgentRunStatus::Failed;
        failed.failure_kind = Some(RunFailureKind::Transient);
        failed.error = Some("The connection was lost.".into());
        persistence::save(&app.writer().unwrap().store.connection, &failed).unwrap();
        assert!(app.start_automatic_retry(&failed.run_id, false).unwrap());
        let retry = app.list_agent_runs(&fixture.conversation_id).unwrap()[0].clone();
        assert_ne!(retry.run_id, failed.run_id);
        assert_eq!(frozen_request(&app, &retry.run_id), (body.clone(), true));
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while app
            .agent_run(&retry.run_id)
            .unwrap()
            .capacity_retry
            .is_none()
        {
            assert!(std::time::Instant::now() < deadline, "no countdown");
            std::thread::sleep(Duration::from_millis(10));
        }
        let waiting = app.agent_run(&retry.run_id).unwrap();
        assert_eq!(waiting.retry_attempt, attempt);
        assert_eq!(
            u64::from(waiting.capacity_retry.unwrap().remaining_seconds),
            delay(attempt).as_secs()
        );
        if attempt == 2 {
            let draft = app
                .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
                .unwrap();
            let draft = app
                .save_draft(&draft.id, draft.revision, &draft.title, "One more thing")
                .unwrap();
            app.queue_follow_up(crate::agent::follow_ups::FollowUpRequest {
                draft_id: draft.id.clone(),
                draft_revision: draft.revision,
                submission_id: uuid::Uuid::new_v4().to_string(),
                content_digest: crate::files::digest(draft.body.as_bytes()),
                answer_only: false,
                choice: None,
                steer: false,
            })
            .unwrap();
        }
        app.stop_agent(&retry.run_id).unwrap();
        failed = await_terminal(&app, &retry.run_id);
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
    }
    failed.status = AgentRunStatus::Failed;
    failed.failure_kind = Some(RunFailureKind::Other);
    persistence::save(&app.writer().unwrap().store.connection, &failed).unwrap();
    assert!(!app.start_automatic_retry(&failed.run_id, false).unwrap());
}

/// A turn whose agent context cannot continue is retried on its own at once, without the
/// countdown, in a new context that reads the whole discussion: the person is not asked to start
/// a new session.
#[test]
fn a_refused_context_is_retried_at_once_in_a_new_context() {
    let fixture = ProposalFixture::new();
    configure(&fixture);
    let app = fixture.app();
    let (mut failed, body) = failed_turn(&app, &fixture);
    failed.failure_kind = Some(RunFailureKind::ContextRefused);
    failed.context_refused = true;
    persistence::save(&app.writer().unwrap().store.connection, &failed).unwrap();
    assert!(app.start_automatic_retry(&failed.run_id, false).unwrap());
    let retry = app.list_agent_runs(&fixture.conversation_id).unwrap()[0].clone();
    assert_ne!(retry.run_id, failed.run_id);
    assert_ne!(retry.context_id, failed.context_id, "a new context");
    assert_eq!(frozen_request(&app, &retry.run_id), (body, true));
    assert_eq!(
        automatic_retry_reason(&*app.core.reads().unwrap(), &retry.run_id).unwrap(),
        None,
        "no countdown"
    );
    app.stop_agent(&retry.run_id).unwrap();
    await_terminal(&app, &retry.run_id);
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

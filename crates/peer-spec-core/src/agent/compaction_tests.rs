//! Compact now's admission rules, which the composer reads as its `/compact` command: what it
//! refuses before any provider starts, the turn it keeps from starting while it runs, and the
//! One session choice it makes instead. The providers' compactions are tested in their modules
//! (Codex's wait, OpenCode's events) and end to end against `fake-claude` and in the desktop's
//! `compact` scenario.
use super::*;
use crate::agent::{AgentActionIntent, AgentRun};
use crate::review::test_support::ProposalFixture;
use CompactUnavailableReason::{Compacting, NoContext, ProviderCannotCompact, TurnRunning};
use rusqlite::params;
use serde_json::json;

/// Binds the fixture run's context to the discussion as a context `provider` opened with
/// `boundary`, as a turn that acknowledged leaves it.
fn bind(fixture: &ProposalFixture, provider: ProviderKind, boundary: Value) -> AgentRun {
    let database = fixture.database();
    let mut run: AgentRun = serde_json::from_str(
        &database
            .query_row(
                "SELECT snapshot FROM agent_runs WHERE id=?1",
                [&fixture.run_id],
                |row| row.get::<_, String>(0),
            )
            .unwrap(),
    )
    .unwrap();
    run.requested_model.provider = provider;
    database
        .execute(
            "UPDATE agent_runs SET snapshot=?2 WHERE id=?1",
            params![fixture.run_id, serde_json::to_string(&run).unwrap()],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO agent_contexts(conversation_id,context_id,provider_thread_id) VALUES(?1,?2,'thread')",
            params![fixture.conversation_id, run.context_id],
        )
        .unwrap();
    database
        .execute(
            "INSERT INTO agent_continuity(context_id,provider_thread_id,boundary,provider) VALUES(?1,'thread',?2,?3)",
            params![run.context_id, boundary.to_string(), provider.id()],
        )
        .unwrap();
    run
}

fn refusal(app: &Workbench, fixture: &ProposalFixture) -> WorkbenchError {
    app.compact_agent_context(&fixture.conversation_id, &Cancellation::new())
        .unwrap_err()
}

/// What the discussion's composer offers as `/compact`.
fn offered(app: &Workbench, fixture: &ProposalFixture) -> CompactCommand {
    app.composer_state(&fixture.conversation_id)
        .unwrap()
        .compact_command
}

fn unavailable_for(reason: CompactUnavailableReason) -> CompactCommand {
    CompactCommand::Unavailable { reason }
}

/// A discussion without an agent context has nothing to compact; a context bound to a provider
/// that cannot compact is refused before that provider starts. The composer greys `/compact` out
/// with the same reasons.
#[test]
fn compact_now_needs_a_context_its_provider_can_compact() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    assert!(
        matches!(refusal(&app, &fixture), WorkbenchError::Conflict(message) if message.contains("no context to compact")),
    );
    assert_eq!(offered(&app, &fixture), unavailable_for(NoContext));
    bind(&fixture, ProviderKind::Fake, json!({}));
    assert!(
        matches!(refusal(&app, &fixture), WorkbenchError::Unavailable(message) if message.contains("cannot compact")),
    );
    assert_eq!(
        offered(&app, &fixture),
        unavailable_for(ProviderCannotCompact {
            provider: ProviderKind::Fake
        })
    );
}

/// OpenCode compacts on its 2.x server (contract 2) only, and the context reading says so.
#[test]
fn an_opencode_context_compacts_only_on_the_server() {
    assert_eq!(
        ProviderKind::OpenCode.compact_now(Some(&json!({"contract": 2}))),
        UsageActionSupport::Available
    );
    assert_ne!(
        ProviderKind::OpenCode.compact_now(Some(&json!({"contract": 1}))),
        UsageActionSupport::Available
    );
    assert_eq!(
        ProviderKind::Codex.compact_now(None),
        UsageActionSupport::Available
    );
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    bind(&fixture, ProviderKind::OpenCode, json!({"contract": 1}));
    assert!(
        matches!(refusal(&app, &fixture), WorkbenchError::Unavailable(message) if message.contains("cannot compact")),
    );
    let usage = app.context_usage(&fixture.conversation_id).unwrap();
    assert_ne!(
        usage.capabilities.unwrap().compact_now,
        UsageActionSupport::Available
    );
}

/// The discussion's reserved turn refuses Compact now, and a running compaction refuses the
/// discussion's turn and another compaction; an ended compaction holds nothing. The composer
/// offers `/compact` only when neither holds the discussion.
#[test]
fn compact_now_and_the_discussions_turn_exclude_each_other() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    bind(&fixture, ProviderKind::Codex, json!({}));
    assert_eq!(offered(&app, &fixture), CompactCommand::CompactsNow);
    fixture
        .database()
        .execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'owner')",
            params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
        )
        .unwrap();
    assert!(
        matches!(refusal(&app, &fixture), WorkbenchError::Conflict(message) if message.contains("turn to finish")),
    );
    assert_eq!(offered(&app, &fixture), unavailable_for(TurnRunning));
    fixture
        .database()
        .execute("DELETE FROM agent_reservations", [])
        .unwrap();

    crate::agent::output::action_tests::configure(&fixture);
    let conversation_id = &fixture.conversation_id;
    let admit = || {
        let trigger = app.latest_human_message(conversation_id).unwrap().unwrap();
        app.begin_agent_action(
            conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(conversation_id)
                .unwrap()
                .message_version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
        )
    };
    // Beginning and ending the compaction each announce the discussion, so its other composers
    // re-read what Send and `/compact` do.
    let announced = |after: u64| {
        app.core
            .changes()
            .notices_after(after)
            .into_iter()
            .any(|notice| matches!(&notice.kind, crate::ChangeKind::ConversationChanged { conversation_id: changed, .. } if changed == conversation_id))
    };
    let before = app.core.changes().latest_sequence();
    let begun;
    {
        let _compacting = {
            let state = app.writer().unwrap();
            app.begin_compaction(&state, conversation_id, &Cancellation::new())
                .unwrap()
        };
        assert!(announced(before));
        begun = app.core.changes().latest_sequence();
        assert!(
            matches!(refusal(&app, &fixture), WorkbenchError::Conflict(message) if message.contains("already compacting")),
        );
        assert_eq!(offered(&app, &fixture), unavailable_for(Compacting));
        assert!(
            matches!(admit(), Err(WorkbenchError::Conflict(message)) if message.contains("compacting")),
        );
    }
    assert!(!app.agents.compactions.contains(conversation_id));
    assert!(announced(begun));
    admit().unwrap();
}

/// In One session `/compact` sets the worker's "Compact before next request" instead of
/// compacting the discussion's context, which the worker holds.
#[test]
fn in_one_session_compact_now_compacts_the_next_request() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    fixture
        .database()
        .execute(
            "UPDATE editing_specs SET selected_mode='SingleWorker',effective_mode='SingleWorker' WHERE specification_id=?1",
            [&fixture.specification_id],
        )
        .unwrap();
    assert_eq!(
        offered(&app, &fixture),
        CompactCommand::CompactsBeforeNextRequest
    );
    assert_eq!(
        app.compact_agent_context(&fixture.conversation_id, &Cancellation::new())
            .unwrap(),
        CompactionOutcome::ScheduledBeforeNextRequest
    );
    let next: String = fixture
        .database()
        .query_row(
            "SELECT next_context_action FROM editing_specs WHERE specification_id=?1",
            [&fixture.specification_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(next, "Compact");
}

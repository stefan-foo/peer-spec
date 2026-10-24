//! Compact now's admission rules: what it refuses before any provider starts, and the turn it
//! keeps from starting while it runs. The providers' compactions are tested in their modules
//! (Codex's wait, OpenCode's events) and end to end against `fake-claude` and in the desktop's
//! `compact` scenario.
use super::*;
use crate::agent::{AgentActionIntent, AgentRun};
use crate::review::test_support::ProposalFixture;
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

fn refusal(fixture: &ProposalFixture) -> WorkbenchError {
    fixture
        .app()
        .compact_agent_context(&fixture.conversation_id, &Cancellation::new())
        .unwrap_err()
}

/// A discussion without an agent context has nothing to compact; a context bound to a provider
/// that cannot compact is refused before that provider starts.
#[test]
fn compact_now_needs_a_context_its_provider_can_compact() {
    let fixture = ProposalFixture::new();
    assert!(
        matches!(refusal(&fixture), WorkbenchError::Conflict(message) if message.contains("no context to compact")),
    );
    bind(&fixture, ProviderKind::Fake, json!({}));
    assert!(
        matches!(refusal(&fixture), WorkbenchError::Unavailable(message) if message.contains("cannot compact")),
    );
}

/// OpenCode compacts on its 2.x server (contract 2) only, and the context reading says so.
#[test]
fn an_opencode_context_compacts_only_on_the_server() {
    assert_eq!(
        support(ProviderKind::OpenCode, Some(&json!({"contract": 2}))),
        UsageActionSupport::Available
    );
    assert_ne!(
        support(ProviderKind::OpenCode, Some(&json!({"contract": 1}))),
        UsageActionSupport::Available
    );
    assert_eq!(
        support(ProviderKind::Codex, None),
        UsageActionSupport::Available
    );
    let fixture = ProposalFixture::new();
    bind(&fixture, ProviderKind::OpenCode, json!({"contract": 1}));
    assert!(
        matches!(refusal(&fixture), WorkbenchError::Unavailable(message) if message.contains("cannot compact")),
    );
    let usage = fixture
        .app()
        .context_usage(&fixture.conversation_id)
        .unwrap();
    assert_ne!(
        usage.capabilities.unwrap().compact_now,
        UsageActionSupport::Available
    );
}

/// The discussion's reserved turn refuses Compact now, and a running compaction refuses the
/// discussion's turn; an ended compaction holds nothing.
#[test]
fn compact_now_and_the_discussions_turn_exclude_each_other() {
    let fixture = ProposalFixture::new();
    bind(&fixture, ProviderKind::Codex, json!({}));
    fixture
        .database()
        .execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'owner')",
            params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
        )
        .unwrap();
    assert!(
        matches!(refusal(&fixture), WorkbenchError::Conflict(message) if message.contains("turn to finish")),
    );
    fixture
        .database()
        .execute("DELETE FROM agent_reservations", [])
        .unwrap();

    crate::agent::output::action_tests::configure(&fixture);
    let app = fixture.app();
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
    {
        let _compacting = app
            .agents
            .compactions
            .begin(conversation_id, &Cancellation::new())
            .unwrap();
        assert!(matches!(
            app.agents
                .compactions
                .begin(conversation_id, &Cancellation::new()),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(
            matches!(admit(), Err(WorkbenchError::Conflict(message)) if message.contains("compacting")),
        );
    }
    assert!(!app.agents.compactions.contains(conversation_id));
    admit().unwrap();
}

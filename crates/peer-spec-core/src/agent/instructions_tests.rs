use super::*;
use crate::agent::{AgentConfiguration, ModelRef, capture};
use crate::review::test_support::ProposalFixture;

fn facts(intent: AgentActionIntent, means: EditingMeans) -> TurnFacts<'static> {
    TurnFacts {
        people: TurnPeople {
            from: "Anna".into(),
            to: "you".into(),
            present: vec!["Anna".into()],
        },
        intent,
        auto_accept: None,
        copy: Some(Path::new("/copy")),
        specification: Some(Path::new("/repository/spec")),
        repository: Path::new("/repository"),
        scratch: Path::new("/scratch"),
        capture: Path::new("/capture"),
        means,
        web: false,
        copy_changed: false,
        queued_session: false,
    }
}

/// SPEC-020 REQ-129.1, REQ-132.2: only `/ask` fixes the mode, for its own turn; the turn context
/// states only the flags that apply to it, and the unsandboxed-commands warning applies to every
/// turn in a copy.
#[test]
fn a_turn_context_states_only_the_flags_of_its_turn() {
    let edit = turn_context(&facts(
        AgentActionIntent::RequestEdit,
        EditingMeans::ConfinedCommands,
    ));
    for absent in ["/ask", "proposal", "commands", "Auto-accept"] {
        assert!(!edit.contains(absent), "{absent}: {edit}");
    }
    assert!(
        edit.starts_with("From Anna to you. People who wrote here: Anna.\nCopy: /copy\n"),
        "{edit}"
    );
    let ask = turn_context(&facts(AgentActionIntent::Answer, EditingMeans::EditTools));
    assert!(
        ask.contains("/ask: answer only. Leave the copy unchanged"),
        "{ask}"
    );
    assert!(!ask.contains("edit tools"), "{ask}");
    let unconfined = turn_context(&TurnFacts {
        auto_accept: Some(true),
        copy_changed: true,
        people: TurnPeople {
            from: "Anna".into(),
            to: "you".into(),
            present: vec!["Anna".into(), "Alex (your user)".into()],
        },
        ..facts(AgentActionIntent::Answer, EditingMeans::UnconfinedCommands)
    });
    assert!(
        unconfined.starts_with(
            "From Anna to you. People who wrote here: Anna, Alex (your user). Auto-accept: on"
        ),
        "{unconfined}"
    );
    for expected in [
        "Commands are not sandboxed on this computer",
        "see workspace.notes",
    ] {
        assert!(unconfined.contains(expected), "{expected}: {unconfined}");
    }
    let worker = turn_context(&facts(
        AgentActionIntent::PrepareWorkerRequest,
        EditingMeans::ConfinedCommands,
    ));
    assert!(worker.contains("self-contained instruction"), "{worker}");
}

/// SPEC-026 D6: every turn context states whether the web is available.
#[test]
fn a_turn_context_states_whether_the_web_is_on() {
    let off = turn_context(&facts(
        AgentActionIntent::RequestEdit,
        EditingMeans::ConfinedCommands,
    ));
    assert!(off.lines().any(|line| line == "Web: off."), "{off}");
    let on = turn_context(&TurnFacts {
        web: true,
        ..facts(
            AgentActionIntent::RequestEdit,
            EditingMeans::ConfinedCommands,
        )
    });
    assert!(
        on.contains("Web: on — search and fetch tools only; commands have no network."),
        "{on}"
    );
    assert!(!on.contains("Web: off"), "{on}");
}

/// SPEC-020 REQ-132.3: a run's effective input is readable in any mode; untrusted entries are
/// listed by name and size and read on demand.
#[test]
fn a_run_records_its_effective_input() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    assert_eq!(app.agent_run_input(&fixture.run_id).unwrap(), None);
    crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "Background note");
    crate::agent::output::action_tests::reply(&app, &fixture.conversation_id, "The question");
    let configuration = AgentConfiguration {
        executable_path: "/unused".into(),
        model: ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    let capture = capture::prepare(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        version,
        &run.run_id,
        &configuration,
    )
    .unwrap();
    capture
        .write_turn_context(
            &crate::agent::continuity::Continuation::new_context(),
            false,
            &[],
        )
        .unwrap();
    let context = capture
        .additional_context(EditingMeans::ConfinedCommands, true)
        .unwrap();
    let schema = capture.output_schema().unwrap();
    record_effective_input(&capture, "The question", &context, &schema).unwrap();
    let input = app.agent_run_input(&fixture.run_id).unwrap().unwrap();
    assert_eq!(input.instructions.text, continuity::DEVELOPER_INSTRUCTIONS);
    assert_eq!(
        input.instructions.bytes,
        continuity::DEVELOPER_INSTRUCTIONS.len() as u64
    );
    assert_eq!(input.prompt.text, "The question");
    assert_eq!(input.prompt.bytes, 12);
    assert_eq!(
        input.output_schema.text,
        serde_json::to_string_pretty(&schema).unwrap()
    );
    let entry = |name: &str| {
        input
            .entries
            .iter()
            .find(|entry| entry.name == name)
            .unwrap()
            .clone()
    };
    let action = entry("peerspec_action");
    assert_eq!(action.kind, AgentInputEntryKind::Application);
    assert!(action.text.unwrap().contains("/ask: answer only"));
    let discussion = entry("peerspec_discussion");
    assert_eq!(discussion.kind, AgentInputEntryKind::Untrusted);
    assert_eq!(discussion.text, None);
    let text = app
        .agent_run_input_entry(&fixture.run_id, "peerspec_discussion")
        .unwrap();
    assert!(text.contains("Background note"), "{text}");
    assert_eq!(discussion.bytes, text.len() as u64);
    assert!(matches!(
        app.agent_run_input_entry(&fixture.run_id, "peerspec_unknown"),
        Err(WorkbenchError::NotFound(_))
    ));
    assert!(matches!(
        app.agent_run_input(&uuid::Uuid::new_v4().to_string()),
        Err(WorkbenchError::NotFound(_))
    ));
}

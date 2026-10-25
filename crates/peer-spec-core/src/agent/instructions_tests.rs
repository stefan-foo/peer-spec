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
        paths: true,
        specification: Some(Path::new("/repository/spec")),
        repository: Path::new("/repository"),
        scratch: Path::new("/scratch"),
        turn_context: Path::new("/capture/turn-context.json"),
        means,
        web: Some(false),
        copy_changed: false,
        queued_session: false,
        provisional_title: false,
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

/// SPEC-026 D6, D7: a turn context states whether the web is available when the context was not
/// told the same before.
#[test]
fn a_turn_context_states_whether_the_web_is_on() {
    let off = turn_context(&facts(
        AgentActionIntent::RequestEdit,
        EditingMeans::ConfinedCommands,
    ));
    assert!(
        off.lines()
            .any(|line| line == "Web: off — no web tools and no network access."),
        "{off}"
    );
    let on = turn_context(&TurnFacts {
        web: Some(true),
        ..facts(
            AgentActionIntent::RequestEdit,
            EditingMeans::ConfinedCommands,
        )
    });
    assert!(
        on.lines()
            .any(|line| line == "Web: on — web search and fetch tools and network access."),
        "{on}"
    );
    assert!(!on.contains("Web: off"), "{on}");
    let told = turn_context(&TurnFacts {
        web: None,
        ..facts(
            AgentActionIntent::RequestEdit,
            EditingMeans::ConfinedCommands,
        )
    });
    assert!(!told.contains("Web:"), "{told}");
}

/// SPEC-026 D7, SCN-420: a context that holds the copy, specification and repository paths is
/// not told them again; the turn's own scratch and turn context are named every turn.
#[test]
fn a_turn_context_names_constant_paths_only_when_the_context_lacks_them() {
    let later = turn_context(&TurnFacts {
        paths: false,
        ..facts(
            AgentActionIntent::RequestEdit,
            EditingMeans::ConfinedCommands,
        )
    });
    for absent in [
        "Copy:",
        "Specification (read-only):",
        "Repository (read-only):",
    ] {
        assert!(!later.contains(absent), "{absent}: {later}");
    }
    for present in ["Scratch: /scratch", "Turn context: "] {
        assert!(later.contains(present), "{present}: {later}");
    }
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
            true,
            &[],
            crate::agent::InputSupport::Supported,
        )
        .unwrap();
    let context = capture
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    record_effective_input(&capture, "The question", &context, None).unwrap();
    let input = app.agent_run_input(&fixture.run_id).unwrap().unwrap();
    assert_eq!(
        input.instructions_delivery,
        AgentInstructionsDelivery::Initial
    );
    let instructions = input.instructions.clone().unwrap();
    assert_eq!(instructions.text, continuity::DEVELOPER_INSTRUCTIONS);
    assert_eq!(
        instructions.bytes,
        continuity::DEVELOPER_INSTRUCTIONS.len() as u64
    );
    assert_eq!(input.prompt.text, "The question");
    assert_eq!(input.prompt.bytes, 12);
    assert_eq!(
        input.output_schema, None,
        "only reconciliation sends a schema"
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

/// SPEC-026 D4, SCN-419: a running context that received other instructions gets the current
/// text once, as the `peerspec_instructions` entry, and its run records them as updated; the next
/// turn sends none and records them as unchanged.
#[test]
fn changed_instructions_reach_a_running_context_once() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let run = app.agent_run(&fixture.run_id).unwrap();
    let configuration = AgentConfiguration {
        executable_path: "/unused".into(),
        model: ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    };
    let turn = |delivered: continuity::Delivered| {
        let run_id = uuid::Uuid::new_v4().to_string();
        let capture = capture::prepare(
            &app.writer().unwrap(),
            &fixture.conversation_id,
            run.captured_message_version,
            &run_id,
            &configuration,
        )
        .unwrap();
        capture
            .write_turn_context(
                &continuity::Continuation {
                    delivered,
                    ..continuity::Continuation::new_context()
                },
                true,
                true,
                &[],
                crate::agent::InputSupport::Supported,
            )
            .unwrap();
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        record_effective_input(&capture, "The question", &context, None).unwrap();
        let recorded: AgentRunInput = serde_json::from_slice(
            &std::fs::read(
                capture
                    .directory
                    .parent()
                    .unwrap()
                    .join(EFFECTIVE_INPUT_FILE),
            )
            .unwrap(),
        )
        .unwrap();
        (capture.delivered().unwrap().clone(), context, recorded)
    };
    let (held, context, recorded) = turn(continuity::Delivered {
        instructions_digest: Some("sha256:earlier".into()),
        ..Default::default()
    });
    assert_eq!(context["peerspec_instructions"]["kind"], "application");
    assert_eq!(
        context["peerspec_instructions"]["value"],
        format!(
            "Peer Spec's instructions for this discussion are now:
{}",
            continuity::DEVELOPER_INSTRUCTIONS
        )
    );
    assert_eq!(
        recorded.instructions_delivery,
        AgentInstructionsDelivery::Updated
    );
    assert_eq!(
        recorded.instructions.map(|text| text.text).as_deref(),
        Some(continuity::DEVELOPER_INSTRUCTIONS)
    );
    let (_, context, recorded) = turn(held);
    assert!(context.get("peerspec_instructions").is_none(), "{context}");
    assert_eq!(
        recorded.instructions_delivery,
        AgentInstructionsDelivery::Unchanged
    );
    assert_eq!(recorded.instructions, None);
    assert!(
        !recorded
            .entries
            .iter()
            .any(|entry| entry.name == "peerspec_instructions")
    );
}

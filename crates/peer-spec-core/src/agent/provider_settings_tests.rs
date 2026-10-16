//! SPEC-010 E14: every provider is optional, Codex included. A turned-off Codex starts no process,
//! discovery or proof, offers no models and refuses its turns with a typed error; its settings
//! live in `[provider.codex]` and every earlier file reads as before.
use super::*;
use crate::review::test_support::ProposalFixture;

/// Settings whose default model is the test provider's and whose saved Codex is `executable`.
fn configure(app: &Workbench, executable: String) {
    app.configure_agent(AgentConfiguration {
        executable_path: executable,
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: providers::fake::models()[0].id.clone(),
        },
        reasoning_effort: "standard".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    })
    .unwrap();
}

fn status(setup: &AgentSetup, provider: ProviderKind) -> &ProviderStatus {
    setup
        .providers
        .iter()
        .find(|status| status.provider == provider)
        .unwrap()
}

/// A turned-off Codex is not started by discovery, the containment read or an admitted turn, and
/// turning it on starts it again. Nothing records a start but the provider's own marker file.
#[test]
fn a_turned_off_codex_starts_nothing_and_offers_no_models() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let started = fixture.root.join("codex-started");
    let executable = crate::test_support::fake_provider::install(
        &fixture.root,
        "optional-codex",
        &serde_json::json!({"start": [{"touch": started.to_str().unwrap()}, {"exit": 1}]}),
    );
    configure(&app, executable.to_string_lossy().into_owned());
    assert_eq!(app.codex_settings().unwrap().enabled, true);

    app.save_codex_settings(CodexSettings {
        enabled: false,
        executable_path: app.codex_settings().unwrap().executable_path,
    })
    .unwrap();
    let setup = app.discover_agent().unwrap();
    let codex = status(&setup, ProviderKind::Codex);
    assert_eq!(codex.state, InstallState::Disabled);
    assert!(!codex.enabled);
    assert!(!setup.available);
    assert_eq!(setup.diagnostic, None);
    assert_eq!(setup.executable_path, "");
    assert!(
        !setup
            .models
            .iter()
            .any(|model| model.provider == ProviderKind::Codex)
    );

    // The proof read of Settings and an admitted turn refuse before any process starts.
    let containment = app
        .containment_status(&Cancellation::new())
        .unwrap()
        .provider;
    assert!(
        matches!(containment, ProviderState::Unavailable { ref reason } if reason.contains("turned off")),
        "{containment:?}"
    );
    let conversation = &fixture.conversation_id;
    let trigger = app.latest_human_message(conversation).unwrap().unwrap();
    let refused = app
        .begin_agent_action_with_choice(
            conversation,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(conversation).unwrap().message_version,
            &trigger.id,
            AgentActionIntent::Answer,
            None,
            Some(AgentChoice {
                model: ModelRef::codex("any-model"),
                reasoning_effort: "high".into(),
                integrations: None,
            }),
        )
        .unwrap_err();
    assert!(
        matches!(refused, WorkbenchError::Unavailable(ref text) if text.contains("Codex is turned off")),
        "{refused:?}"
    );
    assert!(
        !started.exists(),
        "a turned-off Codex was started: {refused:?}"
    );

    // With every provider off the composer says so instead of asking for a default model.
    fixture
        .database()
        .execute(
            "UPDATE conversations SET composer_preferences=?1",
            [r#"{"to":{"kind":"own_agent"},"model":null}"#],
        )
        .unwrap();
    let state = app.composer_state(conversation).unwrap();
    assert!(
        matches!(
            state.send_unavailable,
            Some(SendUnavailableReason::ProviderUnavailable { ref detail }) if detail.contains("No agent provider is turned on")
        ),
        "{:?}",
        state.send_unavailable
    );

    // Turning it on starts it again; the saved executable is unchanged by the round trip.
    app.save_codex_settings(CodexSettings {
        enabled: true,
        executable_path: app.codex_settings().unwrap().executable_path,
    })
    .unwrap();
    let setup = app.discover_agent().unwrap();
    assert!(started.exists());
    assert!(status(&setup, ProviderKind::Codex).enabled);
}

/// Codex settings and Claude Code's section are saved and read back through a restart, and saving
/// either keeps the other, the model selection and the switches.
#[test]
fn provider_settings_survive_a_restart_and_each_other() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    // Nothing saved: Codex on and detected, Claude Code off.
    assert_eq!(app.codex_settings().unwrap(), CodexSettings::default());
    assert_eq!(
        app.claude_code_settings().unwrap(),
        ClaudeCodeSettings::default()
    );

    let claude = ClaudeCodeSettings {
        enabled: true,
        executable_path: None,
    };
    app.save_claude_code_settings(claude.clone()).unwrap();
    configure(
        &app,
        crate::test_support::absolute("/missing/peer-spec-codex"),
    );
    app.save_agent_switches(AgentSwitches {
        mcp_servers_enabled: false,
        ..AgentSwitches::default()
    })
    .unwrap();
    let codex = CodexSettings {
        enabled: false,
        executable_path: Some(crate::test_support::absolute("/missing/peer-spec-codex")),
    };
    app.save_codex_settings(codex.clone()).unwrap();
    let selection = app.agent_configuration().unwrap().unwrap();
    drop(app);

    let app = fixture.app();
    assert_eq!(app.claude_code_settings().unwrap(), claude);
    assert_eq!(app.codex_settings().unwrap(), codex);
    assert_eq!(app.agent_configuration().unwrap(), Some(selection));
    assert!(!app.agent_switches().unwrap().mcp_servers_enabled);

    // Back to automatic detection.
    app.save_codex_settings(CodexSettings {
        enabled: true,
        executable_path: None,
    })
    .unwrap();
    assert_eq!(app.codex_settings().unwrap(), CodexSettings::default());
    assert_eq!(app.claude_code_settings().unwrap(), claude);
}

#[test]
fn a_relative_codex_path_is_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let error = app
        .save_codex_settings(CodexSettings {
            enabled: true,
            executable_path: Some("codex".into()),
        })
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "{error:?}"
    );
    assert_eq!(app.codex_settings().unwrap(), CodexSettings::default());
}

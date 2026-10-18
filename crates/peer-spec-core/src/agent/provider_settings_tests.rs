//! SPEC-010 E14: every provider is optional, Codex included. A turned-off Codex starts no process,
//! discovery or proof, offers no models and refuses its turns with a typed error; its settings
//! live in `[provider.codex]`. SPEC-021: every provider reports one status shape with its sign-in,
//! and Check again reads one provider again.
use super::*;
use crate::review::test_support::ProposalFixture;

/// Settings whose default model is the test provider's and whose saved Codex is `executable`.
fn configure(app: &Workbench, executable: String) {
    app.save_codex_settings(CodexSettings {
        executable_path: Some(executable),
        ..CodexSettings::default()
    })
    .unwrap();
    app.configure_agent(InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Fake,
            model_id: providers::fake::models()[0].id.clone(),
        },
        reasoning_effort: "standard".into(),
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
        ..app.codex_settings().unwrap()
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
        ..app.codex_settings().unwrap()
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
        debug_diagnostics: true,
    })
    .unwrap();
    let codex = CodexSettings {
        enabled: false,
        executable_path: Some(crate::test_support::absolute("/missing/peer-spec-codex")),
        mcp_servers_enabled: false,
        ..CodexSettings::default()
    };
    app.save_codex_settings(codex.clone()).unwrap();
    let selection = app.agent_configuration().unwrap().unwrap();
    drop(app);

    let app = fixture.app();
    assert_eq!(app.claude_code_settings().unwrap(), claude);
    assert_eq!(app.codex_settings().unwrap(), codex);
    assert_eq!(app.agent_configuration().unwrap(), Some(selection));
    assert!(app.agent_switches().unwrap().debug_diagnostics);
    assert!(
        !app.agent_configuration()
            .unwrap()
            .unwrap()
            .mcp_servers_enabled
    );

    // Back to automatic detection.
    app.save_codex_settings(CodexSettings::default()).unwrap();
    assert_eq!(app.codex_settings().unwrap(), CodexSettings::default());
    assert_eq!(app.claude_code_settings().unwrap(), claude);
}

#[test]
fn a_relative_codex_path_is_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let error = app
        .save_codex_settings(CodexSettings {
            executable_path: Some("codex".into()),
            ..CodexSettings::default()
        })
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "{error:?}"
    );
    assert_eq!(app.codex_settings().unwrap(), CodexSettings::default());
}

/// A fake Codex app-server whose `account/read` answers `account`, logging its requests to `log`.
fn codex_answering(folder: &std::path::Path, name: &str, account: serde_json::Value) -> String {
    let log = folder.join(format!("{name}.log"));
    crate::test_support::fake_provider::install(folder, name, &codex_script(&log, account))
        .to_string_lossy()
        .into_owned()
}

/// The fake Codex script of [`codex_answering`]: one model, and `account` for `account/read`.
fn codex_script(log: &std::path::Path, account: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "log": log.to_str().unwrap(),
        "rules": [
            {"method": "model/list", "steps": [{"respond": {"data": [{
                "model": "fixture", "displayName": "Fixture", "description": "",
                "supportedReasoningEfforts": [{"reasoningEffort": "high"}],
                "defaultReasoningEffort": "high", "hidden": false}], "nextCursor": null}}]},
            {"method": "account/read", "when": [{"pointer": "/params/refreshToken", "equals": false}],
                "steps": [{"respond": account}]}
        ]
    })
}

/// SPEC-021 REQ-139.3, SCN-402: discovery reads Codex's sign-in on its own app-server process. A
/// definite "not signed in" makes Codex `NotSignedIn`; each signed-in method is reported, never
/// the e-mail; an unreadable answer is unknown and does not block Codex. Every status carries the
/// provider's sign-in support and protection.
#[test]
fn discovery_reports_codex_sign_in_from_its_app_server() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let cases = [
        (
            serde_json::json!({"account": {"type": "chatgpt", "email": "person@example.com", "planType": "pro"},
                "requiresOpenaiAuth": true}),
            InstallState::Ready,
            SignInState::SignedIn {
                method: SignInMethod::Subscription {
                    plan: Some("pro".into()),
                },
                account: None,
            },
        ),
        (
            serde_json::json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true}),
            InstallState::Ready,
            SignInState::SignedIn {
                method: SignInMethod::ApiKey,
                account: None,
            },
        ),
        (
            serde_json::json!({"account": null, "requiresOpenaiAuth": true}),
            InstallState::NotSignedIn,
            SignInState::NotSignedIn,
        ),
        (
            serde_json::json!({"account": {"type": "somethingNew"}}),
            InstallState::Ready,
            SignInState::SignedIn {
                method: SignInMethod::Other {
                    label: "somethingNew".into(),
                },
                account: None,
            },
        ),
    ];
    for (index, (account, state, sign_in)) in cases.into_iter().enumerate() {
        let executable = codex_answering(&fixture.root, &format!("codex-{index}"), account);
        configure(&app, executable.clone());
        let setup = app.discover_agent().unwrap();
        let codex = status(&setup, ProviderKind::Codex);
        assert_eq!(
            (&codex.state, &codex.sign_in),
            (&state, &sign_in),
            "case {index}"
        );
        assert_eq!(codex.sign_in_support, ProviderKind::Codex.sign_in_support());
        assert_eq!(codex.protection, ProviderKind::Codex.protection());
        assert!(setup.available, "the models were listed");
        let log = std::fs::read_to_string(fixture.root.join(format!("codex-{index}.log"))).unwrap();
        assert_eq!(
            log.lines().filter(|line| line.starts_with("spawn")).count(),
            1,
            "the sign-in is read on the discovery's own process"
        );
        assert!(log.contains("request account/read"));
    }
    // An answer Peer Spec does not read is unknown, and Codex stays ready.
    let unreadable = codex_answering(&fixture.root, "codex-unreadable", serde_json::json!({}));
    configure(&app, unreadable);
    let setup = app.discover_agent().unwrap();
    let codex = status(&setup, ProviderKind::Codex);
    assert_eq!(codex.state, InstallState::Ready);
    assert!(
        matches!(codex.sign_in, SignInState::Unknown { .. }),
        "{:?}",
        codex.sign_in
    );
    // A turned-off provider reports an unknown sign-in, never signed in.
    let claude = status(&setup, ProviderKind::ClaudeCode);
    assert_eq!(claude.state, InstallState::Disabled);
    assert!(matches!(claude.sign_in, SignInState::Unknown { .. }));
}

/// SPEC-021 REQ-134.3: Check again reads only the named provider again, returns its status and
/// replaces only that provider's facts in the latest setup windows adopt.
#[test]
fn check_provider_reads_one_provider_again() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let signed_out = codex_answering(
        &fixture.root,
        "codex-check",
        serde_json::json!({"account": null, "requiresOpenaiAuth": true}),
    );
    configure(&app, signed_out.clone());
    let claude_folder = fixture.root.join("claude-check");
    std::fs::create_dir_all(&claude_folder).unwrap();
    let claude = crate::test_support::fake_provider::install_claude(
        &claude_folder,
        &serde_json::json!({"auth": {"loggedIn": true, "authMethod": "api_key"}}),
    );
    app.save_claude_code_settings(ClaudeCodeSettings {
        enabled: true,
        executable_path: Some(claude.to_string_lossy().into_owned()),
    })
    .unwrap();
    let before = app.discover_agent().unwrap();
    assert_eq!(
        status(&before, ProviderKind::Codex).state,
        InstallState::NotSignedIn
    );

    // Codex signs in elsewhere; Check again on Claude Code does not start Codex.
    crate::test_support::fake_provider::write_script(
        std::path::Path::new(&signed_out),
        &codex_script(
            &fixture.root.join("codex-check.log"),
            serde_json::json!({"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": true}),
        ),
    );
    let spawns = || {
        std::fs::read_to_string(fixture.root.join("codex-check.log"))
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("spawn"))
            .count()
    };
    let spawned = spawns();
    let claude_status = app
        .check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(claude_status.state, InstallState::Ready);
    assert_eq!(
        claude_status.sign_in,
        SignInState::SignedIn {
            method: SignInMethod::ApiKey,
            account: None,
        }
    );
    assert_eq!(
        spawns(),
        spawned,
        "Check again starts only the named provider"
    );

    let codex = app
        .check_provider(ProviderKind::Codex, &Cancellation::new())
        .unwrap();
    assert_eq!(codex.state, InstallState::Ready);
    assert_eq!(spawns(), spawned + 1);
    let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(status(&latest, ProviderKind::Codex), &codex);
    assert_eq!(status(&latest, ProviderKind::ClaudeCode), &claude_status);
    assert_eq!(
        latest
            .providers
            .iter()
            .map(|status| status.provider)
            .collect::<Vec<_>>(),
        [ProviderKind::Codex, ProviderKind::ClaudeCode],
        "the core's provider order is kept"
    );
    assert!(
        latest
            .models
            .iter()
            .any(|model| model.provider == ProviderKind::ClaudeCode),
        "Claude Code's models are kept"
    );

    // A turned-off provider is checked without starting anything.
    app.save_codex_settings(CodexSettings {
        enabled: false,
        ..app.codex_settings().unwrap()
    })
    .unwrap();
    let off = app
        .check_provider(ProviderKind::Codex, &Cancellation::new())
        .unwrap();
    assert_eq!(off.state, InstallState::Disabled);
    assert_eq!(spawns(), spawned + 1);
    assert!(
        !crate::execution::tests::block_on(app.latest_agent_setup())
            .unwrap()
            .models
            .iter()
            .any(|model| model.provider == ProviderKind::Codex)
    );
}

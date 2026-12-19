//! SPEC-010 E14: every provider is optional, Codex included. A turned-off Codex starts no process,
//! discovery or proof, offers no models and refuses its turns with a typed error; its settings
//! live in `[provider.codex]`. SPEC-021: every provider reports one status shape with its sign-in,
//! and Check again reads one provider again.
use super::*;
use crate::review::test_support::ProposalFixture;

/// Settings whose default model is the test provider's and whose saved Codex is `executable`.
fn configure(app: &Workbench, executable: String) {
    app.save_provider_program(
        ProviderKind::Codex,
        ProviderProgram {
            enabled: true,
            executable_path: Some(executable),
        },
    )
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
    assert!(app.provider_program(ProviderKind::Codex).unwrap().enabled);

    app.save_provider_program(
        ProviderKind::Codex,
        ProviderProgram {
            enabled: false,
            ..app.provider_program(ProviderKind::Codex).unwrap()
        },
    )
    .unwrap();
    let setup = app.discover_agent().unwrap();
    let codex = status(&setup, ProviderKind::Codex);
    assert_eq!(codex.state, InstallState::Disabled);
    assert!(!codex.enabled);
    assert!(!setup.available);
    assert_eq!(setup.diagnostic, None);
    assert!(
        !setup
            .models
            .iter()
            .any(|model| model.provider == ProviderKind::Codex)
    );

    // The proof read of Settings and an admitted turn refuse before any process starts.
    let containment = app
        .containment_status(ProviderKind::Codex, &Cancellation::new())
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
        matches!(refused, WorkbenchError::Unavailable(ref text) if text.contains("ChatGPT is turned off")),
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
    app.save_provider_program(
        ProviderKind::Codex,
        ProviderProgram {
            enabled: true,
            ..app.provider_program(ProviderKind::Codex).unwrap()
        },
    )
    .unwrap();
    let setup = app.discover_agent().unwrap();
    assert!(started.exists());
    assert!(status(&setup, ProviderKind::Codex).enabled);
}

/// SPEC-021 REQ-139.2: each provider's program and each switch are saved on their own and read
/// back through a restart; a save keeps the other provider, the other switches, the model
/// selection and its own section's other values.
#[test]
fn provider_settings_survive_a_restart_and_each_other() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    // Nothing saved: Codex on and detected, Claude Code off, integrations on, diagnostics off.
    let detected = |enabled| ProviderProgram {
        enabled,
        executable_path: None,
    };
    assert_eq!(
        app.provider_program(ProviderKind::Codex).unwrap(),
        detected(true)
    );
    assert_eq!(
        app.provider_program(ProviderKind::ClaudeCode).unwrap(),
        detected(false)
    );
    assert_eq!(app.session_switches().unwrap(), SessionSwitches::default());

    let claude = app
        .save_provider_program(ProviderKind::ClaudeCode, detected(true))
        .unwrap();
    configure(
        &app,
        crate::test_support::absolute("/missing/peer-spec-codex"),
    );
    app.save_session_switch(SessionSwitch::DebugDiagnostics, true)
        .unwrap();
    let switches = app
        .save_session_switch(SessionSwitch::McpServersEnabled, false)
        .unwrap();
    assert_eq!(
        switches,
        SessionSwitches {
            mcp_servers_enabled: false,
            debug_diagnostics: true,
            ..SessionSwitches::default()
        }
    );
    let codex = app
        .save_provider_program(
            ProviderKind::Codex,
            ProviderProgram {
                enabled: false,
                executable_path: Some(crate::test_support::absolute("/missing/peer-spec-codex")),
            },
        )
        .unwrap();
    let selection = app.agent_configuration().unwrap().unwrap();
    drop(app);

    let app = fixture.app();
    assert_eq!(
        app.provider_program(ProviderKind::ClaudeCode).unwrap(),
        claude
    );
    assert_eq!(app.provider_program(ProviderKind::Codex).unwrap(), codex);
    assert_eq!(app.session_switches().unwrap(), switches);
    assert_eq!(app.agent_configuration().unwrap(), Some(selection));
    assert!(
        !app.agent_configuration()
            .unwrap()
            .unwrap()
            .mcp_servers_enabled
    );

    // Back to automatic detection; the switches and the other provider are kept.
    app.save_provider_program(ProviderKind::Codex, detected(true))
        .unwrap();
    assert_eq!(
        app.provider_program(ProviderKind::Codex).unwrap(),
        detected(true)
    );
    assert_eq!(
        app.provider_program(ProviderKind::ClaudeCode).unwrap(),
        claude
    );
    assert_eq!(app.session_switches().unwrap(), switches);
}

#[test]
fn a_relative_codex_path_is_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let error = app
        .save_provider_program(
            ProviderKind::Codex,
            ProviderProgram {
                enabled: true,
                executable_path: Some("codex".into()),
            },
        )
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "{error:?}"
    );
    assert_eq!(
        app.provider_program(ProviderKind::Codex).unwrap(),
        ProviderProgram {
            enabled: true,
            executable_path: None,
        }
    );
}

/// SPEC-021 REQ-142.1: the protection read on request follows the provider's protection; a
/// provider without a check on request is refused before anything starts.
#[test]
fn a_provider_without_a_check_on_request_has_no_containment_status() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let error = app
        .containment_status(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("Claude Code")),
        "{error:?}"
    );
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
            },
        ),
        (
            serde_json::json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true}),
            InstallState::Ready,
            SignInState::SignedIn {
                method: SignInMethod::ApiKey,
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
    // An answer PeerSpec does not read is unknown, and Codex stays ready.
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
    app.save_provider_program(
        ProviderKind::ClaudeCode,
        ProviderProgram {
            enabled: true,
            executable_path: Some(claude.to_string_lossy().into_owned()),
        },
    )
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
        ProviderKind::offered().collect::<Vec<_>>(),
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
    app.save_provider_program(
        ProviderKind::Codex,
        ProviderProgram {
            enabled: false,
            ..app.provider_program(ProviderKind::Codex).unwrap()
        },
    )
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

/// SPEC-021 REQ-135.3: the refresh a window's return to the foreground starts reads Claude Code's
/// sign-in again without discovering its models again; Check again discovers them again.
#[test]
fn refresh_sign_in_keeps_the_discovered_models() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("claude-refresh");
    std::fs::create_dir_all(&folder).unwrap();
    let log = folder.join("discovery.jsonl");
    let claude = crate::test_support::fake_provider::install_claude(
        &folder,
        &serde_json::json!({"auth": {"loggedIn": false, "authMethod": "none"}, "discovery_log": log}),
    );
    app.save_provider_program(
        ProviderKind::ClaudeCode,
        ProviderProgram {
            enabled: true,
            executable_path: Some(claude.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    let discoveries = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .count()
    };
    let before = app.discover_agent().unwrap();
    assert_eq!(
        status(&before, ProviderKind::ClaudeCode).state,
        InstallState::NotSignedIn
    );
    assert_eq!(discoveries(), 1);

    crate::test_support::fake_provider::write_script(
        &claude,
        &serde_json::json!({"auth": {"loggedIn": true, "authMethod": "api_key"}, "discovery_log": log}),
    );
    let refreshed = app
        .refresh_sign_in(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(refreshed.state, InstallState::Ready);
    assert_eq!(discoveries(), 1, "the refresh keeps the discovered models");
    let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(status(&latest, ProviderKind::ClaudeCode), &refreshed);
    assert_eq!(latest.models, before.models);

    app.check_provider(ProviderKind::ClaudeCode, &Cancellation::new())
        .unwrap();
    assert_eq!(discoveries(), 2, "Check again discovers the models again");
}

/// The sign-in answers of a fake Codex: signed out, and signed in with a ChatGPT plan.
fn signed_out() -> serde_json::Value {
    serde_json::json!({"account": null, "requiresOpenaiAuth": true})
}
fn signed_in() -> serde_json::Value {
    serde_json::json!({"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": true})
}

/// A fake Codex for sign-in and sign-out: [`codex_script`] answering an account, with extra rules
/// first. [`SignInCodex::changed`] makes the process answer another account once a step ran, as
/// Codex does once a sign-in or sign-out changed its stored sign-in.
struct SignInCodex {
    executable: String,
    log: std::path::PathBuf,
    requests: std::path::PathBuf,
}

impl SignInCodex {
    const NAME: &str = "codex-account";

    fn script(folder: &std::path::Path, account: serde_json::Value) -> serde_json::Value {
        let mut script = codex_script(&folder.join(format!("{}.log", Self::NAME)), account);
        script["requests"] = serde_json::json!(
            folder
                .join(format!("{}.requests", Self::NAME))
                .to_str()
                .unwrap()
        );
        script
    }

    fn install(
        folder: &std::path::Path,
        account: serde_json::Value,
        rules: serde_json::Value,
    ) -> Self {
        let mut script = Self::script(folder, account);
        let mut all = rules.as_array().unwrap().clone();
        all.extend(script["rules"].as_array().unwrap().iter().cloned());
        script["rules"] = serde_json::Value::Array(all);
        let executable = crate::test_support::fake_provider::install(folder, Self::NAME, &script);
        Self {
            executable: executable.to_string_lossy().into_owned(),
            log: folder.join(format!("{}.log", Self::NAME)),
            requests: folder.join(format!("{}.requests", Self::NAME)),
        }
    }

    /// A step that changes the stored sign-in, and the rule that answers `account` to
    /// `account/read` after that step ran.
    fn changed(
        folder: &std::path::Path,
        account: serde_json::Value,
    ) -> (serde_json::Value, serde_json::Value) {
        let marker = folder.join("sign-in-changed");
        let marker = marker.to_str().unwrap();
        (
            serde_json::json!({"touch": marker}),
            serde_json::json!({"method": "account/read", "when": [{"exists": marker}],
                "steps": [{"respond": account}]}),
        )
    }

    fn spawns(&self) -> usize {
        std::fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("spawn"))
            .count()
    }

    fn requested(&self, method: &str) -> bool {
        std::fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .any(|line| line == format!("request {method}"))
    }
}

/// The answer of `account/login/start` for a ChatGPT browser login.
fn login_started() -> serde_json::Value {
    serde_json::json!({"respond": {"type": "chatgpt", "loginId": "login-1",
        "authUrl": "https://auth.example.test/oauth/authorize?state=fixture"}})
}

/// SPEC-021 REQ-135.2, SCN-402: Sign in starts Codex's ChatGPT browser login, hands its page to
/// the opener, completes only on Codex's `account/login/completed`, and returns Codex's status
/// read on the same process, which replaces Codex's status in the latest setup (its models are
/// kept). No token or key login is ever requested.
#[test]
fn codex_sign_in_completes_on_codex_notification_and_reads_status_again() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("sign-in");
    std::fs::create_dir_all(&folder).unwrap();
    let (swap, signed_in_now) = SignInCodex::changed(&folder, signed_in());
    let codex = SignInCodex::install(
        &folder,
        signed_out(),
        serde_json::json!([signed_in_now, {"method": "account/login/start",
            "when": [{"pointer": "/params/type", "equals": "chatgpt"}],
            "steps": [login_started(), swap, {"emit": {"method": "account/login/completed",
                "params": {"loginId": "login-1", "success": true, "error": null}}}]}]),
    );
    configure(&app, codex.executable.clone());
    assert_eq!(
        ProviderKind::Codex.sign_in_support(),
        SignInSupport {
            in_app: true,
            command: None,
            api_key: ApiKeySignIn::InApp,
        }
    );
    let before = app.discover_agent().unwrap();
    assert_eq!(
        status(&before, ProviderKind::Codex).sign_in,
        SignInState::NotSignedIn
    );

    let mut opened = Vec::new();
    let signed = app
        .sign_in_provider(
            ProviderKind::Codex,
            &mut |url| {
                opened.push(url.to_owned());
                Ok(())
            },
            &Cancellation::new(),
        )
        .unwrap();
    assert_eq!(
        opened,
        ["https://auth.example.test/oauth/authorize?state=fixture"]
    );
    assert_eq!(signed.state, InstallState::Ready);
    assert_eq!(
        signed.sign_in,
        SignInState::SignedIn {
            method: SignInMethod::Subscription {
                plan: Some("plus".into())
            },
        }
    );
    let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(status(&latest, ProviderKind::Codex), &signed);
    assert_eq!(latest.models, before.models, "the models are kept");
    assert_eq!(
        codex.spawns(),
        2,
        "the sign-in is read on the sign-in's own process"
    );
    assert_eq!(
        std::fs::read_to_string(&codex.log)
            .unwrap()
            .lines()
            .filter(|line| *line == "request model/list")
            .count(),
        1,
        "the models are not discovered again"
    );
    let requests = std::fs::read_to_string(&codex.requests).unwrap();
    assert!(requests.contains(r#""type":"chatgpt""#), "{requests}");
    assert!(!requests.contains("chatgptAuthTokens") && !requests.contains("apiKey"));
}

/// A pending login has not changed the account observed by Check again. Once Codex confirms
/// completion the account on that program is authoritative, provided it is still selected.
#[test]
fn codex_sign_in_completing_after_a_check_reports_the_current_programs_account() {
    for program_change in ["keep", "disable", "replace"] {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let provider = ProviderKind::Codex;
        let folder = fixture.root.join("pending-sign-in");
        std::fs::create_dir_all(&folder).unwrap();
        let release = folder.join("finish-login");
        let (swap, signed_in_now) = SignInCodex::changed(&folder, signed_in());
        let original = SignInCodex::install(
            &folder,
            signed_out(),
            serde_json::json!([signed_in_now, {"method": "account/login/start",
                "steps": [login_started(), {"wait_file": release}, swap,
                {"emit": {"method": "account/login/completed", "params": {"loginId": "login-1",
                "success": true}}}]}]),
        );
        configure(&app, original.executable.clone());
        app.discover_agent().unwrap();
        let mut checked = None;
        let signed = app
            .sign_in_provider(
                provider,
                &mut |_| {
                    let mut program = app.provider_program(provider)?;
                    match program_change {
                        "disable" => program.enabled = false,
                        "replace" => {
                            program.executable_path =
                                Some(codex_answering(&folder, "replacement", signed_out()))
                        }
                        _ => {}
                    }
                    if program_change != "keep" {
                        app.save_provider_program(provider, program)?;
                    }
                    checked = Some(app.check_provider(provider, &Cancellation::new())?);
                    std::fs::write(&release, "")?;
                    Ok(())
                },
                &Cancellation::new(),
            )
            .unwrap();
        let checked = checked.unwrap();
        if program_change == "keep" {
            assert_eq!(checked.sign_in, SignInState::NotSignedIn);
            assert_eq!(
                signed.state,
                InstallState::Ready,
                "the completed login supersedes the check"
            );
            assert!(matches!(signed.sign_in, SignInState::SignedIn { .. }));
        } else {
            assert_eq!(
                signed, checked,
                "the previous program cannot replace the current status"
            );
        }
        let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
        assert_eq!(status(&latest, provider), &signed);
    }
}

/// A failed completion is a typed error without Codex's text, and a page the interface could not
/// open cancels the login in Codex. Neither reads the status again.
#[test]
fn a_failed_or_unopened_codex_sign_in_is_an_error() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("sign-in-failed");
    std::fs::create_dir_all(&folder).unwrap();
    let codex = SignInCodex::install(
        &folder,
        signed_out(),
        serde_json::json!([
            {"method": "account/login/start", "steps": [login_started(),
                {"emit": {"method": "account/login/completed",
                    "params": {"loginId": "login-1", "success": false, "error": "SECRET"}}}]},
            {"method": "account/login/cancel", "steps": [{"respond": {"status": "notFound"}}]}
        ]),
    );
    configure(&app, codex.executable.clone());
    let error = app
        .sign_in_provider(ProviderKind::Codex, &mut |_| Ok(()), &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message)
            if message.contains("did not finish") && !message.contains("SECRET")),
        "{error:?}"
    );
    assert!(!codex.requested("account/login/cancel"));

    let error = app
        .sign_in_provider(
            ProviderKind::Codex,
            &mut |_| Err(WorkbenchError::Unavailable("no browser".into())),
            &Cancellation::new(),
        )
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message) if message == "no browser"),
        "{error:?}"
    );
    assert!(codex.requested("account/login/cancel"));
    assert!(
        !codex.requested("model/list"),
        "the status was not read again"
    );
}

/// Cancelling a sign-in's operation asks Codex to cancel its login and ends the waiting sign-in
/// with `Cancelled`; while it waits, a second sign-in or a sign-out is refused. Afterwards a
/// sign-in starts again.
#[test]
fn a_cancelled_sign_in_cancels_the_login_in_codex() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("sign-in-cancel");
    std::fs::create_dir_all(&folder).unwrap();
    let cancelled = folder.join("cancelled");
    let codex = SignInCodex::install(
        &folder,
        signed_out(),
        serde_json::json!([
            {"method": "account/login/start", "steps": [login_started()]},
            {"method": "account/login/cancel",
                "when": [{"pointer": "/params/loginId", "equals": "login-1"}],
                "steps": [{"respond": {"status": "canceled"}}, {"touch": cancelled.to_str().unwrap()}]}
        ]),
    );
    configure(&app, codex.executable.clone());
    let (opened, waiting) = std::sync::mpsc::channel();
    let operation = Cancellation::new();
    let outcome = std::thread::scope(|scope| {
        let signing_in = scope.spawn(|| {
            app.sign_in_provider(
                ProviderKind::Codex,
                &mut |_| {
                    opened.send(()).unwrap();
                    Ok(())
                },
                &operation,
            )
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(30))
            .unwrap();
        assert!(matches!(
            app.sign_in_provider(ProviderKind::Codex, &mut |_| Ok(()), &Cancellation::new()),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(matches!(
            app.sign_out_provider(ProviderKind::Codex, &Cancellation::new()),
            Err(WorkbenchError::Conflict(_))
        ));
        operation.cancel();
        signing_in.join().unwrap()
    });
    assert!(
        matches!(outcome, Err(WorkbenchError::Cancelled(_))),
        "{outcome:?}"
    );
    assert!(cancelled.is_file(), "Codex was asked to cancel the login");
    assert!(codex.requested("account/login/cancel"));
    // Nothing runs now: a new sign-in is not refused as busy.
    let again = app.sign_in_provider(
        ProviderKind::Codex,
        &mut |_| Err(WorkbenchError::Unavailable("closed".into())),
        &Cancellation::new(),
    );
    assert!(
        matches!(&again, Err(WorkbenchError::Unavailable(message)) if message == "closed"),
        "{again:?}"
    );
}

/// Sign out asks Codex to remove its own sign-in (`account/logout`) and returns its status read
/// again; Claude Code, which offers no in-app sign-in, is refused with its own command.
#[test]
fn codex_sign_out_reads_status_again_and_claude_code_is_refused() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("sign-out");
    std::fs::create_dir_all(&folder).unwrap();
    let (swap, signed_out_now) = SignInCodex::changed(&folder, signed_out());
    let codex = SignInCodex::install(
        &folder,
        signed_in(),
        serde_json::json!([signed_out_now,
            {"method": "account/logout", "steps": [swap, {"respond": {}}]}]),
    );
    configure(&app, codex.executable.clone());
    // A settled setup to update; without one the sign-out would also discover every provider.
    app.record_test_models(Vec::new());
    let signed_out = app
        .sign_out_provider(ProviderKind::Codex, &Cancellation::new())
        .unwrap();
    assert!(codex.requested("account/logout"));
    assert_eq!(signed_out.state, InstallState::NotSignedIn);
    assert_eq!(signed_out.sign_in, SignInState::NotSignedIn);
    assert_eq!(
        codex.spawns(),
        1,
        "the sign-in is read on the sign-out's own process"
    );
    let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(status(&latest, ProviderKind::Codex), &signed_out);

    for refused in [
        app.sign_in_provider(
            ProviderKind::ClaudeCode,
            &mut |_| Ok(()),
            &Cancellation::new(),
        )
        .map(|_| ()),
        app.sign_out_provider(ProviderKind::ClaudeCode, &Cancellation::new())
            .map(|_| ()),
    ] {
        assert!(
            matches!(&refused, Err(WorkbenchError::InvalidInput(message)) if message.contains("claude auth login")),
            "{refused:?}"
        );
    }
}

/// The API key the fake Codex accepts, and one it refuses.
const GOOD_KEY: &str = "sk-proj-fixture-good-0123";
const BAD_KEY: &str = "sk-proj-fixture-bad-4567";

/// Use API key: the pasted key (a paste's line break trimmed) goes once to Codex's own key login
/// (`account/login/start` with `apiKey`), which stores it; the status Codex then reports on the
/// same process is signed in with an API key and replaces Codex's status in the latest setup. The
/// key reaches nothing but Codex's stdin: not the returned status, the setup or PeerSpec's files.
#[test]
fn codex_api_key_sign_in_passes_the_key_to_codex_and_reads_status_again() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("api-key");
    std::fs::create_dir_all(&folder).unwrap();
    let (swap, key_account) = SignInCodex::changed(
        &folder,
        serde_json::json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true}),
    );
    let codex = SignInCodex::install(
        &folder,
        signed_out(),
        serde_json::json!([key_account, {"method": "account/login/start",
            "when": [{"pointer": "/params/type", "equals": "apiKey"},
                {"pointer": "/params/apiKey", "equals": GOOD_KEY}],
            "steps": [swap, {"respond": {"type": "apiKey"}},
                {"emit": {"method": "account/login/completed",
                    "params": {"loginId": null, "success": true, "error": null}}}]}]),
    );
    configure(&app, codex.executable.clone());
    // A settled setup to update; without one the sign-in would also discover every provider.
    app.record_test_models(Vec::new());

    let key = ApiKey::new(format!("  {GOOD_KEY}\r\n")).unwrap();
    assert_eq!(format!("{key:?}"), "ApiKey(redacted)");
    let signed = app
        .sign_in_with_api_key(ProviderKind::Codex, key, &Cancellation::new())
        .unwrap();
    assert_eq!(signed.state, InstallState::Ready);
    assert_eq!(
        signed.sign_in,
        SignInState::SignedIn {
            method: SignInMethod::ApiKey
        }
    );
    assert_eq!(
        codex.spawns(),
        1,
        "the sign-in is read on the login's own process"
    );
    let latest = crate::execution::tests::block_on(app.latest_agent_setup()).unwrap();
    assert_eq!(status(&latest, ProviderKind::Codex), &signed);
    let requests = std::fs::read_to_string(&codex.requests).unwrap();
    // Successful sign-in already proves the fake matched the exact trimmed input.
    // Its on-disk request trace keeps only the field name and the redaction marker.
    assert!(!requests.contains(GOOD_KEY));
    assert_eq!(requests.matches(r#""apiKey":"[redacted]""#).count(), 1);
    assert!(!requests.contains(r#""type":"chatgpt""#));
    assert!(!format!("{latest:?}").contains(GOOD_KEY));
    let stored = std::fs::read_dir(fixture.root.join("state"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .any(|entry| {
            String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap_or_default())
                .contains(GOOD_KEY)
        });
    assert!(!stored, "no file of the data folder holds the key");
}

/// A key Codex refuses is an error that names neither the key nor Codex's own text, and nothing
/// is read again; an empty key or one with spaces is refused before Codex starts; Claude Code
/// takes no key in PeerSpec and is refused with its own Console login command.
#[test]
fn a_refused_or_malformed_api_key_is_an_error_without_the_key() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let folder = fixture.root.join("api-key-refused");
    std::fs::create_dir_all(&folder).unwrap();
    let codex = SignInCodex::install(
        &folder,
        signed_out(),
        serde_json::json!([{"method": "account/login/start",
            "when": [{"pointer": "/params/type", "equals": "apiKey"}],
            "steps": [{"error": {"code": -32600,
                "message": "${/params/apiKey} is not a valid key"}}]}]),
    );
    configure(&app, codex.executable.clone());
    let error = app
        .sign_in_with_api_key(
            ProviderKind::Codex,
            ApiKey::new(BAD_KEY.into()).unwrap(),
            &Cancellation::new(),
        )
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message)
            if message.contains("refused the API key")
                && !message.contains(BAD_KEY)
                && !message.contains("not a valid key")),
        "{error:?}"
    );
    assert!(!codex.requested("account/read"), "nothing was read again");

    for malformed in ["", "  \n", "sk-proj two parts", "sk-proj\u{7f}control"] {
        let refused = ApiKey::new(malformed.into()).unwrap_err();
        assert!(
            matches!(&refused, WorkbenchError::InvalidInput(message)
                if !message.contains("sk-proj") && !message.contains("control")),
            "{refused:?}"
        );
    }
    assert_eq!(codex.spawns(), 1, "a malformed key starts no Codex");

    assert_eq!(
        ProviderKind::ClaudeCode.sign_in_support().api_key,
        ApiKeySignIn::Command {
            command: "claude auth login --console".into()
        }
    );
    let refused = app.sign_in_with_api_key(
        ProviderKind::ClaudeCode,
        ApiKey::new(GOOD_KEY.into()).unwrap(),
        &Cancellation::new(),
    );
    assert!(
        matches!(&refused, Err(WorkbenchError::InvalidInput(message))
            if message.contains("claude auth login --console") && !message.contains(GOOD_KEY)),
        "{refused:?}"
    );
}

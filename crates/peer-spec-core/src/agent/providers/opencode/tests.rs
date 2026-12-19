//! OpenCode-specific fixtures: version gate, discovery and its reasoning-level preference,
//! enablement and composer admission. ACP turn behavior is covered in `acp::tests` against the
//! same scripted agent. No model or real credentials are used except in ignored real checks.
use super::*;
use crate::Workbench;
use crate::agent::providers::acp::fixture::{FakeAgent, completed, script, with_efforts};
use crate::agent::{AgentActionIntent, AgentAnswer, AgentRunStatus, ContextState};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn opencode_reapplies_effort_on_warm_follow_ups_and_after_resume() {
    let mut script = with_efforts(script(completed("Answer.")));
    let mut catalog = crate::agent::providers::acp::fixture::catalog();
    catalog["configOptions"][0]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"value":"anthropic/simple-model","name":"No effort override"}));
    let rules = script["rules"].as_array_mut().unwrap();
    let new_session = rules
        .iter_mut()
        .find(|rule| rule["method"] == "session/new")
        .unwrap();
    new_session["steps"][0]["respond"] = catalog;
    rules.insert(
        0,
        json!({"method":"session/set_config_option","when":[
        {"pointer":"/params/configId","equals":"model"},
        {"pointer":"/params/value","equals":"anthropic/simple-model"}
    ],"steps":[{"respond":{"configOptions":[{"id":"model","currentValue":"${/params/value}"}]}}]}),
    );
    let provider = FakeAgent::new(script);
    let setup = provider.app.discover_agent().unwrap();
    let model = setup
        .models
        .iter()
        .find(|model| model.provider == ProviderKind::OpenCode)
        .unwrap();
    assert_eq!(model.reasoning_efforts, ["low", "high"]);
    assert_eq!(model.default_reasoning_effort, "high");
    let simple = setup
        .models
        .iter()
        .find(|model| model.id == "anthropic/simple-model")
        .unwrap();
    assert_eq!(simple.reasoning_efforts, ["default"]);
    let mut configuration = InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: ProviderKind::OpenCode,
            model_id: model.id.clone(),
        },
        reasoning_effort: "low".into(),
    };
    provider.app.configure_agent(configuration.clone()).unwrap();
    let first = provider.ask(AgentActionIntent::Answer);
    let first = provider.wait(&first.run_id, |run| !run.status.is_active());
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    assert_eq!(first.effective_reasoning_effort.as_deref(), Some("low"));
    configuration.reasoning_effort = "default".into();
    provider.app.save_default_model(&configuration).unwrap();
    let second = provider.ask(AgentActionIntent::Answer);
    let second = provider.wait(&second.run_id, |run| !run.status.is_active());
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert_eq!(second.effective_reasoning_effort.as_deref(), Some("high"));
    assert!(
        !provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/load")
    );
    provider
        .app
        .core
        .opencode_processes()
        .stop(&second.context_id);
    configuration.reasoning_effort = "low".into();
    provider.app.save_default_model(&configuration).unwrap();
    let third = provider.ask(AgentActionIntent::Answer);
    let third = provider.wait(&third.run_id, |run| !run.status.is_active());
    assert_eq!(third.status, AgentRunStatus::Completed, "{:?}", third.error);
    assert_eq!(third.effective_reasoning_effort.as_deref(), Some("low"));
    let frames = provider.frames();
    let efforts: Vec<_> = frames
        .iter()
        .filter(|frame| {
            frame["method"] == "session/set_config_option"
                && frame["params"]["configId"] == "effort"
        })
        .map(|frame| frame["params"]["value"].as_str().unwrap())
        .collect();
    assert_eq!(efforts, ["low", "high", "low"]);
    assert!(frames.iter().any(|frame| frame["method"] == "session/load"));
}

#[test]
fn opencode_prefers_backend_reasoning_levels() {
    assert_eq!(preferred_efforts("anthropic/claude-sonnet-4-6"), ["high"]);
    assert_eq!(preferred_efforts("google-vertex/gemini"), ["high"]);
    assert_eq!(preferred_efforts("openai/gpt"), ["medium", "high"]);
    assert_eq!(preferred_efforts("opencode/big-pickle"), ["medium", "high"]);
    assert!(preferred_efforts("ollama/llama").is_empty());
}

#[test]
fn opencode_selects_its_peer_spec_mode_before_the_model() {
    let provider = FakeAgent::new(script(completed("Answer.")));
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let options: Vec<_> = provider
        .frames()
        .into_iter()
        .filter(|frame| frame["method"] == "session/set_config_option")
        .map(|frame| frame["params"]["configId"].as_str().unwrap().to_owned())
        .collect();
    // Discovery selects models only; the turn selects the mode first.
    let turn = &options[options.iter().position(|id| id == "mode").unwrap()..];
    assert_eq!(turn, ["mode", "model"]);
    assert!(provider.frames().iter().any(|frame| {
        frame["method"] == "session/set_config_option" && frame["params"]["value"] == "peer-spec"
    }));
}

#[test]
fn opencode_refuses_malformed_efforts_instead_of_substituting_default() {
    let provider = FakeAgent::new(script(completed("Answer.")));
    for options in [
        json!([]),
        json!([{"value":"high"}]),
        json!([
            {"value":"high"},{"value":"high"},{"value":"default"}
        ]),
    ] {
        let mut script = with_efforts(script(completed("Answer.")));
        script["rules"][0]["steps"][0]["respond"]["configOptions"][1]["options"] = options;
        fake_provider::write_script(&provider.executable, &script);
        let status = provider
            .app
            .check_provider(ProviderKind::OpenCode, &Cancellation::new())
            .unwrap();
        assert!(matches!(status.state, InstallState::Unavailable { .. }));
    }
}

/// Composer admission must work when OpenCode is the only enabled provider, including Home.
#[test]
fn opencode_only_provider_can_send_from_composer() {
    let provider = FakeAgent::new(script(completed("Answer.")));
    provider
        .app
        .save_provider_program(
            ProviderKind::Codex,
            ProviderProgram {
                enabled: false,
                executable_path: None,
            },
        )
        .unwrap();
    provider
        .app
        .configure_agent(InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider: ProviderKind::OpenCode,
                model_id: "anthropic/claude-sonnet-4-6".into(),
            },
            reasoning_effort: "default".into(),
        })
        .unwrap();
    let state = provider
        .app
        .composer_state(&provider.fixture.conversation_id)
        .unwrap();
    assert!(
        state.send_unavailable.is_none(),
        "{:?}",
        state.send_unavailable
    );
    assert_eq!(
        state.selection.unwrap().model.provider,
        ProviderKind::OpenCode
    );
}

#[test]
fn opencode_off_starts_nothing() {
    let provider = FakeAgent::new(script(completed("Answer.")));
    let mut program = provider
        .app
        .provider_program(ProviderKind::OpenCode)
        .unwrap();
    program.enabled = false;
    provider
        .app
        .save_provider_program(ProviderKind::OpenCode, program)
        .unwrap();
    let before = provider.frames().len();
    let status = provider
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::Disabled);
    assert_eq!(provider.frames().len(), before);
    let result = provider.app.configure_agent(InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: ProviderKind::OpenCode,
            model_id: "anthropic/claude-sonnet-4-6".into(),
        },
        reasoning_effort: "default".into(),
    });
    assert!(result.is_err());
}

#[test]
fn opencode_discovery_rejects_unsupported_versions() {
    let provider = FakeAgent::new(script(completed("Answer")));
    for version in ["1.18.0", "3.0.0"] {
        let mut script = script(completed("Answer"));
        script["version"] = json!(version);
        fake_provider::write_script(&provider.executable, &script);
        let status = provider
            .app
            .check_provider(ProviderKind::OpenCode, &Cancellation::new())
            .unwrap();
        assert_ne!(status.state, InstallState::Ready);
    }
}

/// Deliberate installed-program metadata check. It creates an empty OpenCode session but sends
/// no prompt, makes no paid model call and prints neither credentials nor provider diagnostics.
#[test]
#[ignore = "requires an installed, authenticated OpenCode 1.x; no model call"]
fn real_opencode_metadata() {
    let directory =
        std::env::temp_dir().join(format!("peer-opencode-metadata-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let program = ProviderProgram {
        enabled: true,
        executable_path: None,
    };
    let executable = resolve(&program).expect("OpenCode native program is installed");
    let cancellation = Cancellation::new();
    let mut client = start(&executable, &directory, &cancellation).unwrap();
    let session = client.new_session(&directory, &[], &cancellation).unwrap();
    let models = client
        .models(&session, preferred_efforts, &cancellation)
        .unwrap();
    assert!(!models.is_empty(), "OpenCode must have a connected backend");
    let id = session["sessionId"].as_str().unwrap();
    for (config_id, value) in [("mode", "peer-spec"), ("model", models[0].id.as_str())] {
        let result = client
            .request(
                "session/set_config_option",
                json!({"sessionId":id,"configId":config_id,"value":value}),
                &cancellation,
            )
            .unwrap();
        assert!(
            result["configOptions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|option| option["id"] == config_id && option["currentValue"] == value)
        );
    }
    let reasoning = models
        .iter()
        .find(|model| model.reasoning_efforts.len() > 1)
        .expect("a connected model offers reasoning levels");
    client
        .set_option(id, "model", &reasoning.id, &cancellation)
        .unwrap();
    for effort in &reasoning.reasoning_efforts {
        client
            .set_option(id, "effort", effort, &cancellation)
            .unwrap();
    }
    println!(
        "Reasoning metadata and selection verified: {} {:?}",
        reasoning.id, reasoning.reasoning_efforts
    );
    println!(
        "OpenCode ACP metadata verified: {} connected models; Anthropic connected: {}. No model prompt sent.",
        models.len(),
        models
            .iter()
            .any(|model| model.id.starts_with("anthropic/"))
    );
    drop(client);
    std::fs::remove_dir_all(directory).unwrap();
}

/// Deliberate small paid Claude request over the installed OpenCode. Only disposable sample
/// text is sent. This verifies actual file tools and proposal derivation without shell approval.
#[test]
#[ignore = "uses the user's OpenCode Anthropic API credentials for one small Haiku edit"]
fn real_opencode_workspace_edit() {
    let (fixture, app) = installed_opencode();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app.save_draft(&draft.id, draft.revision, &draft.title, "In README.md replace only the first heading with '# OpenCode verified'. Retain the remaining text exactly. Use file tools only; do not run commands. Reply briefly when done.").unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let before = std::fs::read(fixture.root.join("spec/README.md")).unwrap();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &posted.message_id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    let finished = loop {
        let current = app.agent_run(&run.run_id).unwrap();
        if !current.status.is_active() {
            break current;
        }
        if Instant::now() >= deadline || current.status == AgentRunStatus::WaitingForAnswers {
            app.stop_agent(&run.run_id).unwrap();
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap();
            panic!("The file-only OpenCode validation did not complete without commands.");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(
        std::fs::read(fixture.root.join("spec/README.md")).unwrap(),
        before
    );
    assert!(
        app.agent_run_proposal(&run.run_id).unwrap().is_some(),
        "the real provider's file edit must produce a reviewable proposal; reply: {:?}; work: {:?}",
        finished.provisional_text,
        app.conversation_work_steps(&fixture.conversation_id)
            .unwrap()
    );
    let usage = app.context_usage(&fixture.conversation_id).unwrap();
    if let ContextState::Reported(observation) = usage.state {
        println!(
            "Real OpenCode Claude edit verified. Reported session cost: {:?}",
            observation.session_cost
        );
    }
    app.stop_all_agents().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// Opens the real installed provider against disposable sample files and the smallest
/// connected Claude model. Callers are ignored tests because prompting incurs API usage.
fn installed_opencode() -> (ProposalFixture, Workbench) {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let executable = resolve(&ProviderProgram {
        enabled: true,
        executable_path: None,
    })
    .unwrap();
    app.save_provider_program(
        ProviderKind::OpenCode,
        ProviderProgram {
            enabled: true,
            executable_path: Some(executable.to_string_lossy().into_owned()),
        },
    )
    .unwrap();
    let status = app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::Ready);
    let (_, models) = discover(
        &app.core,
        &app.provider_program(ProviderKind::OpenCode).unwrap(),
        &fixture.root,
        &Cancellation::new(),
    )
    .unwrap();
    let model = models
        .iter()
        .find(|model| model.id == "anthropic/claude-haiku-4-5")
        .expect("the connected Anthropic backend offers Haiku 4.5");
    app.configure_agent(InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: ProviderKind::OpenCode,
            model_id: model.id.clone(),
        },
        reasoning_effort: model.default_reasoning_effort.clone(),
    })
    .unwrap();
    (fixture, app)
}

/// Exercises the installed provider's real directory prerequisite, command approval,
/// and both decisions. The sole executable command is pwd in a disposable sample folder.
#[test]
#[ignore = "uses the user's OpenCode Anthropic API credentials for two small approval requests"]
fn real_opencode_command_approval() {
    for decision in ["Allow", "Deny"] {
        let (fixture, app) = installed_opencode();
        let cwd = std::fs::canonicalize(fixture.root.join("spec")).unwrap();
        let before = std::fs::read(cwd.join("README.md")).unwrap();
        let draft = app
            .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let body = format!(
            "Use the bash tool once with command exactly `pwd` and workdir exactly `{}`. Do not read or edit files. If permission is denied, do not retry or use another tool. Reply briefly with the outcome.",
            cwd.display()
        );
        let draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, &body)
            .unwrap();
        let posted = app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
        let run = app
            .begin_agent_action(
                &fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                app.read_conversation(&fixture.conversation_id)
                    .unwrap()
                    .message_version,
                &posted.message_id,
                AgentActionIntent::Answer,
                None,
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut answered = false;
        let finished = loop {
            let current = app.agent_run(&run.run_id).unwrap();
            if !current.status.is_active() {
                break current;
            }
            if Instant::now() >= deadline {
                app.stop_agent(&run.run_id).unwrap();
                app.wait_for_agents_to_stop(Duration::from_secs(10))
                    .unwrap();
                panic!("Real OpenCode {decision} approval timed out");
            }
            if current.status == AgentRunStatus::WaitingForAnswers {
                assert!(!answered, "the provider must not retry a denied command");
                let request = current.question_request.unwrap();
                let approval = request.approval.unwrap();
                assert_eq!(approval.kind, crate::agent::AgentApprovalKind::Command);
                assert_eq!(approval.command.as_deref(), Some("pwd"));
                assert_eq!(approval.cwd.as_deref(), cwd.to_str());
                let draft = app
                    .save_agent_question_draft(
                        &run.run_id,
                        &request.request_id,
                        0,
                        vec![AgentAnswer {
                            question_id: "approval".into(),
                            answers: vec![decision.into()],
                        }],
                    )
                    .unwrap();
                app.answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
                    .unwrap();
                answered = true;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(
            answered,
            "real command never reached approval: {:?}",
            finished.error
        );
        // Deny lets the agent continue without the command (`continue_loop_on_deny`): both
        // decisions end with the agent's own answer.
        assert_eq!(
            finished.status,
            AgentRunStatus::Completed,
            "{decision}: {:?}",
            finished.error
        );
        assert_eq!(std::fs::read(cwd.join("README.md")).unwrap(), before);
        println!(
            "Real OpenCode command {decision}: approval reached; terminal status {:?}; source unchanged.",
            finished.status
        );
        app.stop_all_agents().unwrap();
        assert!(
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
    }
}

/// Full access and Steer now against the installed provider: the run's commands are allowed
/// without a question, and a message steered while a slow command runs is taken into the same
/// turn (delivered by its own `end_turn` response) and shapes the final answer.
#[test]
#[ignore = "uses the user's OpenCode Anthropic API credentials for one small command turn"]
fn real_opencode_full_access_and_steer() {
    let (fixture, app) = installed_opencode();
    app.save_default_access(crate::agent::Access::FULL).unwrap();
    let cwd = std::fs::canonicalize(fixture.root.join("spec")).unwrap();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let body = format!(
        "Use the bash tool once with command exactly `sleep 8 && echo slept` and workdir exactly `{}`. Do not read or edit files. Then reply with one short sentence.",
        cwd.display()
    );
    let draft = app
        .save_draft(&draft.id, draft.revision, &draft.title, &body)
        .unwrap();
    let posted = app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            app.read_conversation(&fixture.conversation_id)
                .unwrap()
                .message_version,
            &posted.message_id,
            AgentActionIntent::Answer,
            None,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    let steer = uuid::Uuid::new_v4().to_string();
    let mut steered_at = None;
    let finished = loop {
        let current = app.agent_run(&run.run_id).unwrap();
        if !current.status.is_active() {
            break current;
        }
        assert_ne!(
            current.status,
            AgentRunStatus::WaitingForAnswers,
            "full access must not ask"
        );
        if Instant::now() >= deadline {
            app.stop_agent(&run.run_id).unwrap();
            app.wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap();
            panic!("Real OpenCode full access turn timed out");
        }
        // Steer once the slow command is running.
        let commanding = app
            .conversation_work_steps(&fixture.conversation_id)
            .unwrap()
            .iter()
            .filter(|run_steps| run_steps.run_id == run.run_id)
            .flat_map(|run_steps| run_steps.steps.iter().flatten())
            .any(|step| step.kind == crate::agent::work_steps::RunWorkStepKind::Command);
        if steered_at.is_none() && current.status == AgentRunStatus::Running && commanding {
            app.steer_text(
                &run.run_id,
                &steer,
                "Also end your final reply with the word BANANA.",
            )
            .unwrap();
            steered_at = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(steered_at.is_some(), "the command never started");
    assert!(
        app.list_agent_question_drafts(&run.run_id)
            .unwrap()
            .is_empty()
    );
    let receipt = app.agent_steering(&steer).unwrap().unwrap();
    assert_eq!(
        receipt.status,
        crate::agent::AgentSteeringStatus::Delivered,
        "{receipt:?}"
    );
    let messages = app.list_messages(&fixture.conversation_id, 0).unwrap();
    let answer = &messages.last().unwrap().body;
    println!("Real OpenCode full access + steer: {answer:?}");
    assert!(answer.contains("BANANA"), "{answer:?}");
    app.stop_all_agents().unwrap();
    assert!(
        app.wait_for_agents_to_stop(Duration::from_secs(10))
            .unwrap()
    );
}

/// The arguments and environment of OpenCode's ACP launch with the extensions' `servers`.
fn acp_launch(
    scratch: &Path,
    servers: &[crate::agent::extensions::McpServer],
) -> (
    Vec<String>,
    std::collections::BTreeMap<String, Option<String>>,
) {
    let command = super::invocation::command(Path::new("opencode"), scratch, servers).unwrap();
    let arguments = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let environment = command
        .get_envs()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect();
    (arguments, environment)
}

/// SPEC-031 no-extension invariant (OpenCode over ACP): without an extension the launch's
/// arguments and permissions are exactly the ones before extensions existed; an extension with
/// agent tools only allows its server's tools (`peerspec-<id>_*`) and changes nothing else.
#[test]
fn opencode_acp_launch_allows_only_the_extension_tools_it_is_given() {
    let scratch = std::env::temp_dir().join(format!("peer-oc-launch-{}", uuid::Uuid::new_v4()));
    let (arguments, environment) = acp_launch(&scratch, &[]);
    assert_eq!(
        arguments,
        ["acp", "--pure", "--hostname", "127.0.0.1", "--port", "0"]
    );
    let permissions = r#"{"*":"deny","bash":"ask","codesearch":"ask","edit":"ask","external_directory":"ask","glob":"ask","grep":"ask","read":"ask","webfetch":"ask","websearch":"ask"}"#;
    assert_eq!(
        environment["OPENCODE_PERMISSION"].as_deref(),
        Some(permissions)
    );
    let content: serde_json::Value =
        serde_json::from_str(environment["OPENCODE_CONFIG_CONTENT"].as_deref().unwrap()).unwrap();
    assert!(content.get("mcp").is_none(), "{content}");
    assert_eq!(
        content["permission"],
        serde_json::from_str::<serde_json::Value>(permissions).unwrap()
    );
    let server = crate::agent::extensions::McpServer::stdio(
        "peerspec-flow".into(),
        "/extensions/flow/event-demo".into(),
        vec!["mcp".into(), "--root".into(), "/copy".into()],
    );
    let (with_arguments, with_environment) = acp_launch(&scratch, &[server]);
    assert_eq!(with_arguments, arguments);
    let mut allowed: serde_json::Value = serde_json::from_str(permissions).unwrap();
    allowed["peerspec-flow_*"] = json!("allow");
    let with_permissions: serde_json::Value =
        serde_json::from_str(with_environment["OPENCODE_PERMISSION"].as_deref().unwrap()).unwrap();
    assert_eq!(with_permissions, allowed);
    let with_content: serde_json::Value = serde_json::from_str(
        with_environment["OPENCODE_CONFIG_CONTENT"]
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(with_content["permission"], allowed);
    assert_eq!(with_content["agent"]["peer-spec"]["permission"], allowed);
    std::fs::remove_dir_all(scratch).unwrap();
}

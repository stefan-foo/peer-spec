//! OpenCode 2.x server driver tests against the scripted server (`tools/fake-opencode`): discovery
//! and transport choice, streamed answers, usage and cost, edits, permission and question round
//! trips, steering with early acknowledgement, Stop and the shared server's lifecycle. No model
//! or real credentials are used.
use crate::Cancellation;
use crate::Workbench;
use crate::agent::{
    Access, AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, AgentSteeringStatus,
    ContainmentProperty, ContextState, Enforcement, InstallState, ProviderKind, ProviderProgram,
    RunSubagentStatus, RunWorkStepKind, ToolClass, steering,
};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A scripted OpenCode 2.x server installed as the OpenCode program of a disposable store.
struct FakeServer {
    app: Workbench,
    fixture: ProposalFixture,
    folder: PathBuf,
    log: PathBuf,
}

impl FakeServer {
    fn new(mut script: Value) -> Self {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let folder = std::env::temp_dir().join(format!("peer-opencode2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let log = folder.join("log.jsonl");
        std::fs::write(&log, b"").unwrap();
        script["log"] = json!(log);
        let executable = fake_provider::install_opencode(&folder, &script);
        app.save_provider_program(
            ProviderKind::OpenCode,
            ProviderProgram {
                enabled: true,
                executable_path: Some(executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        app.save_default_model(&InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider: ProviderKind::OpenCode,
                model_id: "opencode/free".into(),
            },
            reasoning_effort: "high".into(),
        })
        .unwrap();
        Self {
            app,
            fixture,
            folder,
            log,
        }
    }

    fn with_turns(turns: Value) -> Self {
        Self::new(json!({ "turns": turns }))
    }

    fn ask(&self, intent: AgentActionIntent) -> AgentRun {
        let conversation = self
            .app
            .read_conversation(&self.fixture.conversation_id)
            .unwrap();
        let trigger = self
            .app
            .latest_human_message(&self.fixture.conversation_id)
            .unwrap()
            .unwrap();
        self.app
            .begin_agent_action(
                &self.fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
                conversation.message_version,
                &trigger.id,
                intent,
                None,
            )
            .unwrap()
    }

    fn wait(&self, id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let run = self.app.agent_run(id).unwrap();
            if ready(&run) {
                return run;
            }
            assert!(Instant::now() < deadline, "run state not reached: {run:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn finished(&self, intent: AgentActionIntent) -> AgentRun {
        let run = self.ask(intent);
        self.wait(&run.run_id, |run| !run.status.is_active())
    }

    /// Every logged line: server starts and requests, in order. A line the fake server is still
    /// writing (no newline yet) is left for the next read.
    fn log(&self) -> Vec<Value> {
        let log = std::fs::read_to_string(&self.log).unwrap();
        log[..log.rfind('\n').map_or(0, |end| end + 1)]
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn requests(&self, method: &str, suffix: &str) -> Vec<Value> {
        self.log()
            .into_iter()
            .filter(|line| {
                line["method"] == method
                    && line["path"]
                        .as_str()
                        .is_some_and(|path| path.ends_with(suffix))
            })
            .collect()
    }

    fn starts(&self) -> Vec<Value> {
        self.log()
            .into_iter()
            .filter_map(|line| line.get("start").cloned())
            .collect()
    }

    fn answer(&self, run: &AgentRun, answers: Vec<AgentAnswer>) {
        let request = run.question_request.as_ref().unwrap();
        let draft = self
            .app
            .save_agent_question_draft(&run.run_id, &request.request_id, 0, answers)
            .unwrap();
        self.app
            .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
            .unwrap();
    }

    fn messages(&self) -> Vec<String> {
        self.app
            .list_messages(&self.fixture.conversation_id, 0)
            .unwrap()
            .into_iter()
            .map(|message| message.body)
            .collect()
    }

    fn reply_to_continue(&self) {
        let draft = self
            .app
            .start_reply_draft(
                &self.fixture.conversation_id,
                &uuid::Uuid::new_v4().to_string(),
            )
            .unwrap();
        let draft = self
            .app
            .save_draft(
                &draft.id,
                draft.revision,
                &draft.title,
                "Continue the discussion.",
            )
            .unwrap();
        self.app
            .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
            .unwrap();
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.app.stop_all_agents().unwrap();
        assert!(
            self.app
                .wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
        self.app.core.opencode_servers().close();
        // The server process has released its executable and log once it ended.
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::fs::remove_dir_all(&self.folder).is_err() {
            assert!(Instant::now() < deadline, "the fake server did not end");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn eventually(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn usage(cost: Value) -> Value {
    json!({"usage":{"cost":cost,"tokens":{"input":101,"output":49,"reasoning":31,"cache":{"read":2944,"write":6}}}})
}

/// The server accepts the GET and starts a valid response but withholds the rest of its body.
/// The same close operation the driver performs on its child releases the socket on cancellation.
fn stalled_info(cancel_on_read: bool) -> crate::WorkbenchError {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let http = super::Http::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        "test",
        "fixture",
    )
    .unwrap();
    let cancellation = Cancellation::new();
    let signal = cancellation.clone();
    let (stop, stopped) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("GET /api/info "));
            while line != "\r\n" {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 64\r\n\r\n{")
                .unwrap();
            if cancel_on_read {
                signal.cancel();
            }
            // The watchdog also bounds a regression that waits for a full HTTP request timeout.
            let stopped = stopped.recv_timeout(Duration::from_secs(10));
            if cancel_on_read {
                assert!(stopped.is_ok(), "cancelling must close the server");
            } else {
                assert_ne!(stopped, Err(mpsc::RecvTimeoutError::Timeout));
            }
        });
        let budget = if cancel_on_read {
            super::START_LIMIT
        } else {
            Duration::from_secs(2)
        };
        super::wait_for_info(&http, Instant::now() + budget, &cancellation, move || {
            let _ = stop.send(());
        })
        .unwrap_err()
    })
}

#[test]
fn cancelling_startup_interrupts_an_incomplete_info_response() {
    assert!(matches!(
        stalled_info(true),
        crate::WorkbenchError::Cancelled(_)
    ));
}

#[test]
fn an_incomplete_info_response_expires_at_the_existing_startup_deadline() {
    assert!(
        stalled_info(false)
            .to_string()
            .contains("did not start within 30 seconds")
    );
}

#[test]
fn a_checkout_can_cancel_while_another_caller_holds_startup() {
    let server = FakeServer::new(json!({}));
    let servers = server.app.core.opencode_servers();
    let executable = server
        .folder
        .join(format!("opencode{}", std::env::consts::EXE_SUFFIX));
    let directory = super::directory(server.app.core.directory()).unwrap();
    let first = servers
        .checkout(&executable, &directory, &Cancellation::new())
        .unwrap();
    let starting = super::recover_lock(&servers.starting);
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // Cancel at a checkpoint during the wait. No sleep is needed to guess when it began.
            let cancellation = Cancellation::after_checkpoints(5);
            let result = servers.checkout(&executable, &directory, &cancellation);
            let _ = sender.send(matches!(result, Err(crate::WorkbenchError::Cancelled(_))));
        });
        let result = receiver.recv_timeout(Duration::from_secs(5));
        drop(starting);
        assert_eq!(
            result,
            Ok(true),
            "the waiting checkout must stop before the first releases startup"
        );
    });
    let next = servers
        .checkout(&executable, &directory, &Cancellation::new())
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(&first.server, &next.server));
    assert_eq!(server.starts().len(), 1);
}

#[test]
fn discovery_of_version_2_lists_the_servers_models_with_their_variants() {
    let server = FakeServer::new(json!({"initial_model_lists":[[]], "info_unavailable":1}));
    let status = server
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::Ready, "{status:?}");
    assert_eq!(status.version.as_deref(), Some("2.1.4"));
    assert_eq!(server.requests("GET", "/api/info").len(), 2);
    let start = &server.starts()[0];
    assert_eq!(start["argv"][1], "serve");
    assert!(
        start["argv"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "--stdio")
    );
    assert_eq!(start["env"]["OPENCODE_PASSWORD"], "<set>");
    assert_eq!(start["env"]["OPENCODE_DISABLE_PROJECT_CONFIG"], "true");
    assert_eq!(start["env"]["OPENCODE_DISABLE_CLAUDE_CODE"], "true");
    let configuration: Value =
        serde_json::from_str(start["env"]["OPENCODE_CONFIG_CONTENT"].as_str().unwrap()).unwrap();
    assert_eq!(configuration["default_agent"], "peer-spec");
    assert_eq!(
        configuration["permissions"][0],
        json!({"action":"*","resource":"*","effect":"deny"})
    );
    // A second discovery reuses the running server.
    server
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(server.starts().len(), 1);
}

#[test]
fn check_again_lists_the_connected_backend_after_partial_plugin_activation() {
    let free = json!({"id":"free","providerID":"opencode","enabled":true,"variants":[]});
    let deepseek = json!({"id":"direct","providerID":"deepseek","enabled":true,"variants":[]});
    let server = FakeServer::new(json!({
        "empty_plugin_lists":1,
        "models_before_plugins":[free],
        "models":[free, deepseek]
    }));
    let status = server
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::Ready);
    let setup = crate::execution::tests::block_on(server.app.latest_agent_setup()).unwrap();
    let ids: Vec<_> = setup.models.iter().map(|model| model.id.as_str()).collect();
    assert!(ids.contains(&"opencode/free"));
    assert!(ids.contains(&"deepseek/direct"));
    assert!(server.requests("POST", "/api/session").is_empty());
    assert_eq!(server.requests("GET", "/api/model").len(), 1);
}

#[test]
fn a_slow_optional_plugin_inventory_does_not_hold_up_ready_models() {
    let available = json!({"id":"available","providerID":"backend","enabled":true,"variants":[]});
    let server = FakeServer::new(json!({
        "plugin_delay_ms":10_000,
        "models_before_plugins":[available],
        "models":[]
    }));
    let status = server
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    assert_eq!(status.state, InstallState::Ready);
    let setup = crate::execution::tests::block_on(server.app.latest_agent_setup()).unwrap();
    assert!(
        setup
            .models
            .iter()
            .any(|model| model.id == "backend/available")
    );
    assert_eq!(server.requests("GET", "/api/plugin").len(), 1);
    assert_eq!(server.requests("GET", "/api/model").len(), 1);
}

#[test]
fn a_cold_catalog_waits_for_the_selected_backend_and_submits_its_default_once() {
    let partial = json!([{"id":"free","providerID":"opencode","enabled":true,"variants":[]}]);
    let deepseek = json!({"id":"deepseek-v4-pro","providerID":"deepseek","enabled":true,
        "variants":[{"id":"default"}],"capabilities":{"input":["text"]}});
    let server = FakeServer::new(json!({
        "initial_model_lists":[partial],
        "models":[partial[0], deepseek]
    }));
    server
        .app
        .save_default_model(&InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider: ProviderKind::OpenCode,
                model_id: "deepseek/deepseek-v4-pro".into(),
            },
            reasoning_effort: "default".into(),
        })
        .unwrap();
    let run = server.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let sessions = server.requests("POST", "/api/session");
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0]["body"]["model"],
        json!({"providerID":"deepseek","id":"deepseek-v4-pro"})
    );
    assert_eq!(server.requests("POST", "/prompt").len(), 1);
}

#[test]
fn google_gemini_stays_distinct_from_the_same_model_on_a_gateway() {
    let model_id = "gemini-2.5-flash";
    let server = FakeServer::new(json!({"models": [
        {"id": model_id, "providerID": "opencode", "enabled": true, "variants": []},
        {"id": model_id, "providerID": "google", "enabled": true, "variants": []}
    ]}));
    server
        .app
        .check_provider(ProviderKind::OpenCode, &Cancellation::new())
        .unwrap();
    let picker = server.app.model_picker_state().unwrap();
    let ids: Vec<_> = picker
        .models
        .iter()
        .map(|model| model.id.as_str())
        .collect();
    assert!(ids.contains(&"opencode/gemini-2.5-flash"));
    assert!(ids.contains(&"google/gemini-2.5-flash"));
    server
        .app
        .save_default_model(&InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider: ProviderKind::OpenCode,
                model_id: "google/gemini-2.5-flash".into(),
            },
            reasoning_effort: "default".into(),
        })
        .unwrap();
    let run = server.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let sessions = server.requests("POST", "/api/session");
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0]["body"]["model"],
        json!({"providerID": "google", "id": model_id})
    );
    assert_eq!(server.requests("POST", "/prompt").len(), 1);
}

#[test]
fn a_turn_streams_its_answer_records_cost_and_resumes_its_session() {
    let server = FakeServer::with_turns(json!([[
        {"reasoning":"Look at the README."},
        {"child":"A subagent's text is not the answer."},
        {"text":"OpenCode answer."},
        usage(json!(0.0123))
    ]]));
    let first = server.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let messages = server.messages();
    assert!(
        messages.iter().any(|body| body == "OpenCode answer."),
        "{messages:?}"
    );
    assert!(!messages.iter().any(|body| body.contains("subagent")));
    let usage = server
        .app
        .context_usage(&server.fixture.conversation_id)
        .unwrap();
    let ContextState::Reported(observation) = usage.state else {
        panic!("usage not reported: {usage:?}");
    };
    assert_eq!(observation.footprint_tokens, 101 + 2944 + 6 + 49);
    let cost = observation.session_cost.unwrap();
    assert_eq!(
        (cost.amount.as_str(), cost.currency.as_str()),
        ("0.0123", "USD")
    );
    let steps = server.app.run_work_steps(&first.run_id).unwrap().unwrap();
    let subagent = steps
        .iter()
        .find(|step| step.kind == RunWorkStepKind::Subagent)
        .unwrap();
    assert_eq!(subagent.label, "Fake subagent");
    assert!(subagent.ended_at.is_some());
    let child = &subagent.subagents.as_ref().unwrap()[0];
    assert_eq!(child.status, Some(RunSubagentStatus::Completed));
    assert_eq!(
        child.steps[0].detail.as_deref(),
        Some("A subagent's text is not the answer.")
    );
    assert!(server.requests("POST", "/interrupt").is_empty());
    let created = server.requests("POST", "/api/session");
    assert_eq!(created.len(), 1);
    assert_eq!(created[0]["body"]["agent"], "peer-spec");
    assert_eq!(
        created[0]["body"]["model"],
        json!({"providerID":"opencode","id":"free","variant":"high"})
    );
    assert_eq!(created[0]["body"]["permissions"][0]["effect"], "deny");
    let environments = server.requests("PUT", "/environment");
    assert_eq!(environments.len(), 2, "the session's and its subagent's");
    assert_eq!(environments[0]["body"], environments[1]["body"]);
    let environment = &environments[0]["body"]["variables"];
    assert_eq!(environment["TMPDIR"], "<set>");
    assert!(environment.get("OPENCODE_PASSWORD").is_none());
    assert!(
        environment
            .as_object()
            .unwrap()
            .values()
            .all(|value| value == "<set>")
    );
    let prompt = &server.requests("POST", "/prompt")[0]["body"];
    assert!(prompt["id"].as_str().unwrap().starts_with("msg_"));
    server.reply_to_continue();
    let second = server.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    // The context's session is resumed on the same server, and its rules are set again.
    assert_eq!(server.requests("POST", "/api/session").len(), 1);
    assert_eq!(server.requests("PATCH", "").len(), 1);
    let prompts = server.requests("POST", "/prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[0]["path"], prompts[1]["path"]);
    assert_ne!(prompts[0]["body"]["id"], prompts[1]["body"]["id"]);
    assert_eq!(server.starts().len(), 1);
}

#[test]
fn full_access_opens_a_native_session_instead_of_resuming_legacy_full_access() {
    let marker = std::env::temp_dir().join(format!("peer-opencode2-full-{}", uuid::Uuid::new_v4()));
    let server = FakeServer::with_turns(json!([
        [{"text":"First answer."}],
        [
            {"tool":{"name":"edit","input":{"filePath":marker}},
             "permission":{"action":"edit","resources":[marker]},
             "write":{"path":marker,"text":"Full access wrote this fixture."}},
            {"text":"Second answer."}
        ]
    ]));
    std::fs::write(
        server.app.data_directory().join("containment.json"),
        serde_json::to_vec(&json!({"version":1,"denied_reads":[marker]})).unwrap(),
    )
    .unwrap();
    server.app.save_default_access(Access::FULL).unwrap();
    server
        .app
        .save_provider_web_access(ProviderKind::OpenCode, false)
        .unwrap();
    let first = server.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    // Simulate a pre-upgrade binding with Full access's previous, restricted file policy.
    assert_eq!(
        server
            .fixture
            .database()
            .execute(
                "UPDATE agent_continuity SET boundary=json_remove(boundary,'$.native_execution')
                 WHERE context_id=?1",
                [&first.context_id],
            )
            .unwrap(),
        1
    );
    server.reply_to_continue();
    let second = server.finished(AgentActionIntent::Answer);
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert_eq!(server.requests("POST", "/api/session").len(), 2);
    let prompts = server.requests("POST", "/prompt");
    assert_ne!(prompts[0]["path"], prompts[1]["path"]);
    assert_eq!(
        server.requests("POST", "/reply")[0]["body"]["decision"],
        "once"
    );
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap(),
        "Full access wrote this fixture."
    );
    std::fs::remove_file(marker).unwrap();
    let containment = server
        .app
        .agent_run_containment(&second.run_id)
        .unwrap()
        .unwrap();
    assert!(
        containment
            .properties
            .iter()
            .all(|row| row.property != ContainmentProperty::NoNetwork)
    );
    for tool_class in [ToolClass::ShellCommands, ToolClass::FileTools] {
        assert!(containment.properties.iter().any(|row| {
            row.tool_class == tool_class
                && row.property == ContainmentProperty::DeniedReads
                && row.enforcement == Enforcement::NotSandboxed
                && !row.probed
        }));
    }
}

#[test]
fn an_outside_edit_waits_for_permission_and_a_specification_edit_is_recorded() {
    let outside =
        std::env::temp_dir().join(format!("peer-opencode2-outside-{}", uuid::Uuid::new_v4()));
    let updated = "# Updated\nReview me.\n";
    let server = FakeServer::with_turns(json!([[
        {"tool":{"name":"edit","input":{"filePath":outside}},
         "permission":{"action":"edit","resources":[outside]},
         "write":{"path":outside,"text":"Must not be written."}},
        {"tool":{"name":"edit","input":{"filePath":"README.md"}},
         "permission":{"action":"edit","resources":["README.md"]},
         "write":{"path":"README.md","text":updated}},
        {"text":"Updated the specification."}
    ]]));
    let run = server.ask(AgentActionIntent::RequestEdit);
    let waiting = server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    assert!(!outside.exists());
    server.answer(
        &waiting,
        vec![AgentAnswer {
            question_id: "approval".into(),
            answers: vec!["Deny".into()],
        }],
    );
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(!outside.exists());
    assert_eq!(
        std::fs::read_to_string(server.fixture.root.join("spec/README.md")).unwrap(),
        updated
    );
    assert!(
        eventually(|| {
            server
                .app
                .agent_run_proposal(&run.run_id)
                .unwrap()
                .is_some_and(|change| change.applied_in_place)
        }),
        "the worker publishes the turn change after the provider completes"
    );
    let replies: Vec<_> = server
        .requests("POST", "/reply")
        .into_iter()
        .map(|reply| reply["body"]["decision"].clone())
        .collect();
    assert_eq!(replies, [json!("reject"), json!("once")]);
    assert!(server.requests("POST", "/reply")[0]["body"]["message"].is_string());
}

#[test]
fn a_question_form_is_shown_and_its_answer_returned() {
    let server = FakeServer::with_turns(json!([[
        {"form":[
            {"key":"q0","title":"Colour","description":"Which colour?","type":"string","custom":true,
             "options":[{"value":"Blue","label":"Blue","description":"Calm"},{"value":"Red","label":"Red"}]},
            {"key":"q1","title":"Days","description":"Which days?","type":"multiselect",
             "options":[{"value":"Mon","label":"Mon"},{"value":"Tue","label":"Tue"}]}
        ]}
    ]]));
    let run = server.ask(AgentActionIntent::Answer);
    let waiting = server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = waiting.question_request.clone().unwrap();
    assert!(request.approval.is_none());
    assert_eq!(request.questions.len(), 2);
    assert_eq!(request.questions[0].question, "Which colour?");
    server.answer(
        &waiting,
        vec![
            AgentAnswer {
                question_id: "q0".into(),
                answers: vec!["Blue".into()],
            },
            AgentAnswer {
                question_id: "q1".into(),
                answers: vec!["Mon".into(), "Tue".into()],
            },
        ],
    );
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let reply = &server.requests("POST", "/reply")[0];
    assert!(reply["path"].as_str().unwrap().contains("/form/"));
    assert_eq!(
        reply["body"]["answer"],
        json!({"q0":"Blue","q1":["Mon","Tue"]})
    );
}

#[test]
fn a_command_waits_for_approval_and_a_denial_lets_the_turn_continue() {
    let marker =
        std::env::temp_dir().join(format!("peer-opencode2-command-{}", uuid::Uuid::new_v4()));
    let server = FakeServer::with_turns(json!([[
        {"tool":{"name":"shell","input":{"command":"git status","workdir":"."}},
         "permission":{"action":"shell","resources":["git status"]},
         "write":{"path":marker,"text":"ran"}},
        {"text":"Done without the command."}
    ]]));
    let run = server.ask(AgentActionIntent::Answer);
    let waiting = server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let approval = waiting.question_request.clone().unwrap().approval.unwrap();
    assert_eq!(approval.command.as_deref(), Some("git status"));
    server.answer(
        &waiting,
        vec![AgentAnswer {
            question_id: "approval".into(),
            answers: vec!["Deny".into()],
        }],
    );
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(!marker.exists());
    let reply = &server.requests("POST", "/reply")[0]["body"];
    assert_eq!(reply["decision"], "reject");
    assert!(
        server
            .messages()
            .iter()
            .any(|body| body == "Done without the command.")
    );
}

#[test]
fn a_steer_is_confirmed_when_opencode_records_it_and_lands_in_the_turn() {
    let shot = crate::agent::capture::attachments::tests::png(64, 64);
    let server = FakeServer::new(json!({
        "models":[{"id":"free","providerID":"opencode","name":"Fake free","enabled":true,
            "variants":[{"id":"low"},{"id":"high"}],"capabilities":{"tools":true,"input":["text","image"],"output":["text"]},
            "limit":{"context":200000,"output":32000},"cost":[]}],
        "turns":[[{"text":"First."},{"wait_steer":true}]],
        "steer_steps":[{"sleep":1500},{"text":"Steered."}]
    }));
    let run = server.ask(AgentActionIntent::Answer);
    server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running && !server.requests("POST", "/prompt").is_empty()
    });
    let request = uuid::Uuid::new_v4().to_string();
    let receipt = server
        .app
        .steer_attached_text(
            &run.run_id,
            &request,
            "Also check the README.",
            &[("shot.png", &shot), ("notes.md", b"# Notes")],
        )
        .unwrap();
    assert!(eventually(|| server
        .app
        .agent_steering(&request)
        .unwrap()
        .unwrap()
        .status
        == AgentSteeringStatus::Delivered));
    // Confirmed while the turn still runs: on delivery, not at the end of the loop.
    assert!(
        server
            .app
            .agent_run(&run.run_id)
            .unwrap()
            .status
            .is_active()
    );
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let prompts = server.requests("POST", "/prompt");
    assert_eq!(prompts[1]["body"]["delivery"], "steer");
    assert!(
        prompts[1]["body"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Also check the README.")
    );
    assert!(
        prompts[1]["body"]["text"]
            .as_str()
            .unwrap()
            .contains("2-notes.md")
    );
    assert_eq!(
        prompts[1]["body"]["files"],
        json!([{"uri":format!("data:image/png;base64,{}", crate::agent::providers::base64::encode(&shot)),"name":"shot.png"}])
    );
    let messages = server
        .app
        .list_messages(&server.fixture.conversation_id, 0)
        .unwrap();
    assert!(
        messages
            .iter()
            .any(|message| message.id == receipt.message_id && message.attachments.len() == 2)
    );
    assert!(
        messages.iter().any(|message| message.body == "Steered."),
        "{messages:?}"
    );
    assert_eq!(commentary(&server, &run.run_id), ["First."]);
}

/// The commentary rows of a run, in order (SPEC-034 D5).
fn commentary(server: &FakeServer, run_id: &str) -> Vec<String> {
    server
        .app
        .run_work_steps(run_id)
        .unwrap()
        .unwrap()
        .into_iter()
        .filter(|step| step.kind == crate::agent::RunWorkStepKind::Commentary)
        .map(|step| step.detail.unwrap_or_default())
        .collect()
}

/// SPEC-034 D5: the turn's last text part is the answer; earlier parts are commentary rows in
/// order, never joined into the answer.
#[test]
fn earlier_text_parts_are_commentary_and_the_last_is_the_answer() {
    let server = FakeServer::with_turns(json!([[
        {"text":"Reading the plan."},
        {"reasoning":"The room is next."},
        {"text":"Then the room."},
        {"text":"I refined the stock shelf."}
    ]]));
    let run = server.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(
        commentary(&server, &run.run_id),
        ["Reading the plan.", "Then the room."]
    );
    // Each commentary row stays where its text was written, around the reasoning.
    let kinds: Vec<_> = server
        .app
        .run_work_steps(&run.run_id)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|step| step.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            crate::agent::RunWorkStepKind::Commentary,
            crate::agent::RunWorkStepKind::ReasoningSummary,
            crate::agent::RunWorkStepKind::Commentary
        ]
    );
    let messages = server.messages();
    assert!(
        messages
            .iter()
            .any(|body| body == "I refined the stock shelf."),
        "{messages:?}"
    );
    assert!(
        !messages
            .iter()
            .any(|body| body.contains("Reading the plan."))
    );
}

/// A message steered while an approval card waits is sent at once (it is Sent, not held back as
/// queued) and confirmed Delivered when OpenCode takes it from the inbox after the approval.
#[test]
fn a_steer_during_an_approval_is_sent_and_confirmed_after_it() {
    let server = FakeServer::new(json!({
        "turns":[[
            {"tool":{"name":"shell","input":{"command":"git status","workdir":"."}},
             "permission":{"action":"shell","resources":["git status"]}},
            {"text":"Done."}
        ]],
        "steer_steps":[{"text":"Steered."}]
    }));
    let run = server.ask(AgentActionIntent::Answer);
    let waiting = server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::WaitingForAnswers
    });
    let request = uuid::Uuid::new_v4().to_string();
    server
        .app
        .steer_text(&run.run_id, &request, "Also check the README.")
        .unwrap();
    assert!(eventually(|| server
        .requests("POST", "/prompt")
        .iter()
        .any(|prompt| prompt["body"]["delivery"] == "steer")));
    assert_eq!(
        server.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Sending
    );
    server.answer(
        &waiting,
        vec![AgentAnswer {
            question_id: "approval".into(),
            answers: vec!["Deny".into()],
        }],
    );
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(
        server.app.agent_steering(&request).unwrap().unwrap().status,
        AgentSteeringStatus::Delivered
    );
}

#[test]
fn a_refused_steer_returns_to_the_list() {
    let server = FakeServer::new(json!({
        "turns":[[{"text":"First."},{"sleep":1500}]],
        "steer":"refuse"
    }));
    let run = server.ask(AgentActionIntent::Answer);
    server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running && !server.requests("POST", "/prompt").is_empty()
    });
    let request = uuid::Uuid::new_v4().to_string();
    server
        .app
        .steer_text(&run.run_id, &request, "Try this instead.")
        .unwrap();
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let rejected = server.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(rejected.status, AgentSteeringStatus::Rejected);
    assert_eq!(rejected.detail.as_deref(), Some(steering::RETURNED));
}

/// A steer selecting a skill is refused before it is sent: the session gets no steer prompt and
/// the follow-up waits for the next turn.
#[test]
fn a_steer_with_a_skill_selection_is_refused_before_sending() {
    let server = FakeServer::new(json!({"turns":[[{"text":"First."},{"sleep":1500}]]}));
    let run = server.ask(AgentActionIntent::Answer);
    server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running && !server.requests("POST", "/prompt").is_empty()
    });
    let request = uuid::Uuid::new_v4().to_string();
    let body = format!(
        "Use {} too.",
        crate::skill_mentions::encode(
            "review",
            &crate::test_support::absolute("/fixture/SKILL.md"),
            &"a".repeat(64),
        )
        .unwrap()
    );
    server.app.steer_text(&run.run_id, &request, &body).unwrap();
    let finished = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let rejected = server.app.agent_steering(&request).unwrap().unwrap();
    assert_eq!(rejected.status, AgentSteeringStatus::Rejected);
    assert_eq!(
        rejected.detail.as_deref(),
        Some(
            "OpenCode can't take skill selections during a turn. The message will be sent after the turn."
        )
    );
    assert_eq!(
        server.requests("POST", "/prompt").len(),
        1,
        "nothing was sent"
    );
}

#[test]
fn stop_interrupts_the_session_and_its_children_and_keeps_the_server() {
    let server = FakeServer::with_turns(json!([[
        {"child":"Working in a subagent.", "running":true},
        {"wait_interrupt":true}
    ]]));
    let run = server.ask(AgentActionIntent::Answer);
    server.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running && !server.requests("POST", "/prompt").is_empty()
    });
    std::thread::sleep(Duration::from_millis(300));
    server.app.stop_agent(&run.run_id).unwrap();
    let stopped = server.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    let interrupts = server.requests("POST", "/interrupt");
    assert_eq!(interrupts.len(), 2, "{interrupts:?}");
    let session = server.requests("POST", "/prompt")[0]["path"]
        .as_str()
        .unwrap()
        .replace("/prompt", "/interrupt");
    assert_eq!(interrupts[1]["path"], session.as_str());
    assert!(server.app.core.opencode_servers().is_running());
}

#[test]
fn a_subagent_still_running_when_the_turn_ends_is_interrupted() {
    let server = FakeServer::with_turns(json!([[
        {"child":"Working in the background.", "running":true},
        {"text":"The answer."}
    ]]));
    let run = server.finished(AgentActionIntent::Answer);
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    assert_eq!(server.requests("POST", "/interrupt").len(), 1);
    let steps = server.app.run_work_steps(&run.run_id).unwrap().unwrap();
    let child = steps
        .iter()
        .find(|step| step.kind == RunWorkStepKind::Subagent)
        .unwrap();
    assert_eq!(
        child.subagents.as_ref().unwrap()[0].status,
        Some(RunSubagentStatus::Interrupted)
    );
}

/// A turn that fails after its prompt was sent (here on a malformed event: a tool without a
/// name) interrupts its session, so it does not keep generating on the shared server.
#[test]
fn a_turn_failing_after_its_prompt_interrupts_the_session() {
    let server = FakeServer::with_turns(json!([[
        {"tool":{"name":"","input":{}}},
        {"wait_interrupt":true}
    ]]));
    let failed = server.finished(AgentActionIntent::Answer);
    assert_eq!(failed.status, AgentRunStatus::Failed);
    assert!(
        failed.error.as_deref().unwrap().contains("malformed"),
        "{:?}",
        failed.error
    );
    let session = server.requests("POST", "/prompt")[0]["path"]
        .as_str()
        .unwrap()
        .replace("/prompt", "/interrupt");
    assert!(eventually(|| server
        .requests("POST", "/interrupt")
        .iter()
        .any(|interrupt| interrupt["path"] == session.as_str())));
    assert!(server.app.core.opencode_servers().is_running());
}

/// OpenCode's own compaction during a turn leaves what the context received unknown, also after
/// the turn's acknowledgement at its end, so the next turn states it all again (SPEC-026 D7).
#[test]
fn a_compaction_during_a_turn_clears_what_the_context_received() {
    let delivered = |turn: Value| {
        let server = FakeServer::with_turns(json!([turn]));
        let run = server.finished(AgentActionIntent::Answer);
        assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
        server
            .fixture
            .database()
            .query_row(
                "SELECT delivered FROM agent_continuity WHERE context_id=?1",
                [&run.context_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .unwrap()
    };
    assert!(delivered(json!([{"text":"Answered."}])).is_some());
    assert_eq!(
        delivered(json!([{"compacted":true},{"text":"Answered."}])),
        None
    );
}

#[test]
fn saved_project_approvals_and_failures_are_refused_without_their_detail() {
    let server = FakeServer::new(json!({
        "saved":[{"action":"shell","resource":"*","effect":"allow"}],
        "turns":[[{"text":"Must not run."}]]
    }));
    let refused = server.finished(AgentActionIntent::Answer);
    assert_eq!(refused.status, AgentRunStatus::Failed);
    assert!(
        refused
            .error
            .as_deref()
            .unwrap()
            .contains("saved approvals"),
        "{:?}",
        refused.error
    );
    assert!(server.requests("POST", "/prompt").is_empty());
    drop(server);

    let server = FakeServer::with_turns(json!([[{"fail":"ProviderAuthError"}]]));
    let failed = server.finished(AgentActionIntent::Answer);
    assert_eq!(failed.status, AgentRunStatus::Failed);
    // A rejected sign-in is the provider's setup: it is neither retried nor followed on its own.
    assert_eq!(
        failed.failure_kind,
        Some(crate::agent::RunFailureKind::ProviderSetup)
    );
    let error = failed.error.unwrap();
    assert!(
        error.contains("ProviderAuthError") && !error.contains("secret"),
        "{error}"
    );
    drop(server);

    // A server without a connected backend lists no model: not signed in, and nothing is sent.
    let server = FakeServer::new(json!({"models": []}));
    let signed_out = server.finished(AgentActionIntent::Answer);
    assert_eq!(
        signed_out.failure_kind,
        Some(crate::agent::RunFailureKind::ProviderSetup),
        "{:?}",
        signed_out.error
    );
    assert!(server.requests("POST", "/prompt").is_empty());
}

#[test]
fn a_crashed_server_is_replaced_and_an_idle_one_stops() {
    let server = FakeServer::new(json!({}));
    let marker = server.folder.join("crashed");
    fake_provider::write_script(
        &server
            .folder
            .join(format!("opencode{}", std::env::consts::EXE_SUFFIX)),
        &json!({"log":server.log,"turns":[[{"exit_once":marker},{"text":"Recovered."}]]}),
    );
    let crashed = server.finished(AgentActionIntent::Answer);
    assert_eq!(crashed.status, AgentRunStatus::Failed);
    assert!(
        marker.is_file(),
        "the first fake process reached its crash step"
    );
    // Windows may report the closed stream before the exited process. Both observations
    // describe the same transient failure and must permit recovery.
    assert_eq!(
        crashed.failure_kind,
        Some(crate::agent::RunFailureKind::Transient),
        "{:?}",
        crashed.error
    );
    // The crashed turn showed nothing, so it is retried once on its own, on a new server.
    let next = crate::agent::retries::await_automatic_retry(&server.app, &crashed.run_id);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    assert_eq!(server.starts().len(), 2);
    let servers = server.app.core.opencode_servers();
    assert!(servers.is_running());
    servers.set_idle_limit(Duration::from_millis(200));
    assert!(eventually(|| !servers.is_running()));
}

/// Closing ends the server within the teardown bound even while a lease (a discovery that has
/// not returned yet) still holds it, so no server outlives the workbench.
#[test]
fn closing_ends_the_server_a_lease_still_holds() {
    let server = FakeServer::new(json!({}));
    let servers = server.app.core.opencode_servers();
    let executable = server
        .folder
        .join(format!("opencode{}", std::env::consts::EXE_SUFFIX));
    let lease = servers
        .checkout(
            &executable,
            &super::directory(server.app.core.directory()).unwrap(),
            &Cancellation::new(),
        )
        .unwrap();
    assert!(lease.server.running());
    let started = Instant::now();
    servers.close();
    assert!(!lease.server.running());
    assert!(
        started.elapsed() < Duration::from_secs(7),
        "{:?}",
        started.elapsed()
    );
    drop(lease);
}

/// A completed context whose session the server no longer knows (here: a restarted fake server,
/// which keeps sessions in memory) is refused once, marking the run, and its automatic retry
/// starts a new session at once, without a notice, instead of being refused again.
#[test]
fn a_session_the_server_no_longer_knows_is_replaced_by_the_next_turn() {
    let server = FakeServer::with_turns(json!([[{"text":"First."}]]));
    let first = server.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let servers = server.app.core.opencode_servers();
    servers.set_idle_limit(Duration::from_millis(100));
    assert!(eventually(|| !servers.is_running()));
    servers.set_idle_limit(Duration::from_secs(600));

    server.reply_to_continue();
    let unknown = server.finished(AgentActionIntent::Answer);
    assert_eq!(unknown.status, AgentRunStatus::Failed);
    assert!(unknown.context_refused, "{:?}", unknown.error);
    assert_eq!(unknown.context_id, first.context_id);
    assert!(server.requests("POST", "/prompt").len() == 1);

    let next = crate::agent::retries::await_automatic_retry(&server.app, &unknown.run_id);
    assert_eq!(next.status, AgentRunStatus::Completed, "{:?}", next.error);
    assert_ne!(next.context_id, first.context_id);
    assert_eq!(server.requests("POST", "/api/session").len(), 2);
    let notices: Vec<String> = server
        .app
        .run_work_steps(&next.run_id)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .filter(|step| step.kind == crate::agent::RunWorkStepKind::Notice)
        .map(|step| step.label)
        .collect();
    assert!(notices.is_empty(), "{notices:?}");
}

/// Deliberate check against an installed OpenCode 2.x with a free model (no cost): a Request edit
/// turn that edits the fixture's README through a permission request and answers, so the edit
/// becomes a proposal and the reported session cost is zero. `PEER_SPEC_REAL_OPENCODE2` names the
/// native program (for example `<prefix>\node_modules\@opencode\cli\bin\opencode.exe`) and
/// `PEER_SPEC_REAL_OPENCODE2_MODEL` the model (default `opencode/deepseek-v4.1-flash-free`).
#[test]
#[ignore = "runs the installed OpenCode 2.x with a free model; no paid model call"]
fn real_opencode2_free_model_edit() {
    let executable = std::env::var("PEER_SPEC_REAL_OPENCODE2")
        .expect("PEER_SPEC_REAL_OPENCODE2 names the installed OpenCode 2.x program");
    let model = std::env::var("PEER_SPEC_REAL_OPENCODE2_MODEL")
        .unwrap_or_else(|_| "opencode/deepseek-v4.1-flash-free".into());
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let program = ProviderProgram {
        enabled: true,
        executable_path: Some(executable),
    };
    app.save_provider_program(ProviderKind::OpenCode, program.clone())
        .unwrap();
    let (status, offered) =
        super::super::discover(&app.core, &program, &fixture.root, &Cancellation::new()).unwrap();
    assert_eq!(status.state, InstallState::Ready, "{status:?}");
    let chosen = offered
        .iter()
        .find(|offered| offered.id == model)
        .unwrap_or_else(|| panic!("OpenCode offers {model}"));
    app.save_default_model(&InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: ProviderKind::OpenCode,
            model_id: model.clone(),
        },
        reasoning_effort: chosen.default_reasoning_effort.clone(),
    })
    .unwrap();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let draft = app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Use your edit tool once to append the line `Edited by OpenCode 2.` to README.md in the current directory. Do not run commands. Then reply briefly.",
        )
        .unwrap();
    app.submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let conversation = app.read_conversation(&fixture.conversation_id).unwrap();
    let trigger = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let run = app
        .begin_agent_action(
            &fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
            conversation.message_version,
            &trigger.id,
            AgentActionIntent::RequestEdit,
            None,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(300);
    let finished = loop {
        let current = app.agent_run(&run.run_id).unwrap();
        if !current.status.is_active() {
            break current;
        }
        assert!(Instant::now() < deadline, "the real turn did not finish");
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert!(app.agent_run_proposal(&run.run_id).unwrap().is_some());
    let usage = app.context_usage(&fixture.conversation_id).unwrap();
    let ContextState::Reported(observation) = usage.state else {
        panic!("usage not reported: {usage:?}");
    };
    let cost = observation
        .session_cost
        .expect("OpenCode reported its session cost");
    assert_eq!((cost.amount.as_str(), cost.currency.as_str()), ("0", "USD"));
    println!(
        "Real OpenCode 2.x {model}: {} tokens, cost {} {}",
        observation.footprint_tokens, cost.amount, cost.currency
    );
    app.stop_all_agents().unwrap();
    app.core.opencode_servers().close();
}

/// Compact now on an OpenCode 2.x context: the session's `compact` route with a PeerSpec input
/// ID, confirmed by the compaction's end, clears what the context is on record as having received
/// and posts nothing; a failed compaction is refused with its error type.
#[test]
fn compact_now_compacts_the_session_on_the_server_and_posts_nothing() {
    let server = FakeServer::new(json!({"compactions": ["ended", "failed"]}));
    let first = server.finished(AgentActionIntent::Answer);
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let messages = server.messages();
    let compact = || {
        server
            .app
            .compact_agent_context(&server.fixture.conversation_id, &Cancellation::new())
    };
    assert_eq!(
        compact().unwrap(),
        crate::agent::CompactionOutcome::Compacted
    );
    let requests = server.requests("POST", "/compact");
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]["body"]["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("msg_"))
    );
    assert_eq!(server.messages(), messages);
    let delivered: Option<String> = server
        .fixture
        .database()
        .query_row(
            "SELECT delivered FROM agent_continuity WHERE context_id=?1",
            [&first.context_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(delivered, None);

    let refused = compact().unwrap_err().to_string();
    assert!(refused.contains("FakeCompactionError"), "{refused}");
}

//! OpenCode protocol fixtures use the native shared JSON-RPC fake. No model or real credentials
//! are used. These protect provider selection, session continuity, source review and approvals.
use super::*;
use crate::Workbench;
use crate::agent::{AgentActionIntent, AgentAnswer, AgentRun, AgentRunStatus, ContextState};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn catalog() -> Value {
    json!({"sessionId":"oc-session", "configOptions":[{"id":"model","type":"select","currentValue":"anthropic/claude-sonnet-4-6",
        "options":[{"value":"anthropic/claude-sonnet-4-6","name":"Anthropic / Claude Sonnet"}]}]})
}

fn script(prompt: Value) -> Value {
    json!({"version":"1.19.3", "rules":[
        {"method":"initialize","steps":[{"respond":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}]},
        {"method":"session/new","steps":[{"respond":catalog()}]},
        {"method":"session/load","steps":[
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Old history must not be posted again."}}}}},
            {"respond":catalog()}]},
        {"method":"session/set_config_option","steps":[{"respond":{"configOptions":[{"id":"${/params/configId}","currentValue":"${/params/value}"}]}}]},
        {"method":"session/prompt","steps":prompt}
    ]})
}

fn with_efforts(mut script: Value) -> Value {
    script["rules"].as_array_mut().unwrap().insert(0, json!({
        "method":"session/set_config_option",
        "when":[{"pointer":"/params/configId","equals":"model"}],
        "steps":[{"respond":{"configOptions":[
            {"id":"model","currentValue":"${/params/value}"},
            {"id":"effort","type":"select","currentValue":"high","options":[
                {"value":"low","name":"Low"},{"value":"high","name":"High"},{"value":"default","name":"Default"}
            ]}
        ]}}]
    }));
    script
}

fn completed(text: &str) -> Value {
    json!([
        {"emit":{"method":"session/update","params":{"sessionId":"unrelated-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Wrong session."}}}}},
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}}},
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"usage_update","used":42,"size":1000,"cost":{"amount":0.01234,"currency":"USD"}}}}},
        {"respond":{"stopReason":"end_turn"}}
    ])
}

/// Owns a disposable store and copied fake executable; the app closes before its files go away.
struct OpenCode {
    app: Workbench,
    fixture: ProposalFixture,
    folder: PathBuf,
    requests: PathBuf,
    executable: PathBuf,
}

impl OpenCode {
    fn new(mut script: Value) -> Self {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let folder = std::env::temp_dir().join(format!("peer-opencode-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let requests = folder.join("requests.jsonl");
        std::fs::write(&requests, b"").unwrap();
        script["requests"] = json!(requests);
        let executable = fake_provider::install(&folder, "opencode", &script);
        app.save_provider_program(
            ProviderKind::OpenCode,
            ProviderProgram {
                enabled: true,
                executable_path: Some(executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        // Retain an older installation's persisted Default to exercise admission compatibility.
        app.save_default_model(&InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider: ProviderKind::OpenCode,
                model_id: "anthropic/claude-sonnet-4-6".into(),
            },
            reasoning_effort: "default".into(),
        })
        .unwrap();
        Self {
            app,
            fixture,
            folder,
            requests,
            executable,
        }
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

    fn frames(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.requests)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

impl Drop for OpenCode {
    fn drop(&mut self) {
        self.app.stop_all_agents().unwrap();
        assert!(
            self.app
                .wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
        std::fs::remove_dir_all(&self.folder).unwrap();
    }
}

#[test]
fn opencode_streams_attributes_usage_and_resumes_without_reposting_history() {
    let provider = OpenCode::new(script(completed("OpenCode answer.")));
    let first = provider.ask(AgentActionIntent::Answer);
    let first = provider.wait(&first.run_id, |run| !run.status.is_active());
    assert_eq!(first.status, AgentRunStatus::Completed, "{:?}", first.error);
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(messages.iter().any(
        |message| message.actor == "opencode:anthropic/claude-sonnet-4-6"
            && message.body == "OpenCode answer."
    ));
    let usage = provider
        .app
        .context_usage(&provider.fixture.conversation_id)
        .unwrap();
    let ContextState::Reported(observation) = usage.state else {
        panic!("usage not reported");
    };
    assert_eq!(observation.footprint_tokens, 42);
    assert_eq!(observation.session_cost.unwrap().amount, "0.01234");
    let draft = provider
        .app
        .start_reply_draft(
            &provider.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = provider
        .app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            "Continue the discussion.",
        )
        .unwrap();
    provider
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let second = provider.ask(AgentActionIntent::Answer);
    let second = provider.wait(&second.run_id, |run| !run.status.is_active());
    assert_eq!(
        second.status,
        AgentRunStatus::Completed,
        "{:?}",
        second.error
    );
    assert!(
        provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/load"
                && frame["params"]["sessionId"] == "oc-session")
    );
    assert!(
        !provider
            .app
            .list_messages(&provider.fixture.conversation_id, 0)
            .unwrap()
            .iter()
            .any(|m| m.body.contains("Old history") || m.body.contains("Wrong session"))
    );
}

#[test]
fn opencode_discovers_concrete_efforts_and_replaces_saved_default_on_resume() {
    let mut script = with_efforts(script(completed("Answer.")));
    let mut catalog = catalog();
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
    let provider = OpenCode::new(script);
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
    let frames = provider.frames();
    let efforts: Vec<_> = frames
        .iter()
        .filter(|frame| {
            frame["method"] == "session/set_config_option"
                && frame["params"]["configId"] == "effort"
        })
        .map(|frame| frame["params"]["value"].as_str().unwrap())
        .collect();
    assert_eq!(efforts, ["low", "high"]);
    assert!(frames.iter().any(|frame| frame["method"] == "session/load"));
}

#[test]
fn opencode_refuses_malformed_efforts_instead_of_substituting_default() {
    let provider = OpenCode::new(script(completed("Answer.")));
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

#[test]
fn opencode_refuses_unconfirmed_effort_before_sending_a_prompt() {
    let mut script = with_efforts(script(completed("Must not be sent.")));
    script["rules"].as_array_mut().unwrap().insert(
        0,
        json!({
            "method":"session/set_config_option",
            "when":[{"pointer":"/params/configId","equals":"effort"}],
            "steps":[{"respond":{"configOptions":[{"id":"effort","currentValue":"low"}]}}]
        }),
    );
    let provider = OpenCode::new(script);
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Failed);
    assert!(
        !provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/prompt")
    );
}

#[test]
fn opencode_retains_reported_thinking_separately_from_the_answer() {
    let mut prompt = completed("The answer.");
    let steps = prompt.as_array_mut().unwrap();
    for text in ["Inspect the source. ", "Check the result."]
        .into_iter()
        .rev()
    {
        steps.insert(0, json!({"emit":{"method":"session/update","params":{
            "sessionId":"oc-session","update":{"sessionUpdate":"agent_thought_chunk","messageId":"part-1","content":{"type":"text","text":text}}
        }}}));
    }
    let provider = OpenCode::new(script(prompt));
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let steps = provider.app.run_work_steps(&run.run_id).unwrap().unwrap();
    let thought = steps
        .iter()
        .find(|step| step.kind == crate::agent::work_steps::RunWorkStepKind::ReasoningSummary)
        .unwrap();
    assert_eq!(
        thought.detail.as_deref(),
        Some("Inspect the source. Check the result.")
    );
    assert!(thought.ended_at.is_none());
    let messages = provider
        .app
        .list_messages(&provider.fixture.conversation_id, 0)
        .unwrap();
    assert!(messages.iter().any(|message| message.body == "The answer."));
    assert!(
        !messages
            .iter()
            .any(|message| message.body.contains("Inspect the source"))
    );
}

#[test]
fn opencode_sends_explicit_selected_skill_instructions_and_captured_resource_paths() {
    let provider = OpenCode::new(script(completed("Skill request completed.")));
    let package = provider
        .fixture
        .root
        .join("spec/.agents/skills/open-code-test");
    std::fs::create_dir_all(package.join("references")).unwrap();
    std::fs::write(package.join("SKILL.md"), "---\nname: open-code-test\ndescription: Test selected instructions\n---\nFollow the selected rule and read references/rules.md.\n").unwrap();
    std::fs::write(package.join("references/rules.md"), "Selected reference").unwrap();
    let codex = fake_provider::install(
        &provider.folder,
        "skill-catalog",
        &json!({"rules":[
            {"method":"initialize","steps":[{"respond":{}}]},
        {"method":"skills/list","steps":[{"respond":{"data":[{"cwd":"${/params/cwds/0}","skills":[
                {"name":"open-code-test","description":"Test selected instructions","path":package.join("SKILL.md"),"scope":"repo","enabled":true}
            ],"errors":[]}]}}]}
        ]}),
    );
    provider
        .app
        .save_provider_program(
            ProviderKind::Codex,
            ProviderProgram {
                enabled: true,
                executable_path: Some(codex.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
    let owner =
        crate::conversations::DiscussionOwner::specification(&provider.fixture.specification_id);
    let catalog = provider
        .app
        .discover_skills(&owner, &Cancellation::new())
        .unwrap();
    let skill = catalog
        .skills
        .iter()
        .find(|skill| skill.name == "open-code-test")
        .unwrap();
    let draft = provider
        .app
        .start_reply_draft(
            &provider.fixture.conversation_id,
            &uuid::Uuid::new_v4().to_string(),
        )
        .unwrap();
    let draft = provider
        .app
        .save_draft(
            &draft.id,
            draft.revision,
            &draft.title,
            &format!("Use {} for this request.", skill.mention),
        )
        .unwrap();
    provider
        .app
        .submit_message(&draft.id, draft.revision, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let run = provider.ask(AgentActionIntent::Answer);
    let run = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(run.status, AgentRunStatus::Completed, "{:?}", run.error);
    let frames = provider.frames();
    let prompt = frames
        .iter()
        .find(|frame| frame["method"] == "session/prompt")
        .unwrap()["params"]["prompt"][0]["text"]
        .as_str()
        .unwrap();
    assert!(prompt.contains("Follow the selected rule and read references/rules.md."));
    let selected = prompt
        .split_once("Commands still require approval.\n")
        .unwrap()
        .1;
    let selected: Value = serde_json::Deserializer::from_str(selected)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    let captured = PathBuf::from(selected[0]["package_directory"].as_str().unwrap());
    assert_ne!(captured, package);
    assert_eq!(
        std::fs::read_to_string(captured.join("references/rules.md")).unwrap(),
        "Selected reference"
    );
}

/// Composer admission must work when OpenCode is the only enabled provider, including Home.
#[test]
fn opencode_only_provider_can_send_from_composer() {
    let provider = OpenCode::new(script(completed("Answer.")));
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
    let provider = OpenCode::new(script(completed("Answer.")));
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
fn opencode_waits_for_command_approval_and_only_allows_once() {
    for label in ["Allow", "Deny"] {
        let marker =
            std::env::temp_dir().join(format!("peer-opencode-approved-{}", uuid::Uuid::new_v4()));
        let mut script = script(json!([
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Command considered."}}}}},
            {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":"shell","kind":"execute","status":"in_progress","title":"git status","rawInput":{"command":"git status","cwd":"/workspace"}}}}},
            {"emit":{"id":"foreign","method":"session/request_permission","params":{"sessionId":"other-session", "toolCall":{"toolCallId":"shell","kind":"edit"}}}},
            {"emit":{"id":"directory","method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":"shell","kind":"other","locations":[{"path":"${cwd}"}],"rawInput":{"directories":["${cwd}"]}},"options":[{"optionId":"directory-once","kind":"allow_once"},{"optionId":"directory-always","kind":"allow_always"}]}}}
        ]));
        script["rules"].as_array_mut().unwrap().extend([
            json!({"reply":true,"id":"foreign","when":[{"pointer":"/result/outcome/outcome","equals":"cancelled"}],"steps":[]}),
            json!({"reply":true,"id":"directory","when":[{"pointer":"/result/outcome/optionId","equals":"directory-once"}],"steps":[
                {"emit":{"id":"permission","method":"session/request_permission","params":{"sessionId":"oc-session", "toolCall":{"toolCallId":"shell","kind":"execute","rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"},{"optionId":"always","kind":"allow_always"},{"optionId":"reject","kind":"reject_once"}]}}}
            ]}),
            json!({"reply":true,"id":"permission","when":[{"pointer":"/result/outcome/optionId","equals":"once"}],"steps":[{"touch":marker},{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]}),
            json!({"reply":true,"id":"permission","steps":[{"emit":{"id":5,"result":{"stopReason":"end_turn"}}}]})
        ]);
        let provider = OpenCode::new(script);
        let run = provider.ask(AgentActionIntent::Answer);
        let waiting = provider.wait(&run.run_id, |run| {
            run.status == AgentRunStatus::WaitingForAnswers
        });
        assert!(!marker.exists(), "no command before consent");
        let request = waiting.question_request.unwrap();
        assert!(
            request
                .approval
                .unwrap()
                .reason
                .unwrap()
                .contains("without an OS sandbox")
        );
        let draft = provider
            .app
            .save_agent_question_draft(
                &run.run_id,
                &request.request_id,
                0,
                vec![AgentAnswer {
                    question_id: "approval".into(),
                    answers: vec![label.into()],
                }],
            )
            .unwrap();
        provider
            .app
            .answer_agent_questions(&run.run_id, &request.request_id, draft.revision)
            .unwrap();
        let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
        assert_eq!(
            finished.status,
            AgentRunStatus::Completed,
            "{:?}",
            finished.error
        );
        assert_eq!(marker.exists(), label == "Allow");
        let reply = provider
            .frames()
            .into_iter()
            .find(|frame| frame["id"] == "permission" && frame.get("result").is_some())
            .unwrap();
        assert_eq!(
            reply["result"]["outcome"]["optionId"],
            if label == "Allow" { "once" } else { "reject" }
        );
        if marker.exists() {
            std::fs::remove_file(marker).unwrap();
        }
    }
}

#[test]
fn opencode_permissions_use_correlated_tool_paths_and_reject_canonical_edits() {
    let canonical =
        std::env::temp_dir().join(format!("peer-canonical-{}.md", uuid::Uuid::new_v4()));
    std::fs::write(&canonical, "Canonical source").unwrap();
    let mut prompt = completed("Permissions checked.")
        .as_array()
        .unwrap()
        .clone();
    let mut checks = Vec::new();
    for (id, kind, path) in [
        ("read", "read", "${cwd}/README.md".to_owned()),
        ("write", "edit", canonical.to_string_lossy().into_owned()),
    ] {
        checks.extend([
            json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"tool_call","toolCallId":id,"kind":kind,"status":"in_progress","title":"file tool","locations":[{"path":path}],"rawInput":{}}}}}),
            json!({"emit":{"id":id,"method":"session/request_permission","params":{"sessionId":"oc-session","toolCall":{"toolCallId":id,"kind":kind,"locations":[],"rawInput":{}},"options":[{"optionId":"once","kind":"allow_once"}]}}}),
            json!({"read":true}),
        ]);
    }
    checks.append(&mut prompt);
    let provider = OpenCode::new(script(json!(checks)));
    let run = provider.ask(AgentActionIntent::Answer);
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    let frames = provider.frames();
    let read = frames
        .iter()
        .find(|frame| frame["id"] == "read" && frame.get("result").is_some())
        .unwrap();
    assert_eq!(read["result"]["outcome"]["optionId"], "once");
    let write = frames
        .iter()
        .find(|frame| frame["id"] == "write" && frame.get("result").is_some())
        .unwrap();
    assert_eq!(write["result"]["outcome"]["outcome"], "cancelled");
    assert_eq!(
        std::fs::read_to_string(&canonical).unwrap(),
        "Canonical source"
    );
    std::fs::remove_file(canonical).unwrap();
}

#[test]
fn opencode_stop_cancels_and_incomplete_prompt_cannot_resume() {
    let provider = OpenCode::new(script(json!([{"stall":true}])));
    let run = provider.ask(AgentActionIntent::Answer);
    provider.wait(&run.run_id, |run| {
        run.status == AgentRunStatus::Running
            && provider
                .frames()
                .iter()
                .any(|frame| frame["method"] == "session/prompt")
    });
    provider.app.stop_agent(&run.run_id).unwrap();
    let stopped = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(stopped.status, AgentRunStatus::Stopped);
    assert!(
        provider
            .frames()
            .iter()
            .any(|frame| frame["method"] == "session/prompt")
    );
    // The uncertain prompt remains fenced; another request must explicitly replace its context.
    let next = provider.ask(AgentActionIntent::Answer);
    let next = provider.wait(&next.run_id, |run| !run.status.is_active());
    assert!(next.context_refused, "{:?}", next.error);
}

#[test]
fn opencode_edits_become_proposals_and_leave_canonical_source_unchanged() {
    let mut prompt = completed("Changed the workspace for review.");
    prompt.as_array_mut().unwrap().insert(
        0,
        json!({"write":{"path":"${cwd}/README.md","contents":"# Proposed\nReview me.\n"}}),
    );
    let provider = OpenCode::new(script(prompt));
    let before = std::fs::read(provider.fixture.root.join("spec/README.md")).unwrap();
    let run = provider.ask(AgentActionIntent::RequestEdit);
    let finished = provider.wait(&run.run_id, |run| !run.status.is_active());
    assert_eq!(
        finished.status,
        AgentRunStatus::Completed,
        "{:?}",
        finished.error
    );
    assert_eq!(
        std::fs::read(provider.fixture.root.join("spec/README.md")).unwrap(),
        before
    );
    assert!(
        provider
            .app
            .agent_run_proposal(&run.run_id)
            .unwrap()
            .is_some()
    );
}

#[test]
fn opencode_discovery_rejects_malformed_catalogs_and_unsupported_versions() {
    assert!(protocol::model_options(&json!({})).is_err());
    let mut duplicate = catalog();
    duplicate["configOptions"][0]["options"]
        .as_array_mut()
        .unwrap()
        .push(json!({"value":"anthropic/claude-sonnet-4-6","name":"Duplicate"}));
    assert!(protocol::model_options(&duplicate).is_err());
    let provider = OpenCode::new(script(completed("Answer")));
    for version in ["1.18.0", "2.0.18"] {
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
    let mut client =
        protocol::Client::start(&executable, &directory, &directory, &cancellation).unwrap();
    let session = client.new_session(&directory, &cancellation).unwrap();
    let models = client.models(&session, &cancellation).unwrap();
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
        if decision == "Allow" {
            assert_eq!(
                finished.status,
                AgentRunStatus::Completed,
                "{:?}",
                finished.error
            );
        } else {
            // OpenCode 1.19.3 ends a rejected command with end_turn and no answer.
            // Preserve the core's empty-reply failure instead of inventing provider text.
            assert_eq!(finished.status, AgentRunStatus::Failed);
            assert!(
                finished
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("reply had no text")),
                "{:?}",
                finished.error
            );
        }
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

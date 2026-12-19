//! A scripted ACP agent for tests: the native shared JSON-RPC fake (`fake-codex`) installed as
//! the OpenCode program, the only provider that speaks ACP today. No model or real credentials
//! are used.
use crate::Workbench;
use crate::agent::{AgentActionIntent, AgentRun, ProviderKind, ProviderProgram};
use crate::preferences::InlineChatDefaults;
use crate::review::test_support::ProposalFixture;
use crate::test_support::fake_provider;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The session the scripted agent opens; its configuration lists one Anthropic model.
pub(in crate::agent) fn catalog() -> Value {
    json!({"sessionId":"oc-session", "configOptions":[{"id":"model","type":"select","currentValue":"anthropic/claude-sonnet-4-6",
        "options":[{"value":"anthropic/claude-sonnet-4-6","name":"Anthropic / Claude Sonnet"}]}]})
}

/// A version 1.19.3 agent that opens, loads (replaying history) and configures sessions, and
/// answers `session/prompt` with `prompt`'s steps.
pub(in crate::agent) fn script(prompt: Value) -> Value {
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

/// `script` whose model selector reports Low, High and the no-override Default levels.
pub(in crate::agent) fn with_efforts(mut script: Value) -> Value {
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

/// A prompt that streams `text` (plus a chunk of an unrelated session), reports usage and ends.
pub(in crate::agent) fn completed(text: &str) -> Value {
    json!([
        {"emit":{"method":"session/update","params":{"sessionId":"unrelated-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Wrong session."}}}}},
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}}},
        {"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"usage_update","used":42,"size":1000,"cost":{"amount":0.01234,"currency":"USD"}}}}},
        {"respond":{"stopReason":"end_turn"}}
    ])
}

/// An agent message chunk of the scripted session.
pub(in crate::agent) fn chunk(text: &str) -> Value {
    json!({"emit":{"method":"session/update","params":{"sessionId":"oc-session","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}}})
}

/// Owns a disposable store and copied fake executable; the app closes before its files go away.
pub(in crate::agent) struct FakeAgent {
    pub app: Workbench,
    pub fixture: ProposalFixture,
    pub folder: PathBuf,
    pub requests: PathBuf,
    pub executable: PathBuf,
}

impl FakeAgent {
    pub fn new(script: Value) -> Self {
        Self::for_provider(
            ProviderKind::OpenCode,
            "anthropic/claude-sonnet-4-6",
            script,
        )
    }

    pub fn for_provider(provider: ProviderKind, model: &str, mut script: Value) -> Self {
        let fixture = ProposalFixture::new();
        let app = fixture.app();
        let folder =
            std::env::temp_dir().join(format!("peer-{}-{}", provider.id(), uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let requests = folder.join("requests.jsonl");
        std::fs::write(&requests, b"").unwrap();
        script["requests"] = json!(requests);
        let executable = fake_provider::install(&folder, provider.id(), &script);
        // Seed saved settings directly so fixtures can also represent retired providers.
        crate::agent::persistence::save_program(
            &app.writer().unwrap().store,
            provider,
            &ProviderProgram {
                enabled: true,
                executable_path: Some(executable.to_string_lossy().into_owned()),
            },
        )
        .unwrap();
        // Retain an older installation's persisted Default to exercise admission compatibility.
        app.save_default_model(&InlineChatDefaults {
            model: crate::agent::ModelRef {
                provider,
                model_id: model.into(),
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

    pub fn ask(&self, intent: AgentActionIntent) -> AgentRun {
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

    pub fn wait(&self, id: &str, ready: impl Fn(&AgentRun) -> bool) -> AgentRun {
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

    /// Every line the agent received, in order.
    pub fn frames(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.requests)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

impl Drop for FakeAgent {
    fn drop(&mut self) {
        self.app.stop_all_agents().unwrap();
        assert!(
            self.app
                .wait_for_agents_to_stop(Duration::from_secs(10))
                .unwrap()
        );
        // An idle workspace can still own the fake executable after its worker exits.
        self.app.core.opencode_processes().close();
        std::fs::remove_dir_all(&self.folder).unwrap();
    }
}

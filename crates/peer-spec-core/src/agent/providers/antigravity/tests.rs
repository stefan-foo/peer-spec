//! Provider-native account/selector responses, grant boundaries and conversation continuity.
use super::*;
use crate::agent::{
    AgentRunStatus,
    providers::acp::fixture::{self, FakeAgent},
};
use crate::test_support::fake_provider;
use serde_json::Value;

const MODEL: &str = "gemini-test";

/// A developer's active key must never reach a scripted provider. Re-execute just this test
/// with the key absent, as the repository's process-isolated environment tests do. Changing
/// the shared test process environment would race independently running cases.
fn run_in_clean_account(case: &str) -> bool {
    if std::env::var_os("GEMINI_API_KEY").is_none() {
        return false;
    }
    let module = module_path!().split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{case}"), "--test-threads=1"])
        .env_remove("GEMINI_API_KEY")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

fn fake_script(model: &str, prompt: Value) -> Value {
    let mut script = fixture::script(prompt);
    // A version subprocess is deliberately unusable; the serving ACP process identifies itself.
    script["version"] = json!("unused");
    let rules = script["rules"].as_array_mut().unwrap();
    let initialized = rules
        .iter_mut()
        .find(|r| r["method"] == "initialize")
        .unwrap();
    initialized["steps"][0]["respond"]["agentInfo"] =
        json!({"name":"Antigravity ACP Server","version":"1.5.14"});
    let session = rules
        .iter_mut()
        .find(|rule| rule["method"] == "session/new")
        .unwrap();
    session["steps"][0]["respond"]["configOptions"] = json!([{
        "id":"model","type":"select","currentValue": model,
        "options":[{"group":"google","name":"Google","options":[{"value":model,"name":"Account model"}]}]
    }]);
    rules.insert(0, json!({
        "method":"session/set_config_option","when":[{"pointer":"/params/configId","equals":"model"}],
        "steps":[{"respond":{"configOptions":[
            {"id":"model","currentValue": "${/params/value}"},
            {"id":"thinking_level","category":"thought_level","type":"select","currentValue":"medium",
             "options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"}]}
        ]}}]
    }));
    script
}

#[test]
fn antigravity_discovers_current_account_models_without_a_prompt_and_handles_signed_out() {
    if run_in_clean_account(
        "antigravity_discovers_current_account_models_without_a_prompt_and_handles_signed_out",
    ) {
        return;
    }
    let script = fake_script(MODEL, fixture::completed("Answer."));
    let fake = FakeAgent::for_provider(PROVIDER, MODEL, script.clone());
    let check = || {
        discover(
            &fake.app.core,
            &fake.app.provider_program(PROVIDER).unwrap(),
            &fake.folder,
            &Cancellation::new(),
        )
        .unwrap()
    };
    let (status, models) = check();
    assert_eq!(status.state, InstallState::Ready);
    assert_eq!(status.version.as_deref(), Some("1.5.14"));
    assert_eq!(models[0].id, MODEL);
    assert_eq!(models[0].default_reasoning_effort, "medium");
    assert_eq!(models[0].reasoning_efforts, ["low", "medium"]);
    let mut changed = fake_script("new-model", fixture::completed("Answer."));
    changed["requests"] = json!(fake.requests);
    fake_provider::write_script(&fake.executable, &changed);
    assert_eq!(
        check()
            .1
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        ["new-model"]
    );
    changed["rules"].as_array_mut().unwrap().insert(0,json!({
        "method":"session/new","steps":[{"emit":{"id":"${/id}","error":{"code":-32000,"message":"private detail"}}}]
    }));
    fake_provider::write_script(&fake.executable, &changed);
    let (status, models) = check();
    assert_eq!(status.state, InstallState::NotSignedIn);
    assert!(models.is_empty());
    assert!(
        fake.frames()
            .iter()
            .all(|f| f["method"] != "session/prompt" && f["method"] != "authenticate")
    );
    let opens = fake
        .frames()
        .iter()
        .filter(|f| f["method"] == "session/new")
        .count();
    let initialized = changed["rules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["method"] == "initialize")
        .unwrap();
    initialized["steps"][0]["respond"]["agentInfo"]["version"] = json!("1.5.13");
    fake_provider::write_script(&fake.executable, &changed);
    assert_eq!(
        check().0.state,
        InstallState::TooOld {
            minimum: "1.5.14".into()
        }
    );
    assert_eq!(
        fake.frames()
            .iter()
            .filter(|f| f["method"] == "session/new")
            .count(),
        opens
    );
}

#[test]
fn antigravity_answers_without_tools_resumes_and_replaces_a_missing_session_once() {
    if run_in_clean_account(
        "antigravity_answers_without_tools_resumes_and_replaces_a_missing_session_once",
    ) {
        return;
    }
    let mut steps = fixture::completed("Here is the answer.");
    steps.as_array_mut().unwrap().insert(0,json!({
        "emit":{"id":"tool","method":"session/request_permission","params":{"sessionId":"oc-session",
            "options":[{"optionId":"allow","kind":"allow_once"}],
            "toolCall":{"toolCallId":"read","kind":"read","locations":[{"path":"unneeded"}]}}}
    }));
    let script = fake_script(MODEL, steps);
    let fake = FakeAgent::for_provider(PROVIDER, MODEL, script.clone());
    let ask = || {
        let run = fake.ask(AgentActionIntent::Answer);
        let finished = fake.wait(&run.run_id, |run| !run.status.is_active());
        assert_eq!(
            finished.status,
            AgentRunStatus::Completed,
            "{:?}",
            finished.error
        );
    };
    ask();
    ask();
    let boundary: String = fake
        .app
        .core
        .reads()
        .unwrap()
        .query_row(
            "SELECT boundary FROM agent_continuity WHERE provider='antigravity'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let boundary: Value = serde_json::from_str(&boundary).unwrap();
    for excluded in [
        "project_write_directory",
        "repository_root",
        "denied_reads",
        "full_access",
        "native_execution",
    ] {
        assert!(boundary.get(excluded).is_none(), "{excluded}");
    }
    assert_eq!(boundary["answer_only"], true);
    assert_eq!(boundary["mcp_servers"], json!([]));
    let frames = fake.frames();
    assert!(frames.iter().any(|f| f["method"] == "session/load"));
    assert!(
        frames
            .iter()
            .any(|f| f["id"] == "tool" && f["result"]["outcome"]["outcome"] == "cancelled")
    );
    assert!(
        frames
            .iter()
            .filter(|f| f["method"] == "session/new" || f["method"] == "session/load")
            .all(|f| f["params"]["mcpServers"] == json!([])
                && Path::new(f["params"]["cwd"].as_str().unwrap()).ends_with("workspace")
                && !Path::new(f["params"]["cwd"].as_str().unwrap())
                    .starts_with(fake.fixture.root.join("spec")))
    );
    let prompt_count = frames
        .iter()
        .filter(|f| f["method"] == "session/prompt")
        .count();
    assert_eq!(prompt_count, 2);
    let mut stale = script;
    stale["requests"] = json!(fake.requests);
    stale["rules"].as_array_mut().unwrap().insert(0,json!({
        "method":"session/load","steps":[{"emit":{"id":"${/id}","error":{"code":-32002,"message":"not found"}}}]
    }));
    fake_provider::write_script(&fake.executable, &stale);
    ask();
    assert_eq!(
        fake.frames()
            .iter()
            .filter(|f| f["method"] == "session/prompt")
            .count(),
        3
    );
}

#[test]
fn antigravity_private_launch_denies_native_tools_and_reclaims_temp() {
    if run_in_clean_account("antigravity_private_launch_denies_native_tools_and_reclaims_temp") {
        return;
    }
    let parent = std::env::temp_dir().join(format!("peer-agy-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&parent).unwrap();
    let profile = Profile::prepare(&parent, &parent).unwrap();
    let scratch = profile.scratch.0.clone();
    let settings: Value = serde_json::from_slice(
        &fs::read(profile.gemini.join("antigravity-cli/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["toolPermission"], "strict");
    assert_eq!(settings["allowNonWorkspaceAccess"], false);
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    for operation in [
        "command",
        "unsandboxed",
        "read_file",
        "write_file",
        "read_url",
        "execute_url",
        "mcp",
    ] {
        assert!(deny.contains(&json!(format!("{operation}(*)"))));
    }
    let command = profile.command(Path::new("agy"));
    assert!(
        !command
            .get_args()
            .any(|arg| arg == "--dangerously-skip-permissions" || arg == "--add-dir")
    );
    assert!(
        command
            .get_args()
            .any(|arg| arg == "--include-default-customizations=false")
    );
    assert!(scratch.is_dir());
    fs::write(profile.workspace.join("unexpected"), "").unwrap();
    assert!(Profile::prepare(&parent, &parent).is_err());
    drop(profile);
    assert!(!scratch.exists());
    fs::remove_dir_all(&parent).unwrap();
}

/// Select the noninteractive API-key method by its advertised ID. Only the program's
/// environment carries the synthetic fixture key; no RPC frame or run record contains it.
#[test]
fn antigravity_selects_only_an_advertised_noninteractive_key_method() {
    if run_in_clean_account("antigravity_selects_only_an_advertised_noninteractive_key_method") {
        return;
    }
    let mut script = fake_script(MODEL, fixture::completed("Unused"));
    let initialize = script["rules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["method"] == "initialize")
        .unwrap();
    initialize["steps"][0]["respond"]["authMethods"] =
        json!([{"id":"gemini-api-key","name":"Gemini API key"}]);
    let fake = FakeAgent::for_provider(PROVIDER, MODEL, script.clone());
    let profile = Profile::prepare(fake.app.core.directory(), &fake.folder).unwrap();
    let connect = || {
        let mut command = profile.command(&fake.executable);
        command.env("GEMINI_API_KEY", "synthetic-unit-fixture");
        let (mut client, initialized) = Client::start(
            PROVIDER,
            command,
            &profile.workspace,
            &profile.scratch.0,
            &Cancellation::new(),
        )?;
        authenticate(
            &mut client,
            &initialized,
            Some("gemini-api-key"),
            &Cancellation::new(),
        )
    };
    connect().unwrap();
    let frames = fake.frames();
    let auth = frames
        .iter()
        .find(|r| r["method"] == "authenticate")
        .unwrap();
    assert_eq!(auth["params"], json!({"methodId":"gemini-api-key"}));
    assert!(
        !frames
            .iter()
            .any(|r| r.to_string().contains("synthetic-unit-fixture"))
    );
    let initialize = script["rules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["method"] == "initialize")
        .unwrap();
    initialize["steps"][0]["respond"]["authMethods"] =
        json!([{"id":"oauth-personal","name":"Google"}]);
    script["requests"] = json!(fake.requests);
    fake_provider::write_script(&fake.executable, &script);
    assert!(connect().is_err());
    assert_eq!(
        fake.frames()
            .iter()
            .filter(|r| r["method"] == "authenticate")
            .count(),
        1
    );
}

//! SCN-210: discovery and compatibility checks run once while the executable and configuration
//! are unchanged, and discovery uses the turn's integration switches. A disposable JSONL provider
//! records every process start and request; no model service is contacted.
use super::*;

const PROVIDER: &str = r#"#!/usr/bin/python3
import json, os, sys
log = LOG
with open(log, 'a') as f:
    f.write('spawn ' + ' '.join(sys.argv[1:]) + '\n')
if len(sys.argv) > 2 and sys.argv[2] == 'generate-json-schema':
    out = os.path.join(sys.argv[sys.argv.index('--out') + 1], 'v2')
    os.makedirs(out)
    schema = {'properties': {'additionalContext': {'additionalProperties': {'$ref': '#/definitions/AdditionalContextEntry'}}},
        'definitions': {'AdditionalContextEntry': {'properties': {'value': {'type': 'string'}, 'kind': {'$ref': '#/definitions/AdditionalContextKind'}}},
            'AdditionalContextKind': {'enum': ['untrusted', 'application']}}}
    with open(os.path.join(out, 'TurnStartParams.json'), 'w') as f:
        json.dump(schema, f)
    sys.exit(0)
for line in sys.stdin:
    request = json.loads(line)
    if 'id' not in request:
        continue
    with open(log, 'a') as f:
        f.write('request ' + request['method'] + '\n')
    result = {}
    if request['method'] == 'model/list':
        result = {'data': [{'model': 'fixture', 'displayName': 'Fixture', 'description': '',
            'supportedReasoningEfforts': [{'reasoningEffort': 'high'}], 'defaultReasoningEffort': 'high', 'hidden': False}],
            'nextCursor': None}
    elif request['method'] == 'command/exec':
        root = request['params']['command'][5]
        with open(os.path.join(root, 'scratch', 'result'), 'w') as f:
            f.write('sentinel')
        result = {'exitCode': 0, 'stdout': 'PEER_POLICY_PASS\n'}
    print(json.dumps({'id': request['id'], 'result': result}), flush=True)
"#;

struct Fixture {
    root: std::path::PathBuf,
    executable: std::path::PathBuf,
    log: std::path::PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("peer-provider-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("work/scratch")).unwrap();
        let root = crate::platform::canonicalize(&root).unwrap();
        let executable = root.join("provider");
        let log = root.join("calls");
        let fixture = Self {
            root,
            executable,
            log,
        };
        fixture.write_provider("");
        fixture
    }
    /// Writes the provider; `marker` changes its bytes (a replaced executable).
    fn write_provider(&self, marker: &str) {
        let script = PROVIDER.replace("LOG", &serde_json::to_string(&self.log).unwrap())
            + &format!("# {marker}\n");
        std::fs::write(&self.executable, script).unwrap();
        crate::platform::fixtures::make_executable(&self.executable);
    }
    fn configuration(&self) -> AgentConfiguration {
        AgentConfiguration {
            executable_path: self.executable.to_string_lossy().into_owned(),
            model: "fixture".into(),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: false,
            debug_diagnostics: false,
        }
    }
    fn calls(&self, prefix: &str) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.starts_with(prefix))
            .map(str::to_owned)
            .collect()
    }
    fn cwd(&self) -> std::path::PathBuf {
        self.root.join("work")
    }
    fn scratch(&self) -> std::path::PathBuf {
        self.root.join("work/scratch")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[cfg_attr(not(unix), ignore = "provider profile is macOS-only (T1.23)")]
#[test]
fn discovery_runs_once_for_consecutive_turns_with_the_turn_integration_switches() {
    let fixture = Fixture::new();
    let cache = ProviderCache::default();
    let stop = StopCheckpoint::from(&crate::Cancellation::new());
    let configuration = fixture.configuration();
    for _turn in 0..2 {
        let models = cache
            .discovery(&configuration, &fixture.cwd(), &fixture.scratch(), &stop)
            .unwrap();
        assert_eq!(models.len(), 1);
    }
    assert_eq!(fixture.calls("request model/list").len(), 1);
    let spawns = fixture.calls("spawn app-server --stdio");
    assert_eq!(spawns.len(), 1);
    assert!(spawns[0].contains("mcp_servers={}"), "{}", spawns[0]);
    assert!(
        spawns[0].contains("features.plugins=false"),
        "{}",
        spawns[0]
    );
    assert!(
        spawns[0].contains("orchestrator.skills.enabled=false"),
        "{}",
        spawns[0]
    );
    assert!(
        cache
            .advertised_models(&configuration, &fixture.cwd())
            .is_some(),
        "admission validates against the cached list without starting a process"
    );

    // The composer asks for the executable and configuration only, whichever directory discovered.
    assert!(cache.known_models(&configuration).is_some());
    assert!(
        cache
            .advertised_models(&configuration, &fixture.root.join("elsewhere"))
            .is_none(),
        "a turn's admission still keys by working directory"
    );

    // A changed integration switch is a different configuration.
    let mut with_skills = configuration.clone();
    with_skills.skills_enabled = true;
    cache
        .discovery(&with_skills, &fixture.cwd(), &fixture.scratch(), &stop)
        .unwrap();
    assert_eq!(fixture.calls("request model/list").len(), 2);

    // Model and effort are not part of the key.
    let mut other_model = configuration.clone();
    other_model.reasoning_effort = "low".into();
    cache
        .discovery(&other_model, &fixture.cwd(), &fixture.scratch(), &stop)
        .unwrap();
    assert_eq!(fixture.calls("request model/list").len(), 2);

    // A replaced executable is discovered again.
    fixture.write_provider("replaced");
    cache
        .discovery(&configuration, &fixture.cwd(), &fixture.scratch(), &stop)
        .unwrap();
    assert_eq!(fixture.calls("request model/list").len(), 3);
}

#[cfg_attr(not(unix), ignore = "needs the portable fake provider (T1.18)")]
#[test]
fn compatibility_checks_run_once_while_executable_and_configuration_are_unchanged() {
    let fixture = Fixture::new();
    let cache = ProviderCache::default();
    let stop = StopCheckpoint::from(&crate::Cancellation::new());
    let configuration = fixture.configuration();
    for _turn in 0..2 {
        cache
            .protocol(
                &configuration,
                ProtocolContract::Context,
                &fixture.scratch(),
                &stop,
            )
            .unwrap();
        cache
            .runtime(&configuration, &fixture.scratch(), &stop)
            .unwrap();
    }
    assert_eq!(
        fixture.calls("spawn app-server generate-json-schema").len(),
        1
    );
    assert_eq!(fixture.calls("request command/exec").len(), 1);
}

//! SCN-210: discovery and compatibility checks run once while the executable and configuration
//! are unchanged, and discovery uses the turn's integration switches. A disposable JSONL provider
//! records every process start and request; no model service is contacted.
use super::*;
use crate::test_support::fake_provider;
use std::path::Path;

/// The passing probe reports of policy versions 1 and 2 on this host, and the number of
/// `command/exec` arguments of version 1's probe (version 2 has more).
fn passing_reports() -> (String, String, usize) {
    let parent = std::env::temp_dir().join(format!("peer-cache-plan-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&parent).unwrap();
    let fixture = crate::agent::probe::ProbeFixture::create(&parent).unwrap();
    let plan = |policy: &ContainmentPolicy| {
        fixture.plan(
            policy,
            crate::platform::HOST_OS,
            crate::agent::probe::inherited_environment(),
        )
    };
    let initial = plan(&ContainmentPolicy::Initial);
    let current = plan(&ContainmentPolicy::current(&parent).unwrap());
    let reports = (
        initial.report(None),
        current.report(None),
        1 + initial.arguments().len(),
    );
    fixture.remove().unwrap();
    std::fs::remove_dir_all(parent).unwrap();
    reports
}

/// Records each start and request in `log`; answers `model/list` with one model, generates a
/// minimal `TurnStartParams` schema, reports Codex's elevated Windows sandbox and passes the
/// enforcement probe of either policy version by writing its scratch file.
fn provider_script(log: &Path) -> serde_json::Value {
    let (initial, current, initial_command) = passing_reports();
    let scratch_write = serde_json::json!({"write": {"path": "${/params/command/2}", "contents": "peer-spec-probe"}});
    serde_json::json!({
        "log": log,
        "schema": {
            "files": {"TurnStartParams.json": {
                "properties": {"additionalContext": {"additionalProperties": {"$ref": "#/definitions/AdditionalContextEntry"}}},
                "definitions": {
                    "AdditionalContextEntry": {"properties": {"value": {"type": "string"}, "kind": {"$ref": "#/definitions/AdditionalContextKind"}}},
                    "AdditionalContextKind": {"enum": ["untrusted", "application"]}
                }
            }},
            "exit": 0
        },
        "rules": [
            {"method": "model/list", "steps": [{"respond": {
                "data": [{"model": "fixture", "displayName": "Fixture", "description": "",
                    "supportedReasoningEfforts": [{"reasoningEffort": "high"}],
                    "defaultReasoningEffort": "high", "hidden": false}],
                "nextCursor": null
            }}]},
            {"method": "config/read", "steps": [
                {"respond": {"config": {"windows": {"sandbox": "elevated"}}}}
            ]},
            {"method": "command/exec",
                "when": [{"pointer": format!("/params/command/{initial_command}"), "absent": true}],
                "steps": [scratch_write, {"respond": {"exitCode": 0, "stdout": initial}}]},
            {"method": "command/exec",
                "steps": [scratch_write, {"respond": {"exitCode": 0, "stdout": current}}]}
        ]
    })
}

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
        let executable = root.join(format!("provider{}", std::env::consts::EXE_SUFFIX));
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
        let installed = fake_provider::install(&self.root, "provider", &provider_script(&self.log));
        assert_eq!(installed, self.executable);
        fake_provider::change_bytes(&self.executable, marker);
    }
    fn configuration(&self) -> AgentConfiguration {
        AgentConfiguration {
            executable_path: self.executable.to_string_lossy().into_owned(),
            model: crate::agent::ModelRef::codex("fixture"),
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

/// DR-07: the probe runs once while its key is unchanged, and again for a new policy version.
#[test]
fn compatibility_checks_run_once_and_a_policy_version_change_reruns_the_probe() {
    let fixture = Fixture::new();
    let cache = ProviderCache::default();
    let stop = StopCheckpoint::from(&crate::Cancellation::new());
    let configuration = fixture.configuration();
    let probe = fixture.executable.clone();
    let mut matrices = Vec::new();
    for _turn in 0..2 {
        cache
            .protocol(
                &configuration,
                ProtocolContract::Context,
                &fixture.scratch(),
                &stop,
            )
            .unwrap();
        matrices.push(
            cache
                .runtime(
                    &configuration,
                    &ContainmentPolicy::Initial,
                    &probe,
                    &fixture.scratch(),
                    &stop,
                )
                .unwrap(),
        );
    }
    assert_eq!(
        fixture.calls("spawn app-server generate-json-schema").len(),
        1
    );
    assert_eq!(fixture.calls("request command/exec").len(), 1);
    assert_eq!(matrices[0], matrices[1], "the cached matrix is returned");

    let current = ContainmentPolicy::current(&fixture.root).unwrap();
    for _turn in 0..2 {
        cache
            .runtime(&configuration, &current, &probe, &fixture.scratch(), &stop)
            .unwrap();
    }
    assert_eq!(
        fixture.calls("request command/exec").len(),
        2,
        "a new policy version reruns the probe once"
    );
}

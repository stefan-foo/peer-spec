//! SCN-210: discovery and compatibility checks run once while the executable and configuration
//! are unchanged, and discovery uses the turn's integration switches. A disposable JSONL provider
//! records every process start and request; no model service is contacted.
use super::*;
use crate::test_support::fake_provider;
use std::path::Path;

/// The passing probe report on this host.
fn passing_report() -> String {
    let parent = std::env::temp_dir().join(format!("peer-cache-plan-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&parent).unwrap();
    let fixture = crate::agent::probe::ProbeFixture::create(&parent).unwrap();
    let report = fixture.plan(crate::platform::HOST_OS).report(None);
    fixture.remove().unwrap();
    std::fs::remove_dir_all(parent).unwrap();
    report
}

/// Records each start and request in `log`; answers `model/list` with one model, generates a
/// minimal `TurnStartParams` schema, reports Codex's elevated Windows sandbox and passes the
/// enforcement probe by writing its scratch and workspace files.
fn provider_script(log: &Path) -> serde_json::Value {
    let write = |argument: usize| serde_json::json!({"write": {"path": format!("${{/params/command/{argument}}}"), "contents": "peer-spec-probe"}});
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
                "steps": [write(2), write(4), {"respond": {"exitCode": 0, "stdout": passing_report()}}]}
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
            .advertised_models(
                Path::new(&configuration.executable_path),
                &configuration.switches(),
                &fixture.cwd()
            )
            .is_some(),
        "admission validates against the cached list without starting a process"
    );

    // The composer asks for the executable and configuration only, whichever directory discovered.
    assert!(
        cache
            .known_models(
                Path::new(&configuration.executable_path),
                &configuration.switches()
            )
            .is_some()
    );
    assert!(
        cache
            .advertised_models(
                Path::new(&configuration.executable_path),
                &configuration.switches(),
                &fixture.root.join("elsewhere")
            )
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

/// Windows can refuse to start its sandbox user in the read-only fixture repository (267).
/// Retrying the exact check from its granted scratch folder must still run every property.
#[cfg(windows)]
#[test]
fn windows_probe_recovers_from_an_inaccessible_working_directory() {
    let fixture = Fixture::new();
    let mut script = provider_script(&fixture.log);
    script["rules"].as_array_mut().unwrap().insert(0, serde_json::json!({
        "method": "command/exec",
        "when": [{"pointer": "/params/cwd", "contains": "repository"}],
        "steps": [{"error": {"code": -32603, "message": "exec failed: windows sandbox: CreateProcessWithLogonW failed: 267"}}]
    }));
    fake_provider::write_script(&fixture.executable, &script);
    let policy = ContainmentPolicy::current(&fixture.root).unwrap();
    let verify = || {
        crate::agent::providers::codex::policy::verify_runtime(
            &fixture.executable,
            &fixture.executable,
            &fixture.scratch(),
            &fixture.configuration(),
            &policy,
            &StopCheckpoint::from(&crate::Cancellation::new()),
        )
    };
    assert!(!verify().unwrap().is_empty());
    assert_eq!(fixture.calls("request command/exec").len(), 2);
    script["rules"][0].as_object_mut().unwrap().remove("when");
    fake_provider::write_script(&fixture.executable, &script);
    assert!(
        verify()
            .unwrap_err()
            .to_string()
            .contains("Windows error 267")
    );
    assert_eq!(fixture.calls("request command/exec").len(), 4);
    assert!(fixture.calls("request turn/start").is_empty());
}

/// A denied read of a fixture that must be readable needs setup. A failed check is never
/// cached as a successful one, so a retry after setup runs it again.
#[cfg(windows)]
#[test]
fn a_refused_fixture_read_requires_setup_and_can_be_rechecked() {
    let fixture = Fixture::new();
    let mut script = provider_script(&fixture.log);
    let report = &mut script["rules"][2]["steps"][2]["respond"]["stdout"];
    *report = serde_json::Value::String(report.as_str().unwrap().replacen(
        "\n2\tsucceeded",
        "\n2\trefused",
        1,
    ));
    fake_provider::write_script(&fixture.executable, &script);
    let cache = ProviderCache::default();
    let configuration = fixture.configuration();
    let policy = ContainmentPolicy::current(&fixture.root).unwrap();
    let stop = StopCheckpoint::from(&crate::Cancellation::new());
    let verify = || {
        cache.runtime(
            &configuration,
            &policy,
            &fixture.executable,
            &fixture.scratch(),
            &stop,
        )
    };
    assert!(
        matches!(verify(), Err(WorkbenchError::ProviderSetupRequired(message))
        if message.contains("test repository") && message.contains("No agent turn was started"))
    );
    fake_provider::write_script(&fixture.executable, &provider_script(&fixture.log));
    assert!(!verify().unwrap().is_empty());
    assert_eq!(fixture.calls("request command/exec").len(), 6);
    assert!(fixture.calls("request turn/start").is_empty());
}

/// DR-07: the probe runs once while its key is unchanged, and again when the policy's rules
/// change.
#[test]
fn compatibility_checks_run_once_and_changed_policy_rules_rerun_the_probe() {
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
                ProtocolContract::default(),
                &fixture.scratch(),
                &stop,
            )
            .unwrap();
        matrices.push(
            cache
                .runtime(
                    &configuration,
                    &ContainmentPolicy::current(&fixture.root).unwrap(),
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

    let changed = ContainmentPolicy::current(&fixture.root)
        .unwrap()
        .with_denied_reads(&[fixture.root.join("secrets")]);
    for _turn in 0..2 {
        cache
            .runtime(&configuration, &changed, &probe, &fixture.scratch(), &stop)
            .unwrap();
    }
    assert_eq!(
        fixture.calls("request command/exec").len(),
        2,
        "changed policy rules rerun the probe once"
    );
}

/// Two runs have different scratch and cancellation handles. Only the
/// context-private scratch is part of the process launch.
#[test]
fn a_warm_codex_connection_rechecks_settings_and_replaces_changed_launches() {
    use crate::agent::providers::codex::{
        live::{Binding, LiveProcess},
        opening::{Discussion, SessionTarget, open_session},
        policy::{Approvals, Permissions},
    };
    let fixture = Fixture::new();
    let cache = ProviderCache::default();
    let configuration = fixture.configuration();
    let policy = ContainmentPolicy::current(&fixture.root).unwrap();
    let cwd = fixture.cwd();
    let stable = fixture.scratch();
    let capture = fixture.root.join("context");
    std::fs::create_dir(&capture).unwrap();
    let open = |idle, network, cancellation: &crate::Cancellation| {
        let scratch = fixture.root.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&scratch).unwrap();
        let target = SessionTarget {
            configuration: &configuration,
            working_directory: &cwd,
            repository_root: &cwd,
            capture: &capture,
            workspace: None,
            new_specification: None,
            project_directory: Some(&cwd),
            scratch: &scratch,
            contract: ProtocolContract::default(),
            policy: &policy,
            // The fake exercises connection ownership only. Sandbox probes
            // have separate coverage and are not installed beside lib tests.
            network,
            approvals: Approvals::Never,
            permissions: Permissions::FullAccess,
            mcp_servers: &[],
            subagents: true,
        };
        open_session(
            &cache,
            &target,
            &StopCheckpoint::from(cancellation),
            Some(Discussion {
                scratch: &stable,
                idle,
            }),
        )
        .unwrap()
    };
    let park = |mut session: crate::agent::providers::codex::opening::OpenedSession| {
        session.transport.park();
        Some(LiveProcess {
            transport: session.transport,
            launch: session.launch.unwrap(),
            binding: Binding {
                thread_id: "verified".into(),
                boundary: serde_json::json!({}),
            },
            integration_settings: session.integration_settings,
        })
    };
    let previous = crate::Cancellation::new();
    let first = open(None, false, &previous);
    assert!(first.attached.is_none());
    let spawns = || fixture.calls("spawn app-server --stdio").len();
    let reads = || fixture.calls("request config/read").len();
    let cold = (spawns(), reads());
    let idle = park(first);
    previous.cancel();
    let current = crate::Cancellation::new();
    let warm = open(idle, false, &current);
    assert!(warm.attached.is_some());
    assert_eq!((spawns(), reads()), (cold.0, cold.1 + 1));
    let changed = open(park(warm), true, &current);
    assert!(changed.attached.is_none());
    assert_eq!(spawns(), cold.0 + 1);
    std::fs::write(cwd.join("AGENTS.md"), "Changed instructions").unwrap();
    let changed = open(park(changed), true, &current);
    assert!(changed.attached.is_none());
    assert_eq!(spawns(), cold.0 + 2);
}

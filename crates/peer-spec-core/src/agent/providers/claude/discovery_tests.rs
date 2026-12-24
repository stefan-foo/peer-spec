//! SPEC-021 D7, REQ-140, SCN-408: parsing and mapping the `initialize` model list (fixtures from
//! the T5 probe's redacted transcripts, without account data), and discovery against
//! `fake-claude`: the turn's invocation, the fallback with its reason, timeout and cancellation.
use super::*;
use crate::test_support::fake_provider;
use std::path::PathBuf;

/// The five rows of the probe's run 2 (PeerSpec's environment, `DISABLE_TELEMETRY=1`).
fn peer_spec_environment_rows() -> Value {
    let levels = json!(["low", "medium", "high", "xhigh", "max"]);
    json!([
        {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)",
            "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true,
            "supportedEffortLevels": levels, "supportsAdaptiveThinking": true, "supportsFastMode": true,
            "supportsAutoMode": true},
        {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus",
            "description": "Opus 5.5 · Best for everyday, complex tasks", "supportsEffort": true,
            "supportedEffortLevels": levels, "supportsAdaptiveThinking": true, "supportsFastMode": true,
            "supportsAutoMode": true},
        {"value": "claude-fable-5-1[1m]", "resolvedModel": "claude-fable-5-1", "displayName": "Fable",
            "description": "Fable 5.1 · Most capable for your hardest and longest-running tasks",
            "supportsEffort": true, "supportedEffortLevels": levels, "supportsAdaptiveThinking": true,
            "supportsAutoMode": true},
        {"value": "sonnet", "resolvedModel": "claude-sonnet-5-5", "displayName": "Sonnet",
            "description": "Sonnet 5.5 · Efficient for routine tasks", "supportsEffort": true,
            "supportedEffortLevels": levels, "supportsAdaptiveThinking": true, "supportsAutoMode": true},
        {"value": "haiku", "resolvedModel": "claude-haiku-5-5", "displayName": "Haiku",
            "description": "Haiku 5.5 · Fastest for quick answers", "supportsEffort": true,
            "supportedEffortLevels": levels, "supportsAdaptiveThinking": true, "supportsAutoMode": true}
    ])
}

fn answer(models: Value) -> Initialize {
    serde_json::from_value(json!({"models": models, "claude_code_version": "2.1.296"})).unwrap()
}

fn ids(listed: &[ListedModel]) -> Vec<&str> {
    listed
        .iter()
        .map(|listed| listed.model.id.as_str())
        .collect()
}

/// The probe's PeerSpec environment list: identifiers are the `value`s (aliases and the `[1m]`
/// variant kept), the `default` alias is dropped for `opus`, names, descriptions and levels are
/// the program's, and the default level follows PeerSpec's rule.
#[test]
fn the_probe_list_maps_by_peer_spec_rules() {
    let listed = listed_models(answer(peer_spec_environment_rows())).unwrap();
    assert_eq!(
        ids(&listed),
        ["opus", "claude-fable-5-1[1m]", "sonnet", "haiku"]
    );
    let opus = &listed[0];
    assert_eq!(opus.resolved, "claude-opus-5-5");
    assert_eq!(opus.model.provider, ProviderKind::ClaudeCode);
    // The program's name is the family alone; the model's exact version is shown.
    assert_eq!(opus.model.display_name, "Opus 5.5");
    let names: Vec<&str> = listed
        .iter()
        .map(|listed| listed.model.display_name.as_str())
        .collect();
    assert_eq!(names, ["Opus 5.5", "Fable 5.1", "Sonnet 5.5", "Haiku 5.5"]);
    assert_eq!(
        opus.model.description,
        "Opus 5.5 · Best for everyday, complex tasks"
    );
    assert_eq!(
        opus.model.reasoning_efforts,
        ["low", "medium", "high", "xhigh", "max"]
    );
    let defaults: Vec<&str> = listed
        .iter()
        .map(|listed| listed.model.default_reasoning_effort.as_str())
        .collect();
    // Curated defaults for curated models (Opus, Fable, Sonnet high; Haiku medium).
    assert_eq!(defaults, ["high", "high", "high", "medium"]);
    // A choice saved under the full identifier an alias resolves to names the same model.
    let sonnet = &listed[2].model;
    assert_eq!(sonnet.resolved_id.as_deref(), Some("claude-sonnet-5-5"));
    let saved_full = crate::agent::ModelRef {
        provider: ProviderKind::ClaudeCode,
        model_id: "claude-sonnet-5-5".into(),
    };
    assert!(sonnet.is(&saved_full));
    assert!(!listed[3].model.is(&saved_full));

    let models = ClaudeModels {
        listed,
        source: ModelSource::Program,
    };
    assert_eq!(models.reported_ids("opus"), ["opus", "claude-opus-5-5"]);
    assert_eq!(
        models.reported_ids("claude-fable-5-1[1m]"),
        ["claude-fable-5-1[1m]", "claude-fable-5-1"]
    );
    assert_eq!(models.reported_ids("unknown"), ["unknown"]);
}

/// A `default` row that is the only row of its model is kept under its own name; a row without
/// levels is not offered; per-model level sets keep the program's order; extra fields are
/// ignored.
#[test]
fn a_lone_default_is_kept_and_rows_without_levels_are_not_offered() {
    let listed = listed_models(answer(json!([
        {"value": "default", "resolvedModel": "claude-opus-4-8", "displayName": "Default (recommended)",
            "description": "d", "supportedEffortLevels": ["low", "high", "max"], "futureField": 1},
        {"value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001",
            "displayName": "Haiku 4.5", "description": "Fastest for quick answers"},
        {"value": "claude-opus-4-6", "resolvedModel": "claude-opus-4-6", "displayName": "Opus 4.6",
            "description": "d", "supportsEffort": true, "supportedEffortLevels": ["max", "high", "medium", "low"]},
        {"value": "claude-opus-4-6-alias", "resolvedModel": "claude-opus-4-6", "displayName": "Opus 4.6 again",
            "description": "d", "supportedEffortLevels": ["low"]}
    ])))
    .unwrap();
    assert_eq!(ids(&listed), ["default", "claude-opus-4-6"]);
    assert_eq!(listed[0].model.display_name, "Default (recommended)");
    assert_eq!(
        listed[1].model.reasoning_efforts,
        ["max", "high", "medium", "low"]
    );
    // Not curated: `medium` when offered, else the first level.
    assert_eq!(listed[1].model.default_reasoning_effort, "medium");
    assert_eq!(listed[0].model.default_reasoning_effort, "low");
}

/// A Claude Code update that moves the aliases to the next models (the rows of 2.1.358) shows
/// their versions and keeps the default level each family had.
#[test]
fn updated_aliases_keep_their_family_default_level() {
    let row = |alias: &str, resolved: &str| {
        json!({"value": alias, "resolvedModel": resolved, "displayName": alias, "description": "d",
            "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]})
    };
    let listed = listed_models(answer(json!([
        row("default", "claude-opus-5-6"),
        row("opus", "claude-opus-5-6"),
        row("fable", "claude-fable-5-2"),
        row("sonnet", "claude-sonnet-5-6"),
        row("haiku", "claude-haiku-5-5")
    ])))
    .unwrap();
    let shown: Vec<(&str, &str)> = listed
        .iter()
        .map(|listed| {
            (
                listed.model.display_name.as_str(),
                listed.model.default_reasoning_effort.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Opus 5.6", "high"),
            ("Fable 5.2", "high"),
            ("Sonnet 5.6", "high"),
            ("Haiku 5.5", "medium")
        ]
    );
}

/// The curated default is used only when the program offers it.
#[test]
fn the_default_level_rule() {
    let levels = |levels: &[&str]| -> Vec<String> {
        levels.iter().map(|level| (*level).to_owned()).collect()
    };
    assert_eq!(
        default_level("claude-opus-5-5", &levels(&["low", "high"])),
        "high"
    );
    assert_eq!(
        default_level("claude-opus-5-5", &levels(&["low", "medium"])),
        "medium"
    );
    assert_eq!(
        default_level("claude-opus-5-5", &levels(&["low", "max"])),
        "low"
    );
    assert_eq!(
        default_level("other", &levels(&["max", "medium"])),
        "medium"
    );
    assert_eq!(default_level("other", &levels(&["max"])), "max");
}

/// A missing, non-array or malformed list, or one with nothing to offer, is a typed failure,
/// never an empty list.
#[test]
fn a_malformed_list_is_a_discovery_failure() {
    let failure = |models: Value| {
        let error = listed_models(answer(models)).unwrap_err();
        assert!(matches!(error, WorkbenchError::Unavailable(_)), "{error:?}");
        error.to_string()
    };
    assert!(failure(Value::Null).contains("no model list"));
    assert!(failure(json!({"opus": {}})).contains("not a list"));
    let row = |extra: Value| {
        let mut row = json!({"value": "opus", "resolvedModel": "claude-opus-5-5",
            "displayName": "Opus", "description": "d", "supportedEffortLevels": ["low"]});
        for (key, value) in extra.as_object().unwrap() {
            row[key] = value.clone();
        }
        row
    };
    for broken in [
        json!({"value": null}),
        json!({"resolvedModel": 5}),
        json!({"value": " "}),
        json!({"supportedEffortLevels": [1]}),
        json!({"supportedEffortLevels": "low"}),
        json!({"supportedEffortLevels": ["low", "low"]}),
        json!({"supportedEffortLevels": [""]}),
    ] {
        assert!(
            failure(json!([row(broken.clone())])).contains("malformed"),
            "{broken}"
        );
    }
    assert!(failure(json!(["opus"])).contains("malformed entry (number 1)"));
    assert!(failure(json!([row(json!({"supportedEffortLevels": null}))])).contains("no model"));
    assert!(failure(json!([])).contains("no model"));
    assert!(
        failure(json!([
            row(json!({})),
            row(json!({"resolvedModel": "claude-opus-4-8"}))
        ]))
        .contains("twice")
    );
}

/// A fake Claude Code in its own folder, answering discovery as `script` says.
struct Fake {
    folder: PathBuf,
    executable: PathBuf,
    log: PathBuf,
}

impl Fake {
    fn new(mut script: Value) -> Self {
        let folder = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-claude-discovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let folder = crate::platform::canonicalize(&folder).unwrap();
        let log = folder.join("discovery.jsonl");
        script["discovery_log"] = json!(log);
        let executable = fake_provider::install_claude(&folder, &script);
        Self {
            folder,
            executable,
            log,
        }
    }

    fn read(
        &self,
        timeout: Duration,
        cancellation: &Cancellation,
    ) -> Result<Vec<ListedModel>, WorkbenchError> {
        read_models(
            &self.executable,
            &self.folder,
            &self.folder,
            timeout,
            cancellation,
        )
    }

    fn discoveries(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// Whether the fake's image can be removed, which Windows refuses while it runs.
    fn removable(&self) -> bool {
        for _ in 0..100 {
            if std::fs::remove_file(&self.executable).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.folder).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Discovery starts the program as a turn does (same leading arguments and environment, no
/// turn-specific flags, never `--bare`), sends only `initialize`, skips other lines, and keeps
/// nothing of the account the answer carries.
#[test]
fn discovery_asks_the_program_as_a_turn_and_keeps_no_account() {
    let fake = Fake::new(json!({"models": peer_spec_environment_rows()}));
    let models = discover(
        &fake.executable,
        &fake.folder,
        &fake.folder,
        &Cancellation::new(),
    )
    .unwrap();
    assert_eq!(models.source, ModelSource::Program);
    assert_eq!(
        ids(&models.listed),
        ["opus", "claude-fable-5-1[1m]", "sonnet", "haiku"]
    );
    assert!(!format!("{models:?}").contains("fake@example.com"));
    assert!(!format!("{models:?}").contains("Fake org"));

    let discoveries = fake.discoveries();
    assert_eq!(discoveries.len(), 1);
    let argv: Vec<String> = serde_json::from_value(discoveries[0]["argv"].clone()).unwrap();
    for flag in ["-p", "--restricted", "--strict-mcp-config", "--verbose"] {
        assert!(argv.iter().any(|argument| argument == flag), "{flag}");
    }
    for flag in [
        "--bare",
        "--model",
        "--effort",
        "--session-id",
        "--resume",
        "--settings",
        "--add-dir",
    ] {
        assert!(!argv.iter().any(|argument| argument == flag), "{flag}");
    }
    let tools = argv
        .iter()
        .position(|argument| argument == "--tools")
        .unwrap();
    assert_eq!(argv[tools + 1], "Read,Grep,Glob");
    assert_eq!(discoveries[0]["env"]["DISABLE_TELEMETRY"], "1");
    assert_eq!(discoveries[0]["env"]["DISABLE_ERROR_REPORTING"], "1");
    let request: Value = serde_json::from_str(discoveries[0]["request"].as_str().unwrap()).unwrap();
    assert_eq!(request["type"], "control_request");
    assert_eq!(request["request"], json!({"subtype": "initialize"}));
}

/// SCN-408: a refused request, a program that ends without answering or a malformed list falls
/// back to the curated list, labelled with the reason.
#[test]
fn a_failed_discovery_falls_back_to_the_curated_list_with_its_reason() {
    for (script, reason) in [
        (
            json!({"discovery": "refuse"}),
            "refused the model list request: Initialize refused by the script",
        ),
        (
            json!({"discovery": "exit"}),
            "ended before it listed its models",
        ),
        (json!({"models": {"not": "a list"}}), "not a list of models"),
    ] {
        let fake = Fake::new(script);
        let models = discover(
            &fake.executable,
            &fake.folder,
            &fake.folder,
            &Cancellation::new(),
        )
        .unwrap();
        assert_eq!(
            ids(&models.listed),
            [
                "claude-opus-5-6",
                "claude-fable-5-2",
                "claude-sonnet-5-6",
                "claude-haiku-5-5",
                "claude-opus-5-5",
                "claude-fable-5-1",
                "claude-sonnet-5-5"
            ]
        );
        assert!(
            matches!(&models.source, ModelSource::Curated { reason: found } if found.contains(reason)),
            "{:?}",
            models.source
        );
        assert_eq!(models.models(), models::models());
    }
}

/// A program that never answers is ended at the timeout; a stop ends it at once and is not a
/// fallback. Either way the process is gone afterwards.
#[test]
fn timeout_and_cancellation_end_the_process() {
    let fake = Fake::new(json!({"discovery": "hang"}));
    let started = Instant::now();
    let error = fake
        .read(Duration::from_secs(1), &Cancellation::new())
        .unwrap_err();
    assert!(
        error.to_string().contains("did not list its models"),
        "{error}"
    );
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(fake.removable(), "the timed-out process ended");

    let fake = Fake::new(json!({"discovery": "hang"}));
    let cancellation = Cancellation::new();
    let canceller = {
        let cancellation = cancellation.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            cancellation.cancel();
        })
    };
    let started = Instant::now();
    let error = discover(&fake.executable, &fake.folder, &fake.folder, &cancellation).unwrap_err();
    canceller.join().unwrap();
    assert!(matches!(error, WorkbenchError::Cancelled(_)), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(fake.removable(), "the cancelled process ended");
}

/// Optional deliberate check against the real installed `claude` (no model call, no cost):
/// prints the discovered identifiers and levels for the evidence record. Run with
/// `--ignored real_claude_discovery`.
#[test]
#[ignore = "starts the installed Claude Code; deliberate check only"]
fn real_claude_discovery() {
    let settings = crate::agent::ClaudeCodeSettings {
        enabled: true,
        executable_path: None,
    };
    let executable = super::super::executable::resolve(&settings).expect("claude is installed");
    let folder = crate::test_support::non_repository_temp_dir().join(format!(
        "peer-claude-real-discovery-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let started = Instant::now();
    let models = discover(&executable, &folder, &folder, &Cancellation::new()).unwrap();
    let elapsed = started.elapsed();
    let _ = std::fs::remove_dir_all(&folder);
    println!("source: {:?}; {} ms", models.source, elapsed.as_millis());
    for listed in &models.listed {
        println!(
            "{} -> {} | {} | {:?} default {}",
            listed.model.id,
            listed.resolved,
            listed.model.display_name,
            listed.model.reasoning_efforts,
            listed.model.default_reasoning_effort
        );
    }
    assert_eq!(models.source, ModelSource::Program);
}

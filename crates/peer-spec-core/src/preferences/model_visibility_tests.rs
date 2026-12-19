use super::*;

struct Fixture {
    app: Workbench,
    root: std::path::PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-visibility-{}", uuid::Uuid::new_v4()));
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        app.record_test_models(models());
        Self { app, root }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.close().unwrap();
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn models() -> Vec<AgentModel> {
    vec![model("a", &["low", "high"]), model("b", &["medium"])]
}
fn model(id: &str, efforts: &[&str]) -> AgentModel {
    AgentModel {
        provider: crate::agent::ProviderKind::Codex,
        id: id.into(),
        display_name: id.into(),
        description: String::new(),
        reasoning_efforts: efforts.iter().map(|s| (*s).into()).collect(),
        default_reasoning_effort: efforts.last().unwrap().to_string(),
        image_input: crate::agent::InputSupport::Unknown,
        resolved_id: None,
    }
}
fn pair(id: &str, effort: &str) -> InlineChatDefaults {
    InlineChatDefaults {
        model: ModelRef::codex(id),
        reasoning_effort: effort.into(),
    }
}

#[test]
fn old_file_upgrade_intersects_each_model_and_retains_its_first_supported_level() {
    let fixture = Fixture::new();
    let path = fixture.root.join("model-visibility.json");
    std::fs::write(
        &path,
        r#"{"shown_models":null,"shown_reasoning_efforts":["high"]}"#,
    )
    .unwrap();
    let upgraded = fixture.app.model_visibility().unwrap();
    assert_eq!(
        upgraded.model_reasoning[0].shown_reasoning_efforts,
        ["high"]
    );
    assert_eq!(
        upgraded.model_reasoning[1].shown_reasoning_efforts,
        ["medium"]
    );
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(stored.get("shown_reasoning_efforts").is_none());
    assert!(stored.get("model_reasoning").is_some());
    assert_eq!(fixture.app.model_visibility().unwrap(), upgraded);
    for invalid in [
        r#"{"shown_models":null,"shown_reasoning_efforts":[],"unknown":true}"#,
        r#"{"shown_models":null,"shown_reasoning_efforts":[]}"#,
        r#"{"shown_models":[],"shown_reasoning_efforts":null}"#,
        r#"{"shown_models":null}"#,
        r#"{"model_reasoning":[]}"#,
        r#"{"hidden_models":"invalid","shown_models":null,"model_reasoning":[]}"#,
        r#"{"hidden_models":[],"hidden_models":[],"model_reasoning":[]}"#,
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(matches!(
            fixture.app.model_visibility(),
            Err(WorkbenchError::InvalidInput(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
    }
    // A field another build wrote is ignored.
    std::fs::write(
        &path,
        r#"{"shown_models":null,"model_reasoning":[],"unknown":true}"#,
    )
    .unwrap();
    assert_eq!(
        fixture.app.model_visibility().unwrap(),
        ModelVisibility::default()
    );
}

#[test]
fn phone_picker_read_only_does_not_upgrade_visibility_or_repair_defaults() {
    let fixture = Fixture::new();
    let visibility_path = fixture.root.join("model-visibility.json");
    let legacy =
        r#"{"shown_models":[{"provider":"codex","model_id":"b"}],"shown_reasoning_efforts":null}"#;
    std::fs::write(&visibility_path, legacy).unwrap();
    let defaults_path = fixture.root.join("inline-chat-defaults.json");
    let saved_default = serde_json::to_vec(&pair("a", "high")).unwrap();
    std::fs::write(&defaults_path, &saved_default).unwrap();

    let picker = fixture.app.model_picker_state_read_only().unwrap();
    assert_eq!(picker.models.len(), 1);
    assert_eq!(picker.models[0].id, "b");
    assert_eq!(std::fs::read_to_string(visibility_path).unwrap(), legacy);
    assert_eq!(std::fs::read(defaults_path).unwrap(), saved_default);
}

#[test]
fn per_model_visibility_enforces_supported_nonempty_choices_and_provider_identity() {
    let fixture = Fixture::new();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false)
        .unwrap();
    let state = fixture.app.model_picker_state().unwrap();
    assert_eq!(state.models[0].reasoning_efforts, ["low"]);
    assert_eq!(state.models[1].reasoning_efforts, ["medium"]);
    assert!(!state.rows[0].reasoning[0].can_toggle);
    assert!(
        fixture
            .app
            .toggle_model_visibility(ModelRef::codex("a"), Some("low".into()), false)
            .is_err()
    );
    assert!(
        fixture
            .app
            .toggle_model_visibility(ModelRef::codex("b"), Some("high".into()), true)
            .is_err()
    );
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, false)
        .unwrap();
    assert!(!fixture.app.model_picker_state().unwrap().rows[0].can_toggle);
    assert!(
        fixture
            .app
            .toggle_model_visibility(ModelRef::codex("a"), None, false)
            .is_err()
    );
    for invalid in [
        ModelVisibility {
            hidden_models: vec![ModelRef::codex("a"), ModelRef::codex("b")],
            model_reasoning: vec![],
        },
        ModelVisibility {
            hidden_models: Vec::new(),
            model_reasoning: vec![ModelReasoningVisibility {
                model: ModelRef::codex("a"),
                shown_reasoning_efforts: vec!["medium".into()],
            }],
        },
        ModelVisibility {
            hidden_models: Vec::new(),
            model_reasoning: vec![ModelReasoningVisibility {
                model: ModelRef::codex("a"),
                shown_reasoning_efforts: vec!["low".into(), "low".into()],
            }],
        },
    ] {
        assert!(fixture.app.save_model_visibility(invalid).is_err());
    }
    let visibility = fixture.app.model_visibility().unwrap();
    let mut same_id = model("a", &["medium"]);
    same_id.provider = crate::agent::ProviderKind::ClaudeCode;
    let state = visibility.picker_state(&[models()[0].clone(), same_id.clone()]);
    assert_eq!(state.models.len(), 2);
    assert_eq!(state.models[1].provider, same_id.provider);
    assert_eq!(state.models[0].reasoning_efforts, ["low"]);
    assert_eq!(state.models[1].reasoning_efforts, ["medium"]);
}

#[test]
fn hiding_model_or_level_moves_explicit_defaults_to_first_shown_pair_and_keeps_inheritance() {
    let fixture = Fixture::new();
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "high"))
        .unwrap();
    fixture
        .app
        .save_diagram_repair_defaults(ModelDefault::Explicit {
            selection: pair("b", "medium"),
        })
        .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false)
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "low"))
    );
    assert_eq!(
        fixture.app.prompt_refinement_settings().unwrap().model,
        ModelDefault::Inherit
    );
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, false)
        .unwrap();
    assert_eq!(
        fixture.app.diagram_repair_defaults().unwrap(),
        ModelDefault::Explicit {
            selection: pair("a", "low")
        }
    );
    let mut refiner = fixture.app.prompt_refinement_settings().unwrap();
    refiner.model = ModelDefault::Explicit {
        selection: pair("a", "low"),
    };
    fixture
        .app
        .save_prompt_refinement_settings(refiner)
        .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, true)
        .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), None, false)
        .unwrap();
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        pair("b", "medium")
    );
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("b", "medium"))
    );
}

#[test]
fn inheritance_resolves_current_discussions_explicit_choices_stay_and_unset_requires_setup() {
    let fixture = Fixture::new();
    assert!(matches!(
        fixture.app.effective_prompt_refinement_model(),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(
        fixture
            .app
            .effective_diagram_repair_defaults()
            .unwrap()
            .is_none()
    );
    for selection in [pair("a", "high"), pair("b", "medium")] {
        fixture
            .app
            .save_inline_chat_defaults(selection.clone())
            .unwrap();
        assert_eq!(
            fixture.app.effective_prompt_refinement_model().unwrap(),
            selection
        );
        assert_eq!(
            fixture.app.effective_diagram_repair_defaults().unwrap(),
            Some(selection)
        );
    }
    let explicit = ModelDefault::Explicit {
        selection: pair("a", "low"),
    };
    let mut refiner = fixture.app.prompt_refinement_settings().unwrap();
    refiner.model = explicit.clone();
    fixture
        .app
        .save_prompt_refinement_settings(refiner)
        .unwrap();
    fixture.app.save_diagram_repair_defaults(explicit).unwrap();
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "high"))
        .unwrap();
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        pair("a", "low")
    );
    assert_eq!(
        fixture.app.effective_diagram_repair_defaults().unwrap(),
        Some(pair("a", "low"))
    );
    std::fs::write(fixture.root.join("inline-chat-defaults.json"), "{").unwrap();
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        pair("a", "low")
    );
    assert_eq!(
        fixture.app.effective_diagram_repair_defaults().unwrap(),
        Some(pair("a", "low"))
    );
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "high"))
        .unwrap();
    for legacy in [
        "null",
        r#"{"model":{"provider":"codex","model_id":"b"},"reasoning_effort":"medium"}"#,
    ] {
        std::fs::write(
            fixture.root.join("prompt-refinement.json"),
            format!(r#"{{"version":1,"settings":{{"instructions":"Rewrite.","model":{legacy}}}}}"#),
        )
        .unwrap();
        let settings = fixture.app.prompt_refinement_settings().unwrap();
        assert_eq!(
            settings.model,
            if legacy == "null" {
                ModelDefault::Inherit
            } else {
                ModelDefault::Explicit {
                    selection: pair("b", "medium"),
                }
            }
        );
        let stored: serde_json::Value = serde_json::from_slice(
            &std::fs::read(fixture.root.join("prompt-refinement.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(stored["version"], 3);
    }
    std::fs::write(
        fixture.root.join("diagram-repair-defaults.json"),
        r#"{"model":"a","reasoning_effort":"high"}"#,
    )
    .unwrap();
    assert_eq!(
        fixture.app.diagram_repair_defaults().unwrap(),
        ModelDefault::Explicit {
            selection: pair("a", "high")
        }
    );
    fixture
        .app
        .save_diagram_repair_defaults(ModelDefault::Inherit)
        .unwrap();
    assert_eq!(
        fixture.app.effective_diagram_repair_defaults().unwrap(),
        Some(pair("a", "high"))
    );
}

#[test]
fn model_visibility_upgrade_waits_for_catalog_and_reconciles_returning_models() {
    let fixture = Fixture::new();
    fixture.app.record_test_models(Vec::new());
    let path = fixture.root.join("model-visibility.json");
    let legacy = r#"{"shown_models":null,"shown_reasoning_efforts":["high"]}"#;
    std::fs::write(&path, legacy).unwrap();
    assert!(matches!(
        fixture.app.model_visibility(),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), legacy);
    fixture.app.record_test_models(models());
    fixture.app.model_visibility().unwrap();
    fixture
        .app
        .record_test_models(vec![model("a", &["low"]), model("b", &["medium"])]);
    let state = fixture.app.model_picker_state().unwrap();
    assert_eq!(state.models[0].reasoning_efforts, ["low"]);
    assert_eq!(
        fixture.app.model_visibility().unwrap().model_reasoning[0].shown_reasoning_efforts,
        ["low"]
    );
}

#[test]
fn hidden_choices_do_not_reappear_when_shown_models_are_unavailable() {
    let fixture = Fixture::new();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, false)
        .unwrap();
    fixture.app.record_test_models(vec![models()[1].clone()]);
    let state = fixture.app.model_picker_state().unwrap();
    assert!(state.models.is_empty());
    assert!(state.unavailable);
    assert!(!state.rows[0].shown);
    assert!(state.rows[0].can_toggle);
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, true)
        .unwrap();
    assert_eq!(fixture.app.model_picker_state().unwrap().models[0].id, "b");
}

#[test]
fn discussions_resolution_uses_saved_provider_defaults_and_repairs_them_without_starting_it() {
    let fixture = Fixture::new();
    let directory = fixture.app.writer().unwrap().store.directory.clone();
    std::fs::write(
        directory.join("settings.toml"),
        r#"[provider]
model_provider = "codex"
model = "a"
reasoning_effort = "high"
debug_diagnostics = false

[provider.codex]
enabled = true
executable_path = "unused-codex.exe"
mcp_servers_enabled = true
plugins_enabled = true
skills_enabled = false
web = true
approvals = "ask"

[provider.claude]
enabled = false
commands = true
web = true
approvals = "ask"
"#,
    )
    .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "high"))
    );
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        pair("a", "high")
    );
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false)
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "low"))
    );
    assert_eq!(
        crate::agent::saved_default_model(&fixture.app.writer().unwrap().store).unwrap(),
        Some(pair("a", "low"))
    );
    assert!(!fixture.app.session_switches().unwrap().skills_enabled);
    fixture
        .app
        .save_inline_chat_defaults(pair("b", "medium"))
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("b", "medium"))
    );
}

#[test]
fn visibility_edits_from_two_windows_preserve_both_models_reasoning_restrictions() {
    let fixture = Fixture::new();
    fixture.app.record_test_models(vec![
        model("a", &["low", "high"]),
        model("b", &["medium", "high"]),
    ]);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            fixture
                .app
                .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false)
        });
        let second = scope.spawn(|| {
            fixture
                .app
                .toggle_model_visibility(ModelRef::codex("b"), Some("high".into()), false)
        });
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
    });
    let state = fixture.app.model_picker_state().unwrap();
    assert_eq!(state.models[0].reasoning_efforts, ["low"]);
    assert_eq!(state.models[1].reasoning_efforts, ["medium"]);
}

#[test]
fn invalid_auxiliary_file_leaves_visibility_and_discussions_unmodified() {
    let fixture = Fixture::new();
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "high"))
        .unwrap();
    std::fs::write(fixture.root.join("diagram-repair-defaults.json"), "{").unwrap();
    assert!(matches!(
        fixture
            .app
            .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(!fixture.root.join("model-visibility.json").exists());
    assert_eq!(
        fixture.app.inline_chat_defaults().unwrap(),
        Some(pair("a", "high"))
    );
}

#[test]
fn toggles_preserve_unavailable_shown_models_and_their_legacy_reasoning_restrictions() {
    let fixture = Fixture::new();
    std::fs::write(
        fixture.root.join("model-visibility.json"),
        r#"{"shown_models":[{"provider":"codex","model_id":"a"},{"provider":"codex","model_id":"b"},{"provider":"codex","model_id":"missing"}],"shown_reasoning_efforts":["high"]}"#,
    ).unwrap();
    fixture
        .app
        .save_inline_chat_defaults(pair("missing", "high"))
        .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, false)
        .unwrap();
    let visibility = fixture.app.model_visibility().unwrap();
    assert_eq!(visibility.hidden_models, [ModelRef::codex("b")]);
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("missing", "high"))
    );
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, true)
        .unwrap();
    assert!(
        fixture
            .app
            .model_visibility()
            .unwrap()
            .hidden_models
            .is_empty()
    );
    fixture.app.record_test_models(vec![
        models()[0].clone(),
        models()[1].clone(),
        model("missing", &["low", "medium"]),
    ]);
    let state = fixture.app.model_picker_state().unwrap();
    assert_eq!(state.models[2].id, "missing");
    assert_eq!(state.models[2].reasoning_efforts, ["low"]);
    // The returned model's old restriction has no supported level; the upgrade rule repairs
    // the now-invalid default to the first shown model/level, rather than inventing an effort.
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "high"))
    );
}

#[test]
fn unknown_defaults_stay_explicit_until_their_choice_is_hidden() {
    let fixture = Fixture::new();
    let selection = pair("unknown", "high");
    fixture
        .app
        .save_inline_chat_defaults(selection.clone())
        .unwrap();
    fixture
        .app
        .save_diagram_repair_defaults(ModelDefault::Explicit {
            selection: selection.clone(),
        })
        .unwrap();
    let mut settings = fixture.app.prompt_refinement_settings().unwrap();
    settings.model = ModelDefault::Explicit {
        selection: selection.clone(),
    };
    fixture
        .app
        .save_prompt_refinement_settings(settings)
        .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), Some("high".into()), false)
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(selection.clone())
    );
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        selection.clone()
    );
    assert_eq!(
        fixture.app.effective_diagram_repair_defaults().unwrap(),
        Some(selection)
    );
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("b"), None, false)
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("unknown", "high"))
    );
    assert_eq!(
        fixture.app.effective_prompt_refinement_model().unwrap(),
        pair("unknown", "high")
    );
    assert_eq!(
        fixture.app.effective_diagram_repair_defaults().unwrap(),
        Some(pair("unknown", "high"))
    );
}

#[test]
fn hidden_historical_antigravity_default_is_preserved_when_other_models_change() {
    let fixture = Fixture::new();
    let selection = InlineChatDefaults {
        model: ModelRef {
            provider: ProviderKind::Antigravity,
            model_id: "gemini".into(),
        },
        reasoning_effort: "high".into(),
    };
    let defaults_path = fixture.root.join("inline-chat-defaults.json");
    std::fs::write(&defaults_path, serde_json::to_vec(&selection).unwrap()).unwrap();
    std::fs::write(
        fixture.root.join("model-visibility.json"),
        r#"{"hidden_models":[{"provider":"antigravity","model_id":"gemini"}],"model_reasoning":[]}"#,
    )
    .unwrap();
    fixture
        .app
        .toggle_model_visibility(ModelRef::codex("a"), None, false)
        .unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(selection)
    );
}

#[test]
fn empty_provider_levels_fail_without_filtering_or_replacing_preferences() {
    let fixture = Fixture::new();
    let mut invalid = models()[0].clone();
    invalid.reasoning_efforts.clear();
    fixture
        .app
        .record_test_models(vec![invalid, models()[1].clone()]);
    let path = fixture.root.join("model-visibility.json");
    for stored in [
        None,
        Some(r#"{"shown_models":null,"shown_reasoning_efforts":["high"]}"#),
        Some(r#"{"shown_models":null,"model_reasoning":[]}"#),
    ] {
        if let Some(bytes) = stored {
            std::fs::write(&path, bytes).unwrap();
        }
        assert!(matches!(
            fixture.app.model_picker_state(),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert!(matches!(
            fixture
                .app
                .save_model_visibility(ModelVisibility::default()),
            Err(WorkbenchError::Unavailable(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).ok().as_deref(), stored);
    }
}

#[test]
fn unrestricted_legacy_upgrade_needs_no_catalog_and_reads_mixed_shapes_as_current() {
    let fixture = Fixture::new();
    fixture.app.record_test_models(Vec::new());
    let path = fixture.root.join("model-visibility.json");
    std::fs::write(
        &path,
        r#"{"shown_models":null,"shown_reasoning_efforts":null}"#,
    )
    .unwrap();
    assert_eq!(
        fixture.app.model_visibility().unwrap(),
        ModelVisibility::default()
    );
    // The current shape with the earlier field beside it: the earlier field is ignored.
    std::fs::write(
        &path,
        r#"{"shown_models":null,"shown_reasoning_efforts":null,"model_reasoning":[]}"#,
    )
    .unwrap();
    assert_eq!(
        fixture.app.model_visibility().unwrap(),
        ModelVisibility::default()
    );
}

#[test]
fn invalid_saved_defaults_are_typed_errors_without_upgrade_or_fallback() {
    let fixture = Fixture::new();
    let path = fixture.root.join("diagram-repair-defaults.json");
    for invalid in [
        r#"{"model":"a"}"#,
        r#"{"kind":"inherit","selection":{"model":"a","reasoning_effort":"high"}}"#,
        r#"{"kind":"explicit","selection":{"model":{"provider":"codex","model_id":"a","unknown":true},"reasoning_effort":"high"}}"#,
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(matches!(
            fixture.app.diagram_repair_defaults(),
            Err(WorkbenchError::InvalidInput(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
    }
    let directory = fixture.app.writer().unwrap().store.directory.clone();
    std::fs::write(
        directory.join("settings.toml"),
        r#"[provider]
model_provider = "codex"
model = ""
reasoning_effort = "high"
debug_diagnostics = false

[provider.codex]
enabled = true
mcp_servers_enabled = true
plugins_enabled = true
skills_enabled = true
web = true
approvals = "ask"

[provider.claude]
enabled = false
commands = true
web = true
approvals = "ask"
"#,
    )
    .unwrap();
    assert!(matches!(
        fixture.app.discussion_model_defaults(),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(!fixture.root.join("inline-chat-defaults.json").exists());
}

#[test]
fn late_metadata_repairs_defaults_even_when_visibility_needs_no_further_upgrade() {
    let fixture = Fixture::new();
    fixture.app.record_test_models(Vec::new());
    let path = fixture.root.join("model-visibility.json");
    std::fs::write(
        &path,
        r#"{"shown_models":[{"provider":"codex","model_id":"a"}],"shown_reasoning_efforts":null}"#,
    )
    .unwrap();
    fixture
        .app
        .save_inline_chat_defaults(pair("b", "medium"))
        .unwrap();
    assert!(matches!(
        fixture.app.model_visibility(),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("shown_models")
    );
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("b", "medium"))
    );
    fixture.app.record_test_models(models());
    fixture.app.model_picker_state().unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "low"))
    );
    let sequence = fixture.app.latest_change_sequence();
    fixture.app.model_picker_state().unwrap();
    assert_eq!(fixture.app.latest_change_sequence(), sequence);

    // With no reasoning restriction, a capability change still needs to repair a saved default.
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "high"))
        .unwrap();
    fixture
        .app
        .record_test_models(vec![model("a", &["low"]), models()[1].clone()]);
    fixture.app.model_picker_state().unwrap();
    assert_eq!(
        fixture.app.discussion_model_defaults().unwrap(),
        Some(pair("a", "low"))
    );
}

#[test]
fn hidden_models_survive_restart_and_absence_while_new_and_removed_models_follow_discovery() {
    let root = std::env::temp_dir().join(format!("peer-picker-restart-{}", uuid::Uuid::new_v4()));
    let other = AgentModel {
        provider: ProviderKind::ClaudeCode,
        ..model("keep", &["high"])
    };
    {
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        let mut catalog: Vec<_> = (0..100)
            .map(|id| model(&format!("m{id}"), &["high"]))
            .collect();
        catalog.push(other.clone());
        app.record_test_models(catalog);
        app.set_provider_models_shown(ProviderKind::Codex, false)
            .unwrap();
        assert_eq!(app.model_visibility().unwrap().hidden_models.len(), 100);
        app.close().unwrap();
    }
    {
        let app = Workbench::new(root.to_str().unwrap()).unwrap();
        app.record_test_models(vec![other.clone()]);
        let absent = app.model_picker_state().unwrap();
        assert_eq!(absent.rows.len(), 1);
        assert_eq!(absent.models[0].id, "keep");
        assert_eq!(app.model_visibility().unwrap().hidden_models.len(), 100);
        app.record_test_models(vec![model("m0", &["high"]), model("new", &["high"]), other]);
        let state = app.model_picker_state().unwrap();
        assert_eq!(state.rows.len(), 3);
        assert!(!state.rows[0].shown);
        assert_eq!(
            state
                .models
                .iter()
                .map(|model| model.id.as_str())
                .collect::<Vec<_>>(),
            ["new", "keep"]
        );
        // A group edit covers only this catalog. Other hidden members may still return.
        app.set_provider_models_shown(ProviderKind::Codex, true)
            .unwrap();
        app.record_test_models(vec![model("m0", &["high"]), model("m1", &["high"])]);
        let returned = app.model_picker_state().unwrap();
        assert!(returned.rows[0].shown);
        assert!(!returned.rows[1].shown);
        app.close().unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn first_nonempty_catalog_migrates_the_previously_shown_models_once() {
    let fixture = Fixture::new();
    let path = fixture.root.join("model-visibility.json");
    let previous = r#"{"shown_models":[{"provider":"codex","model_id":"a"}],"model_reasoning":[]}"#;
    std::fs::write(&path, previous).unwrap();
    fixture.app.record_test_models(Vec::new());
    assert!(matches!(
        fixture.app.model_visibility(),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), previous);
    fixture.app.record_test_models(models());
    assert_eq!(
        fixture.app.model_visibility().unwrap().hidden_models,
        [ModelRef::codex("b")]
    );
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(stored.get("shown_models").is_none());
    let mut later = models();
    later.push(model("c", &["medium"]));
    fixture.app.record_test_models(later);
    let picker = fixture.app.model_picker_state().unwrap();
    assert_eq!(
        picker
            .models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>(),
        ["a", "c"]
    );
}

/// SPEC-021 D4: each provider's group reports its counts and whether hiding all of it is allowed;
/// the group toggle shows or hides every model of one provider in one write, keeps saved models
/// that are not listed now, and refuses hiding the last shown models.
#[test]
fn provider_groups_report_counts_and_toggle_all_of_one_provider() {
    let fixture = Fixture::new();
    let claude = |id: &str| AgentModel {
        provider: crate::agent::ProviderKind::ClaudeCode,
        ..model(id, &["high"])
    };
    fixture
        .app
        .record_test_models(vec![models()[0].clone(), models()[1].clone(), claude("c")]);
    let group = |provider| {
        fixture
            .app
            .model_picker_state()
            .unwrap()
            .groups
            .into_iter()
            .find(|group| group.provider == provider)
            .unwrap()
    };
    let codex = crate::agent::ProviderKind::Codex;
    let claude_code = crate::agent::ProviderKind::ClaudeCode;
    assert_eq!(
        fixture
            .app
            .model_picker_state()
            .unwrap()
            .groups
            .iter()
            .map(|group| group.provider)
            .collect::<Vec<_>>(),
        [codex, claude_code],
        "groups follow the listed models' order"
    );
    assert_eq!(
        group(codex),
        ProviderModelGroup {
            provider: codex,
            shown: 2,
            total: 2,
            can_hide_all: true,
        }
    );

    fixture.app.set_provider_models_shown(codex, false).unwrap();
    assert_eq!(group(codex).shown, 0);
    assert_eq!(
        fixture.app.model_visibility().unwrap().hidden_models,
        [ModelRef::codex("a"), ModelRef::codex("b")]
    );
    assert!(
        !group(claude_code).can_hide_all,
        "Claude Code holds the last shown model"
    );
    assert!(matches!(
        fixture.app.set_provider_models_shown(claude_code, false),
        Err(WorkbenchError::InvalidInput(_))
    ));

    fixture.app.set_provider_models_shown(codex, true).unwrap();
    assert_eq!(group(codex).shown, 2);
    assert!(
        fixture
            .app
            .model_visibility()
            .unwrap()
            .hidden_models
            .is_empty()
    );
    assert!(matches!(
        fixture
            .app
            .set_provider_models_shown(crate::agent::ProviderKind::Fake, true),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

#[test]
fn default_models_report_the_level_each_model_offers_and_keep_the_saved_files() {
    let fixture = Fixture::new();
    fixture
        .app
        .save_inline_chat_defaults(pair("a", "medium"))
        .unwrap();
    fixture
        .app
        .save_diagram_repair_defaults(ModelDefault::Explicit {
            selection: pair("b", "medium"),
        })
        .unwrap();
    let defaults = fixture.app.default_models().unwrap();
    assert_eq!(defaults.discussions, Some(pair("a", "high")));
    assert_eq!(defaults.prompt_refiner, ModelDefault::Inherit);
    assert_eq!(
        defaults.diagram_repair,
        ModelDefault::Explicit {
            selection: pair("b", "medium")
        }
    );
    assert_eq!(
        fixture.app.inline_chat_defaults().unwrap(),
        Some(pair("a", "medium"))
    );
}

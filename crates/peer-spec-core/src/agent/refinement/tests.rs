use super::*;

#[test]
fn draft_is_inserted_once_at_the_placeholder_or_appended() {
    use super::super::prompts::render_optional_comment;
    let draft = "Keep literal {{comment}} and {{unknown}} in this draft.";
    assert_eq!(
        render_optional_comment("Rewrite concisely.", draft, "/repo", "/spec").unwrap(),
        format!("Rewrite concisely.\n\n{draft}")
    );
    assert_eq!(
        render_optional_comment("Before\n{{comment}}\nAfter", draft, "/repo", "/spec").unwrap(),
        format!("Before\n{draft}\nAfter")
    );
    assert_eq!(
        render_optional_comment("In {{repository_path}}", draft, "/repo", "/spec").unwrap(),
        format!("In /repo\n\n{draft}")
    );
    for template in ["{{comment}} {{comment}}", "{{unknown}}", "{{comment", "}}"] {
        assert!(
            render_optional_comment(template, draft, "", "").is_err(),
            "{template}"
        );
    }
}

#[test]
fn global_settings_round_trip_without_changing_chat_defaults_and_reject_corruption() {
    let root = std::env::temp_dir().join(format!("peer-refinement-{}", uuid::Uuid::new_v4()));
    let app = Workbench::new(root.to_str().unwrap()).unwrap();
    assert_eq!(
        app.prompt_refinement_settings().unwrap(),
        PromptRefinementSettings::default()
    );
    let settings = PromptRefinementSettings {
        instructions: "Preserve intent. Use concise technical English.".into(),
        model: ModelDefault::Explicit {
            selection: InlineChatDefaults {
                model: crate::agent::ModelRef::codex("refinement-model"),
                reasoning_effort: "low".into(),
            },
        },
    };
    app.save_prompt_refinement_settings(settings.clone())
        .unwrap();
    assert_eq!(app.prompt_refinement_settings().unwrap(), settings);
    assert!(app.inline_chat_defaults().unwrap().is_none());
    let before = std::fs::read(root.join(FILE_NAME)).unwrap();
    let mut invalid = settings.clone();
    invalid.instructions = " ".into();
    assert!(app.save_prompt_refinement_settings(invalid).is_err());
    assert_eq!(std::fs::read(root.join(FILE_NAME)).unwrap(), before);
    let mut invalid = settings.clone();
    invalid.instructions = "{{comment}} and {{comment}}".into();
    assert!(app.save_prompt_refinement_settings(invalid).is_err());
    assert_eq!(std::fs::read(root.join(FILE_NAME)).unwrap(), before);
    let mut with_placeholder = settings;
    with_placeholder.instructions = "Rewrite {{comment}} concisely.".into();
    app.save_prompt_refinement_settings(with_placeholder.clone())
        .unwrap();
    assert_eq!(app.prompt_refinement_settings().unwrap(), with_placeholder);
    std::fs::write(
        root.join(FILE_NAME),
        r#"{"version":2,"settings":{"instructions":"Rewrite","model":null}}"#,
    )
    .unwrap();
    assert!(app.prompt_refinement_settings().is_err());
    std::fs::write(root.join(FILE_NAME), b"{").unwrap();
    assert!(app.prompt_refinement_settings().is_err());
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bounds_and_cancellation_fail_before_provider_execution() {
    let root = std::env::temp_dir().join(format!("peer-refinement-{}", uuid::Uuid::new_v4()));
    let app = Workbench::new(root.to_str().unwrap()).unwrap();
    assert!(
        app.refine_prompt(
            &DiscussionOwner::specification("missing"),
            " ",
            &Cancellation::new()
        )
        .unwrap_err()
        .to_string()
        .contains("blank")
    );
    assert!(
        app.refine_prompt(
            &DiscussionOwner::specification("missing"),
            &"x".repeat(TEXT_LIMIT + 1),
            &Cancellation::new()
        )
        .is_err()
    );
    let cancelled = Cancellation::new();
    cancelled.cancel();
    assert!(
        app.refine_prompt(
            &DiscussionOwner::specification("missing"),
            "Rewrite",
            &cancelled
        )
        .unwrap_err()
        .to_string()
        .contains("cancelled")
    );
    assert!(!root.join("prompt-refinements").exists());
    assert!(app.discover_refinement_skills(None, &cancelled).is_err());
    assert!(!root.join("skill-discovery").exists());
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn draft_skill_selections_cannot_be_added_removed_changed_or_quoted_away() {
    let mention = format!(
        "[$review](</example/SKILL.md#peer-skill={}>)",
        "a".repeat(64)
    );
    let original = format!("Please use {mention} and clarify the scope.");
    assert!(
        super::super::skills::validate_refined_mentions(
            &original,
            &format!("Clarify the scope with {mention}.")
        )
        .is_ok()
    );
    for changed in [
        "Clarify the scope.".into(),
        format!("`{mention}`"),
        original.replace("/example/", "/other/"),
        format!("{mention} {mention}"),
    ] {
        assert!(super::super::skills::validate_refined_mentions(&original, &changed).is_err());
    }
    assert!(super::super::skills::validate_refined_mentions("Plain prompt", &mention).is_err());
}

#[test]
fn admission_captures_the_effective_choice_without_requiring_a_provider_default() {
    let root = std::env::temp_dir().join(format!("peer-refinement-{}", uuid::Uuid::new_v4()));
    let app = Workbench::new(root.to_str().unwrap()).unwrap();
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: true,
            executable_path: Some(
                root.join("missing-codex.exe")
                    .to_string_lossy()
                    .into_owned(),
            ),
        },
    )
    .unwrap();
    for (switch, enabled) in [
        (crate::agent::SessionSwitch::McpServersEnabled, false),
        (crate::agent::SessionSwitch::PluginsEnabled, false),
        (crate::agent::SessionSwitch::SkillsEnabled, false),
        (crate::agent::SessionSwitch::DebugDiagnostics, true),
    ] {
        app.save_session_switch(switch, enabled).unwrap();
    }
    let switches = crate::agent::SessionSwitches {
        mcp_servers_enabled: false,
        plugins_enabled: false,
        skills_enabled: false,
        debug_diagnostics: true,
    };
    assert!(matches!(
        app.prepare_refinement(),
        Err(WorkbenchError::Unavailable(_))
    ));
    let pair = |id: &str, effort: &str| InlineChatDefaults {
        model: crate::agent::ModelRef::codex(id),
        reasoning_effort: effort.into(),
    };
    let first = pair("discussions-a", "low");
    app.save_inline_chat_defaults(first.clone()).unwrap();
    let (settings, captured) = app.prepare_refinement().unwrap();
    assert_eq!(settings.model, ModelDefault::Inherit);
    assert_eq!(captured.model, first.model);
    assert_eq!(captured.reasoning_effort, first.reasoning_effort);
    assert_eq!(captured.switches(), switches);
    let second = pair("discussions-b", "high");
    app.save_inline_chat_defaults(second.clone()).unwrap();
    let (_, next) = app.prepare_refinement().unwrap();
    assert_eq!(next.model, second.model);
    assert_eq!(next.reasoning_effort, second.reasoning_effort);
    assert_eq!(captured.model, first.model);
    let explicit = PromptRefinementSettings {
        instructions: "Keep these instructions.".into(),
        model: ModelDefault::Explicit {
            selection: first.clone(),
        },
    };
    app.save_prompt_refinement_settings(explicit.clone())
        .unwrap();
    std::fs::write(root.join("inline-chat-defaults.json"), "{").unwrap();
    let (settings, configuration) = app.prepare_refinement().unwrap();
    assert_eq!(settings, explicit);
    assert_eq!(configuration.model, first.model);
    assert_eq!(configuration.reasoning_effort, first.reasoning_effort);
    assert_eq!(configuration.switches(), switches);
    app.save_prompt_refinement_settings(PromptRefinementSettings::default())
        .unwrap();
    assert!(matches!(
        app.prepare_refinement(),
        Err(WorkbenchError::InvalidInput(_))
    ));
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn run_admission_refuses_unsupported_inheritance_and_disabled_explicit_provider_before_execution() {
    let root = std::env::temp_dir().join(format!("peer-refinement-{}", uuid::Uuid::new_v4()));
    let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
    std::fs::create_dir(root.join("project")).unwrap();
    let project = app
        .add_project(
            root.join("project").to_str().unwrap(),
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
    let owner = DiscussionOwner::project(&project.project_id);
    app.save_inline_chat_defaults(InlineChatDefaults {
        model: crate::agent::ModelRef {
            provider: ProviderKind::ClaudeCode,
            model_id: "claude-model".into(),
        },
        reasoning_effort: "high".into(),
    })
    .unwrap();
    let error = app
        .refine_prompt(&owner, "Rewrite this.", &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message) if message.contains("Claude Code cannot refine")),
        "{error}"
    );
    app.save_provider_program(
        crate::agent::ProviderKind::Codex,
        crate::agent::ProviderProgram {
            enabled: false,
            executable_path: None,
        },
    )
    .unwrap();
    app.save_prompt_refinement_settings(PromptRefinementSettings {
        instructions: "Rewrite.".into(),
        model: ModelDefault::Explicit {
            selection: InlineChatDefaults {
                model: crate::agent::ModelRef::codex("explicit"),
                reasoning_effort: "low".into(),
            },
        },
    })
    .unwrap();
    let error = app
        .refine_prompt(&owner, "Rewrite this.", &Cancellation::new())
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message) if message.contains("Codex is turned off")),
        "{error}"
    );
    assert!(!root.join("state/prompt-refinements").exists());
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_legacy_settings_are_typed_errors_and_never_replaced() {
    let root = std::env::temp_dir().join(format!("peer-refinement-{}", uuid::Uuid::new_v4()));
    let app = Workbench::new(root.to_str().unwrap()).unwrap();
    let path = root.join(FILE_NAME);
    for invalid in [
        r#"{"version":1,"settings":{"instructions":"Rewrite."}}"#,
        r#"{"version":1,"settings":{"instructions":"Rewrite.","model":null,"unknown":true}}"#,
        r#"{"version":1,"settings":{"instructions":"Rewrite.","model":{"model":"a"}}}"#,
        r#"{"version":2,"settings":{"instructions":"Rewrite.","model":null}}"#,
        r#"{"version":2,"settings":{"instructions":"Rewrite.","model":{"kind":"inherit","selection":null}}}"#,
        r#"{"version":3,"settings":{"instructions":"Rewrite.","model":{"kind":"inherit"}}}"#,
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert!(matches!(
            app.prompt_refinement_settings(),
            Err(WorkbenchError::InvalidInput(_))
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
    }
    drop(app);
    std::fs::remove_dir_all(root).unwrap();
}

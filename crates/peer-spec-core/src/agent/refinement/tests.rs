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

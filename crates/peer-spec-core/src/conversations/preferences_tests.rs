//! The stored encoding of composer choices.
use super::*;

#[test]
fn the_recipient_is_stored_by_kind_and_round_trips() {
    for (to, kind) in [
        (ComposerRecipient::Chat, serde_json::json!({"kind": "chat"})),
        (
            ComposerRecipient::OwnAgent,
            serde_json::json!({"kind": "own_agent"}),
        ),
        (
            ComposerRecipient::PersonAgent {
                person_id: "anna".into(),
            },
            serde_json::json!({"kind": "person_agent", "person_id": "anna"}),
        ),
    ] {
        let preferences = ComposerPreferences {
            to,
            ..ComposerPreferences::default()
        };
        let stored = serde_json::to_value(&preferences).unwrap();
        assert_eq!(
            stored,
            serde_json::json!({"to": kind, "model": null, "mode": null,
                "specification_changes": null, "commands_allowed": false})
        );
        assert_eq!(
            serde_json::from_value::<ComposerPreferences>(stored).unwrap(),
            preferences
        );
    }
}

#[test]
fn a_missing_or_unknown_recipient_is_unreadable_not_a_default() {
    for stored in [
        r#"{"model":null}"#,
        r#"{"to":{"kind":"anyone"},"model":null}"#,
        r#"{"to":{"kind":"person_agent"},"model":null}"#,
        r#"{"mode":"comment","model":null}"#,
    ] {
        assert!(
            serde_json::from_str::<ComposerPreferences>(stored).is_err(),
            "{stored}"
        );
    }
}

#[test]
fn another_persons_agent_must_name_another_person() {
    for person_id in ["", crate::people::SELF_PERSON_ID] {
        let preferences = ComposerPreferences {
            to: ComposerRecipient::PersonAgent {
                person_id: person_id.into(),
            },
            ..ComposerPreferences::default()
        };
        assert!(matches!(
            preferences.validate(),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }
}

/// A discussion's own mode and specification changes stay its own: the Settings defaults new
/// discussions follow are unchanged. Allowing its commands sets only its flag.
#[test]
fn chosen_mode_and_specification_changes_stay_the_discussions_own() {
    let fixture = crate::review::test_support::ProposalFixture::new();
    let app = fixture.app();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    let choose = |mode: AgentMode, changes: SpecificationChanges| {
        app.save_composer_preferences(
            &draft.id,
            ComposerPreferences {
                to: ComposerRecipient::OwnAgent,
                mode: Some(mode),
                specification_changes: Some(changes),
                ..ComposerPreferences::default()
            },
        )
        .unwrap();
    };
    let discussion = || {
        for_conversation(
            &app.writer().unwrap().store.connection,
            &fixture.conversation_id,
        )
        .unwrap()
    };
    let defaults = || {
        (
            app.provider_mode(crate::agent::ProviderKind::Codex)
                .unwrap()
                .mode,
            app.default_specification_changes().unwrap(),
        )
    };
    choose(AgentMode::AutoReview, SpecificationChanges::ApplyDirectly);
    choose(AgentMode::FullAccess, SpecificationChanges::ApplyDirectly);
    assert_eq!(
        (discussion().mode, discussion().specification_changes),
        (
            Some(AgentMode::FullAccess),
            Some(SpecificationChanges::ApplyDirectly)
        )
    );
    assert_eq!(defaults(), (AgentMode::Ask, SpecificationChanges::Review));
    assert!(!discussion().commands_allowed);
    // Only an approval card turns the allowance on; a save may keep it or turn it off.
    assert!(matches!(
        app.save_composer_preferences(
            &draft.id,
            ComposerPreferences {
                to: ComposerRecipient::OwnAgent,
                mode: Some(AgentMode::FullAccess),
                commands_allowed: true,
                ..ComposerPreferences::default()
            },
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
    allow_commands(
        &app.writer().unwrap().store.connection,
        &fixture.conversation_id,
    )
    .unwrap();
    assert!(discussion().commands_allowed);
    assert_eq!(discussion().mode, Some(AgentMode::FullAccess));
}

/// A reply draft's row stores its choices in the current encoding, not the column default: the
/// discussion's choices win while it is open, but the row must read on its own.
#[test]
fn a_new_reply_draft_stores_readable_choices() {
    let fixture = crate::review::test_support::ProposalFixture::new();
    let app = fixture.app();
    let draft = app
        .start_reply_draft(&fixture.conversation_id, &uuid::Uuid::new_v4().to_string())
        .unwrap();
    app.save_draft(&draft.id, draft.revision, &draft.title, "A reply")
        .unwrap();
    let stored: ComposerPreferences = fixture
        .database()
        .query_row(
            "SELECT composer_preferences FROM drafts WHERE id=?1 AND conversation_id IS NOT NULL",
            [&draft.id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, draft.composer_preferences);
}

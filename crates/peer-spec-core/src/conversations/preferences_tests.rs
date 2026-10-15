//! The stored encoding of composer choices.
use super::*;

#[test]
fn stored_choices_without_a_request_action_read_as_ask() {
    let stored = r#"{"mode":"comment","model":null,"automatically_apply_edits":true}"#;
    let preferences: ComposerPreferences = serde_json::from_str(stored).unwrap();
    assert_eq!(preferences.request_action, None);
    assert_eq!(preferences.automatically_apply_edits, Some(true));
}

#[test]
fn a_request_action_round_trips() {
    let preferences = ComposerPreferences {
        request_action: Some(AddressedAction::Edit),
        ..ComposerPreferences::default()
    };
    let stored = serde_json::to_string(&preferences).unwrap();
    assert_eq!(
        stored,
        r#"{"mode":"comment","model":null,"automatically_apply_edits":null,"request_action":"edit"}"#
    );
    assert_eq!(
        serde_json::from_str::<ComposerPreferences>(&stored).unwrap(),
        preferences
    );
}

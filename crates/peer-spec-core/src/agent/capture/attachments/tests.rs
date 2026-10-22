//! Delivery of attached files to a turn: the copies in the capture, the context entries that list
//! them, the images a provider is given and what a fresh context says about earlier files.
use super::*;
use crate::agent::continuity::Continuation;
use crate::agent::providers::EditingMeans;
use crate::agent::{AgentActionIntent, AgentConfiguration};
use crate::review::test_support::ProposalFixture;
use crate::{Cancellation, Workbench, WorkbenchError};

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A PNG with the header of a `width` × `height` image (the core reads sizes from headers).
pub(in crate::agent) fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0x12, 0x34, 0x56, 0x78]);
    bytes
}

/// Posts a reply with `text` (blank: attachments only) and `files` (name and bytes) in the
/// fixture's discussion; returns the message's id.
pub(in crate::agent) fn post(
    app: &Workbench,
    fixture: &ProposalFixture,
    text: &str,
    files: &[(&str, &[u8])],
) -> String {
    let mut draft = app
        .start_reply_draft(&fixture.conversation_id, &id())
        .unwrap();
    for (name, bytes) in files {
        draft = app
            .add_draft_attachment(&draft.id, draft.revision, name, bytes)
            .unwrap();
    }
    if !text.is_empty() {
        draft = app
            .save_draft(&draft.id, draft.revision, &draft.title, text)
            .unwrap();
    }
    app.submit_message(&draft.id, draft.revision, &id())
        .unwrap()
        .message_id
}

fn configuration() -> AgentConfiguration {
    AgentConfiguration {
        executable_path: "/unused".into(),
        model: crate::agent::ModelRef::codex("fixture"),
        reasoning_effort: "high".into(),
        mcp_servers_enabled: true,
        plugins_enabled: true,
        skills_enabled: true,
        debug_diagnostics: false,
    }
}

/// The built capture of an Ask triggered by `trigger`, its turn context not written yet.
fn built(app: &Workbench, fixture: &ProposalFixture, trigger: &str) -> Capture {
    let version = app
        .read_conversation(&fixture.conversation_id)
        .unwrap()
        .message_version;
    let frozen = super::super::freeze(
        &app.writer().unwrap(),
        &fixture.conversation_id,
        version,
        &configuration(),
        None,
        (AgentActionIntent::Answer, trigger),
    )
    .unwrap();
    super::super::build(
        &fixture.root.join("state"),
        &id(),
        frozen,
        None,
        &Cancellation::new(),
        &|| Ok(()),
    )
    .unwrap()
}

/// The capture of an Ask triggered by `trigger`, its turn context written against `received`
/// (the messages the context already holds; none: a fresh context).
fn capture_for(
    app: &Workbench,
    fixture: &ProposalFixture,
    trigger: &str,
    received: &[(&str, i64)],
) -> Capture {
    let capture = built(app, fixture, trigger);
    capture
        .write_turn_context(
            &Continuation {
                sent_messages: serde_json::json!(received),
                ..Continuation::new_context()
            },
            !received.is_empty(),
            true,
            &[],
        )
        .unwrap();
    capture
}

fn listed(context: &serde_json::Value, entry: &str) -> serde_json::Value {
    assert_eq!(context[entry]["kind"], "untrusted", "{entry}");
    serde_json::from_str(context[entry]["value"].as_str().unwrap()).unwrap()
}

#[test]
fn the_triggering_messages_files_are_copied_listed_and_its_images_become_input() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let shot = png(640, 480);
    let trigger = post(
        &app,
        &fixture,
        "See the failure",
        &[("shot.png", &shot), ("run.log", b"line 1\n")],
    );
    let capture = capture_for(&app, &fixture, &trigger, &[]);
    let folder = capture.attachments_directory();
    assert_eq!(std::fs::read(folder.join("1-shot.png")).unwrap(), shot);
    assert_eq!(
        std::fs::read(folder.join("2-run.log")).unwrap(),
        b"line 1\n"
    );

    // Only the image is provider input; the other file is only listed.
    assert_eq!(
        capture.image_inputs().unwrap(),
        vec![ImageInput {
            path: folder.join("1-shot.png"),
            media_type: "image/png".into(),
            name: "shot.png".into(),
        }]
    );
    let context = capture
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    assert_eq!(
        listed(&context, "peerspec_attachments"),
        serde_json::json!([
            {"name": "shot.png", "type": "image/png", "size": shot.len(),
             "path": folder.join("1-shot.png")},
            {"name": "run.log", "type": "text/plain", "size": 7,
             "path": folder.join("2-run.log")},
        ])
    );
    // The trigger is not repeated among the discussion's other messages.
    assert!(
        context.get("peerspec_discussion").is_none_or(|discussion| {
            !discussion["value"].as_str().unwrap().contains("shot.png")
        })
    );

    // The frozen manifest lists the files; the turn context records the copies.
    let frozen: serde_json::Value =
        serde_json::from_slice(&std::fs::read(capture.directory.join("context.json")).unwrap())
            .unwrap();
    let message = frozen["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == trigger)
        .unwrap();
    assert_eq!(message["attachments"][0]["name"], "shot.png");
    assert_eq!(message["attachments"][1]["name"], "run.log");
    let turn: serde_json::Value = serde_json::from_slice(
        &std::fs::read(capture.directory.join("turn-context.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(turn["turn_files"][1]["path"], "2-run.log");
}

#[test]
fn a_message_of_only_attachments_is_a_turn_with_its_files() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let trigger = post(&app, &fixture, "", &[("notes.md", b"# Notes")]);
    let capture = capture_for(&app, &fixture, &trigger, &[]);
    assert!(capture.image_inputs().unwrap().is_empty());
    let context = capture
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    assert_eq!(
        listed(&context, "peerspec_attachments")[0]["name"],
        "notes.md"
    );
}

#[test]
fn a_fresh_context_lists_earlier_files_with_paths_and_never_sends_their_images_again() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let earlier = post(
        &app,
        &fixture,
        "This is the layout",
        &[("layout.png", &png(300, 200))],
    );
    let trigger = post(&app, &fixture, "And now?", &[]);
    let capture = capture_for(&app, &fixture, &trigger, &[]);
    assert!(capture.image_inputs().unwrap().is_empty());
    let copy = capture
        .attachments_directory()
        .join(format!("earlier/{earlier}/1-layout.png"));
    assert_eq!(std::fs::read(&copy).unwrap(), png(300, 200));
    let context = capture
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    assert!(context.get("peerspec_attachments").is_none());
    let discussion = listed(&context, "peerspec_discussion");
    let entry = discussion
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["body"] == "This is the layout")
        .unwrap();
    assert_eq!(
        entry["attachments"],
        serde_json::json!([{"name": "layout.png", "type": "image/png",
            "size": png(300, 200).len(), "path": copy}])
    );

    // A context that already holds the earlier message neither lists nor copies its files.
    let held = capture_for(&app, &fixture, &trigger, &[(earlier.as_str(), 1)]);
    assert!(
        !held
            .attachments_directory()
            .join(format!("earlier/{earlier}"))
            .exists()
    );
    let context = held
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    assert!(context.get("peerspec_discussion").is_none_or(|discussion| {
        !discussion["value"].as_str().unwrap().contains("layout.png")
    }));
}

#[test]
fn a_stored_file_that_no_longer_matches_its_record_stops_the_turn() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let trigger = post(&app, &fixture, "Look", &[("a.txt", b"original")]);
    let object = crate::storage::object_path(
        &fixture.root.join("state"),
        &crate::files::digest(b"original"),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&object).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&object, permissions).unwrap();
    std::fs::write(&object, b"tampered").unwrap();
    let capture = built(&app, &fixture, &trigger);
    let error = capture
        .write_turn_context(&Continuation::new_context(), false, true, &[])
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::RecoveryRequired(_)),
        "{error}"
    );
    assert!(!capture.attachments_directory().join("1-a.txt").exists());
}

#[test]
fn copy_names_keep_the_extension_within_the_name_limit() {
    assert_eq!(file_name(0, "shot.png"), "1-shot.png");
    assert_eq!(file_name(9, "a b.pdf"), "10-a b.pdf");
    let long = format!("{}.png", "é".repeat(200));
    let named = file_name(11, &long);
    assert!(named.len() <= MAX_FILE_NAME_BYTES, "{}", named.len());
    assert!(named.starts_with("12-é"));
    assert!(named.ends_with(".png"));
}

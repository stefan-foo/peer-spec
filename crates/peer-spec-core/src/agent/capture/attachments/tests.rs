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

/// The screen of the picture [`post_design_request`] attaches.
pub(in crate::agent) const PICTURED_SCREEN: &str = "screens/home.html";
/// What the context says of the screen whose capture failed in [`post_design_request`].
pub(in crate::agent) const NO_PICTURE: &str =
    "No picture of screens/menu.html: The window was minimised.";

/// Posts a design request in the fixture's discussion as `submit_design_request` stores one
/// (SPEC-024 D53): a reply with the person's own `files`, then `picture` as its attachment
/// `screen-1.png` recorded in `design_pictures` for [`PICTURED_SCREEN`], and a failed capture of
/// `screens/menu.html`. The request names no place, which the pictures do not need. Returns the
/// message's id.
pub(in crate::agent) fn post_design_request(
    app: &Workbench,
    fixture: &ProposalFixture,
    files: &[(&str, &[u8])],
    picture: &[u8],
) -> String {
    let mut attached = files.to_vec();
    attached.push(("screen-1.png", picture));
    let message = post(app, fixture, "Make the price the hero", &attached);
    let writer = app.writer().unwrap();
    let connection = &writer.store.connection;
    connection
        .execute(
            "INSERT INTO design_requests(message_id,relative_path,action,viewport_width,
                 viewport_height,blocked,loaded_paths)
             VALUES(?1,?2,'Describe',393,852,'[]','[]')",
            rusqlite::params![message, PICTURED_SCREEN],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO design_pictures(message_id,ordinal,role,screen_path,attachment_ordinal)
             VALUES(?1,1,'Request',?2,?3)",
            rusqlite::params![message, PICTURED_SCREEN, files.len() as i64],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO design_pictures(message_id,ordinal,role,screen_path,no_picture_reason)
             VALUES(?1,2,'Request','screens/menu.html','The window was minimised.')",
            [&message],
        )
        .unwrap();
    message
}

/// The `peerspec_design_request` entry a provider's prompt `text` carries as a tagged context
/// block; `None` when it carries none.
pub(in crate::agent) fn design_entry(text: &str) -> Option<serde_json::Value> {
    let open = "<peerspec_design_request kind=\"untrusted\">\n";
    let start = text.find(open)? + open.len();
    let end = start + text[start..].find("\n</peerspec_design_request>")?;
    Some(serde_json::from_str(&text[start..end]).unwrap())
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
            crate::agent::InputSupport::Supported,
        )
        .unwrap();
    capture
}

fn listed(context: &serde_json::Value, entry: &str) -> serde_json::Value {
    assert_eq!(context[entry]["kind"], "untrusted", "{entry}");
    serde_json::from_str(context[entry]["value"].as_str().unwrap()).unwrap()
}

#[test]
fn steering_attachments_are_verified_listed_and_images_are_input() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let shot = png(64, 64);
    post(
        &app,
        &fixture,
        "Look",
        &[("shot.png", &shot), ("notes.md", b"# Notes")],
    );
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let destination = fixture.root.join("granted").join("steering").join(id());
    let prepared = prepare_steering(
        app.core.directory(),
        &destination,
        "Look",
        &message.attachments,
    )
    .unwrap();
    assert!(prepared.text.starts_with("Look\n\n<peerspec_attachments"));
    let entry = prepared
        .text
        .split_once("kind=\"untrusted\">\n")
        .unwrap()
        .1
        .split_once("\n</")
        .unwrap()
        .0;
    let described: Value = serde_json::from_str(entry).unwrap();
    assert_eq!(
        described[1]["path"],
        json!(destination.join("attachments").join("2-notes.md"))
    );
    assert_eq!(
        std::fs::read(destination.join("attachments/2-notes.md")).unwrap(),
        b"# Notes"
    );
    assert_eq!(
        prepared.images,
        vec![ImageInput {
            path: destination.join("attachments").join("1-shot.png"),
            media_type: "image/png".into(),
            name: "shot.png".into(),
        }]
    );
    assert_eq!(std::fs::read(&prepared.images[0].path).unwrap(), shot);
}

#[test]
fn steering_attachment_descriptions_obey_the_complete_text_limit() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    post(&app, &fixture, "Look", &[("notes.txt", b"file")]);
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let destination = fixture.root.join("steering").join(id());
    let body = "x".repeat(256 * 1024);
    assert!(prepare_steering(app.core.directory(), &destination, &body, &[]).is_ok());
    assert!(matches!(
        prepare_steering(
            app.core.directory(),
            &destination,
            &body,
            &message.attachments
        ),
        Err(WorkbenchError::Limit(_))
    ));
    assert!(
        prepare_steering(
            app.core.directory(),
            &fixture.root.join("steering").join(id()),
            "Look",
            &message.attachments
        )
        .is_ok()
    );
}

#[test]
fn steering_attachment_corruption_refuses_delivery_and_missing_files_stay_explicit() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    post(&app, &fixture, "Look", &[("notes.txt", b"original")]);
    let message = app
        .latest_human_message(&fixture.conversation_id)
        .unwrap()
        .unwrap();
    let object =
        crate::storage::object_path(app.core.directory(), &message.attachments[0].digest).unwrap();
    let mut permissions = std::fs::metadata(&object).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&object, permissions).unwrap();
    std::fs::write(&object, b"tampered").unwrap();
    let destination = fixture.root.join("granted").join(id());
    assert!(matches!(
        prepare_steering(
            app.core.directory(),
            &destination,
            "Look",
            &message.attachments
        ),
        Err(WorkbenchError::RecoveryRequired(_))
    ));
    assert!(!destination.join("attachments/1-notes.txt").exists());
    std::fs::remove_file(&object).unwrap();
    let missing = prepare_steering(
        app.core.directory(),
        &destination,
        "Look",
        &message.attachments,
    )
    .unwrap();
    assert!(missing.text.contains("notes.txt"));
    assert!(!missing.text.contains("\"path\""));
    assert!(missing.images.is_empty());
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
        .write_turn_context(
            &Continuation::new_context(),
            false,
            true,
            &[],
            crate::agent::InputSupport::Supported,
        )
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::RecoveryRequired(_)),
        "{error}"
    );
    assert!(!capture.attachments_directory().join("1-a.txt").exists());
}

/// SPEC-024 REQ-184: a design request's pictures are image input only for a model whose image
/// input is `Supported`; otherwise the request's entry names them by path with
/// `given_as_image: false`. The person's own image is input either way (a model that cannot read
/// it refuses the turn, which `images_pending` decides without the pictures).
#[test]
fn design_pictures_are_image_input_only_for_a_model_that_reads_images() {
    use crate::agent::InputSupport;
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let own = png(320, 200);
    let picture = png(393, 852);
    let trigger = post_design_request(&app, &fixture, &[("own.png", &own)], &picture);
    for (support, as_images) in [
        (InputSupport::Supported, true),
        (InputSupport::Unsupported, false),
        (InputSupport::Unknown, false),
    ] {
        let capture = built(&app, &fixture, &trigger);
        assert!(capture.images_pending && capture.design_pictures_pending);
        capture
            .write_turn_context(&Continuation::new_context(), false, true, &[], support)
            .unwrap();
        let folder = capture.attachments_directory();
        assert_eq!(
            std::fs::read(folder.join("2-screen-1.png")).unwrap(),
            picture
        );
        let inputs: Vec<_> = capture
            .image_inputs()
            .unwrap()
            .into_iter()
            .map(|image| image.name)
            .collect();
        let expected: &[&str] = if as_images {
            &["own.png", "screen-1.png"]
        } else {
            &["own.png"]
        };
        assert_eq!(inputs, expected, "{support:?}");
        let context = capture
            .additional_context(EditingMeans::ConfinedCommands, None)
            .unwrap();
        let request = listed(&context, "peerspec_design_request");
        assert_eq!(
            request["images"],
            serde_json::json!([{"path": folder.join("2-screen-1.png"),
                "screen": PICTURED_SCREEN, "role": "Request",
                "shows": "the screen with numbered places and previews",
                "given_as_image": as_images}]),
            "{support:?}"
        );
        assert_eq!(request["missing_pictures"], serde_json::json!([NO_PICTURE]));
    }

    // A request with only its pictures holds no image of the person's own: nothing to refuse.
    let pictures_only = post_design_request(&app, &fixture, &[], &picture);
    let capture = built(&app, &fixture, &pictures_only);
    assert!(!capture.images_pending && capture.design_pictures_pending);
}

/// SPEC-024 REQ-184.3: the next turn of the context gives the pictures neither as images nor in a
/// request entry; they belong to the request's turn only.
#[test]
fn design_pictures_are_not_given_again_on_the_next_turn() {
    let fixture = ProposalFixture::new();
    let app = fixture.app();
    let request = post_design_request(&app, &fixture, &[], &png(393, 852));
    let first = capture_for(&app, &fixture, &request, &[]);
    assert_eq!(first.image_inputs().unwrap().len(), 1);
    let follow_up = post(&app, &fixture, "Now smaller", &[]);
    let next = capture_for(&app, &fixture, &follow_up, &[(request.as_str(), 1)]);
    assert!(!next.design_pictures_pending);
    assert!(next.image_inputs().unwrap().is_empty());
    let context = next
        .additional_context(EditingMeans::ConfinedCommands, None)
        .unwrap();
    assert!(context.get("peerspec_design_request").is_none());
    assert!(!next.attachments_directory().join("earlier").exists());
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

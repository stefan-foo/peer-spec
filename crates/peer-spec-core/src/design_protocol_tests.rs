//! The design protocol's generated file, envelope checks, limits and key rules (D50).
use super::*;
use std::path::PathBuf;

const UPDATE_VARIABLE: &str = "PEER_SPEC_UPDATE_DESIGN_PROTOCOL";

fn checked_in_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../renderer/design/protocol.json")
}

/// Fails with the expected content when `renderer/design/protocol.json` differs from the
/// constants. With `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1` it rewrites the file instead.
#[test]
fn checked_in_protocol_matches_the_constants() {
    let expected = document();
    let path = checked_in_path();
    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        std::fs::create_dir_all(path.parent().expect("a parent folder"))
            .expect("renderer/design is creatable");
        std::fs::write(&path, &expected).expect("renderer/design/protocol.json is writable");
        return;
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        actual == expected,
        "renderer/design/protocol.json differs from the constants in design_protocol.rs. Regenerate it with \
         `{UPDATE_VARIABLE}=1 pwsh scripts/test-core.ps1 -p peer-spec-core -- design_protocol`. Expected content:\n{expected}"
    );
}

#[test]
fn every_limit_and_record_a_field_names_is_declared() {
    let fields = MESSAGES
        .iter()
        .flat_map(|message| message.fields)
        .chain(RECORDS.iter().flat_map(|record| record.fields));
    for field in fields {
        if let Some(name) = field.limit {
            assert!(LIMITS.iter().any(|(limit, _)| *limit == name), "{name}");
        }
        if let Kind::Records(record) = field.kind {
            assert!(
                RECORDS.iter().any(|candidate| candidate.name == record),
                "{record}"
            );
        }
    }
}

fn envelope(name: &str, payload: Value) -> Value {
    json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload })
}

fn key(key: &str, shift: bool, alt: bool, control: bool, meta: bool) -> Value {
    envelope(
        "key",
        json!({ "key": key, "code": "", "shift": shift, "alt": alt, "control": control, "meta": meta }),
    )
}

fn reason(message: FrameMessage) -> String {
    match message {
        FrameMessage::Rejected { reason, .. } => reason,
        other => panic!("expected a rejection, got {other:?}"),
    }
}

#[test]
fn envelopes_that_break_the_protocol_are_rejected_with_a_reason() {
    let ready = json!({ "viewID": "a".repeat(32), "width": 10, "height": 20, "fontsReady": true });
    for (envelope, expected) in [
        (json!("ready"), "it is not an object"),
        (
            json!({ "peerSpecProtocol": 2, "kind": "message", "name": "ready", "payload": ready }),
            "it does not carry peerSpecProtocol 1",
        ),
        (
            json!({ "peerSpecProtocol": 1, "kind": "call", "name": "ready", "payload": ready }),
            "its kind is not \"message\"",
        ),
        (
            json!({ "peerSpecProtocol": 1, "kind": "message", "name": "ready", "payload": ready, "extra": 1 }),
            "it has the unknown field \"extra\"",
        ),
        (
            envelope("pick", json!({})),
            "it is not defined in the design protocol",
        ),
        (envelope("ready", json!([])), "its payload is not an object"),
        (
            envelope(
                "ready",
                json!({ "viewID": "a".repeat(32), "width": 10, "height": 20 }),
            ),
            "fontsReady is missing",
        ),
        (
            envelope(
                "ready",
                json!({ "viewID": "a".repeat(32), "width": 10, "height": 20, "fontsReady": true, "x": 1 }),
            ),
            "it has the unknown field \"x\"",
        ),
    ] {
        assert_eq!(reason(parse_frame_message(&envelope, false)), expected);
    }
}

#[test]
fn a_ready_message_carries_its_view_and_a_bounded_document_size() {
    assert_eq!(
        parse_frame_message(
            &envelope(
                "ready",
                json!({ "viewID": "b".repeat(32), "width": 1280.5, "height": 3000, "fontsReady": false })
            ),
            false
        ),
        FrameMessage::Ready {
            view_id: "b".repeat(32),
            width: 1280.5,
            height: 3000.0,
            fonts_ready: false,
        }
    );
    for (payload, expected) in [
        (
            json!({ "viewID": "b".repeat(31), "width": 1, "height": 1, "fontsReady": true }),
            "viewID is not 32 bytes long",
        ),
        (
            json!({ "viewID": "b".repeat(32), "width": -1, "height": 1, "fontsReady": true }),
            "width is -1, less than 0",
        ),
        (
            json!({ "viewID": "b".repeat(32), "width": 1, "height": 1_000_001, "fontsReady": true }),
            "height is 1000001, beyond 1000000",
        ),
        (
            json!({ "viewID": "b".repeat(32), "width": "1", "height": 1, "fontsReady": true }),
            "width is not a finite number",
        ),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope("ready", payload), false)),
            expected
        );
    }
}

#[test]
fn blocked_reports_and_links_are_bounded() {
    let entry = json!({ "kind": "script", "url": "https://evil.example/x.js", "directive": "script-src-elem" });
    assert_eq!(
        parse_frame_message(&envelope("blocked", json!({ "entries": [entry] })), false),
        FrameMessage::Blocked(vec![ReportedBlock {
            kind: "script".into(),
            url: "https://evil.example/x.js".into(),
            directive: "script-src-elem".into(),
        }])
    );
    let too_many = vec![entry.clone(); 51];
    assert_eq!(
        reason(parse_frame_message(
            &envelope("blocked", json!({ "entries": too_many })),
            false
        )),
        "entries has 51 items, more than 50"
    );
    let long_url = format!("https://example.com/{}", "a".repeat(2_048));
    assert_eq!(
        reason(parse_frame_message(
            &envelope(
                "blocked",
                json!({ "entries": [{ "kind": "script", "url": long_url, "directive": "script-src" }] })
            ),
            false
        )),
        format!("entries: url is {} bytes, more than 2048", long_url.len())
    );
    assert_eq!(
        reason(parse_frame_message(
            &envelope(
                "blocked",
                json!({ "entries": [{ "kind": "plugin", "url": "", "directive": "object-src" }] })
            ),
            false
        )),
        format!("entries: kind is not one of {}", BLOCKED_KINDS.join(", "))
    );
    assert_eq!(
        parse_frame_message(
            &envelope("link", json!({ "url": "/v/next.html", "kind": "design" })),
            false
        ),
        FrameMessage::Link {
            url: "/v/next.html".into(),
            kind: "design".into(),
        }
    );
    assert_eq!(
        reason(parse_frame_message(
            &envelope("link", json!({ "url": long_url, "kind": "other" })),
            false
        )),
        format!("url is {} bytes, more than 2048", long_url.len())
    );
    assert_eq!(
        reason(parse_frame_message(
            &envelope("link", json!({ "url": "x", "kind": "window" })),
            false
        )),
        "kind is not one of fragment, design, other"
    );
}

/// D50: a design's scripts can forge what the frame sends, so keys that write are dropped
/// whatever else is pressed, also while a tool is active.
#[test]
fn keys_that_write_are_dropped_even_with_a_tool_active() {
    for (pressed, shift, alt, control, meta) in [
        ("Delete", false, false, false, false),
        ("Backspace", false, false, false, false),
        ("d", false, false, true, false),
        ("d", false, false, false, true),
        ("z", false, false, true, false),
        ("z", false, false, false, true),
        ("Z", true, false, true, false),
        ("z", true, false, false, true),
        ("y", false, false, true, false),
        ("ArrowUp", false, true, false, false),
        ("ArrowDown", false, true, false, false),
    ] {
        for tool_active in [false, true] {
            assert!(
                matches!(
                    parse_frame_message(&key(pressed, shift, alt, control, meta), tool_active),
                    FrameMessage::Dropped { ref name, .. } if name == "key"
                ),
                "{pressed} shift={shift} alt={alt} control={control} meta={meta}"
            );
        }
    }
}

#[test]
fn escape_f6_f11_and_shortcuts_are_forwarded_and_tool_keys_only_with_a_tool() {
    for (pressed, shift, control, meta) in [
        ("Escape", false, false, false),
        ("F6", false, false, false),
        ("F6", true, false, false),
        ("F11", false, false, false),
        ("\\", false, true, false),
        ("\\", false, false, true),
        ("H", true, true, false),
        ("j", false, true, false),
        ("p", false, false, true),
    ] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, false, control, meta), false),
                FrameMessage::Key(_)
            ),
            "{pressed}"
        );
    }
    for tool in TOOL_KEYS {
        assert_eq!(
            reason(parse_frame_message(
                &key(tool, false, false, false, false),
                false
            )),
            "tool keys are forwarded only while a tool is active",
            "{tool}"
        );
        assert!(matches!(
            parse_frame_message(&key(tool, false, false, false, false), true),
            FrameMessage::Key(_)
        ));
    }
    for (pressed, shift, alt) in [
        ("a", false, false),
        ("Escape", true, false),
        ("F11", false, true),
        ("ArrowLeft", false, true),
        ("Tab", false, false),
    ] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, alt, false, false), true),
                FrameMessage::Rejected { .. }
            ),
            "{pressed}"
        );
    }
}

#[test]
fn only_web_links_open_in_the_browser() {
    assert_eq!(
        web_link("https://example.com/a?b#c"),
        Some("https://example.com/a?b#c")
    );
    assert_eq!(web_link("HTTP://example.com"), Some("HTTP://example.com"));
    for refused in [
        "mailto:a@example.com",
        "javascript:alert(1)",
        "file:///C:/x",
        "https://user@example.com",
        "peerspec-design://localhost/x",
    ] {
        assert_eq!(web_link(refused), None, "{refused}");
    }
}

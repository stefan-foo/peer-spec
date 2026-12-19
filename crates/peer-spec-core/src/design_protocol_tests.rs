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
        .chain(HOST_MESSAGES)
        .flat_map(|message| message.fields)
        .chain(RECORDS.iter().flat_map(|record| record.fields));
    for field in fields {
        if let Some(name) = field.limit {
            assert!(LIMITS.iter().any(|(limit, _)| *limit == name), "{name}");
        }
        if let Kind::Records(record) | Kind::Record(record) = field.kind {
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
            envelope("select", json!({})),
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
    // A design chooses unknown names; the reason carries at most 64 bytes of one.
    let long = "é".repeat(1_000);
    let mut envelope = envelope("clear", json!({ "shift": true }));
    envelope["payload"][long.as_str()] = json!(1);
    assert_eq!(
        reason(parse_frame_message(&envelope, false)),
        format!("it has the unknown field \"{}\"…", "é".repeat(32))
    );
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

/// A design's scripts can forge keys, so Quit and the shortcuts that open a dialog (Add project…,
/// Add specification…, Join shared specification…, Rename project…, Settings…) are dropped.
#[test]
fn quit_and_dialog_shortcuts_are_dropped() {
    for (pressed, shift, control, meta) in [
        ("q", false, true, false),
        ("q", false, false, true),
        ("Q", false, true, false),
        ("n", false, true, false),
        (",", false, false, true),
        ("O", true, true, false),
        ("J", true, false, true),
        ("R", true, true, false),
    ] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, false, control, meta), false),
                FrameMessage::Dropped { ref name, .. } if name == "key"
            ),
            "{pressed} shift={shift}"
        );
    }
    // The same letters without a dialog shortcut's modifiers still reach the app.
    for (pressed, shift) in [("r", false), ("N", true), ("j", false)] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, false, true, false), false),
                FrameMessage::Key(_)
            ),
            "{pressed} shift={shift}"
        );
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
        ("C", true, true, false),
        ("v", true, false, true),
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
        ("q", false, false),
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
fn primary_shortcuts_pass_only_as_the_probe_forwards_them() {
    for (pressed, shift, control, meta) in [
        // The editing keys the frame keeps.
        ("a", false, true, false),
        ("c", false, true, false),
        ("v", false, false, true),
        ("x", false, true, false),
        // Not single characters.
        ("ArrowLeft", false, true, false),
        ("Enter", false, true, false),
        ("F5", false, false, true),
        ("Tab", true, true, false),
        ("Unidentified", false, true, false),
    ] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, false, control, meta), true),
                FrameMessage::Rejected { .. }
            ),
            "{pressed} shift={shift} control={control} meta={meta}"
        );
    }
    // Tool keys pass only without modifiers.
    for (pressed, shift, alt) in [
        ("v", true, false),
        ("Enter", true, false),
        ("r", false, true),
    ] {
        assert!(
            matches!(
                parse_frame_message(&key(pressed, shift, alt, false, false), true),
                FrameMessage::Rejected { .. }
            ),
            "{pressed} shift={shift} alt={alt}"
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

fn bounds() -> Value {
    json!({ "x": 10, "y": -20.5, "width": 120, "height": 44 })
}

fn styles() -> Value {
    json!({
        "fontFamily": "\"Inter Tight\", sans-serif", "fontSize": "16px", "fontWeight": "600",
        "lineHeight": "24px", "color": "rgb(0, 0, 0)", "backgroundColor": "rgba(0, 0, 0, 0)",
        "display": "flex", "width": "120px", "height": "44px", "margin": "0px",
        "padding": "8px 16px", "gap": "normal", "borderRadius": "8px",
    })
}

fn pick(change: impl FnOnce(&mut Map<String, Value>)) -> Value {
    let mut payload = json!({
        "offset": 120, "reason": "own",
        "path": [
            { "tag": "html", "id": "", "classes": "" },
            { "tag": "body", "id": "", "classes": "" },
            { "tag": "button", "id": "pay", "classes": "primary  wide" },
        ],
        "text": "Pay €128.40", "bounds": bounds(), "styles": styles(),
        "role": "button", "name": "Pay €128.40", "shift": false, "content": "Pay €128.40",
        "double": false, "component": null,
    });
    change(payload.as_object_mut().expect("an object"));
    envelope("pick", payload)
}

#[test]
fn a_pick_carries_its_place_path_text_styles_role_and_name() {
    let FrameMessage::Pick(reported) = parse_frame_message(&pick(|_| {}), false) else {
        panic!("a well-formed pick parses");
    };
    assert_eq!(reported.offset, 120);
    assert_eq!(reported.reason, PlaceReason::Own);
    assert_eq!(
        reported.path[2],
        PathStep {
            tag: "button".into(),
            id: Some("pay".into()),
            classes: vec!["primary".into(), "wide".into()],
        }
    );
    assert_eq!(reported.path[0].id, None);
    assert_eq!(reported.styles.font_family, "\"Inter Tight\", sans-serif");
    assert_eq!(reported.styles.border_radius, "8px");
    assert_eq!(reported.content.as_deref(), Some("Pay €128.40"));
    assert!(!reported.double);
    assert_eq!(
        reported.bounds,
        DesignBounds {
            x: 10.0,
            y: -20.5,
            width: 120.0,
            height: 44.0,
        }
    );
    // 200 characters of several bytes each are within the excerpt limit.
    let FrameMessage::Pick(reported) = parse_frame_message(
        &pick(|payload| {
            payload.insert("text".into(), json!("€".repeat(200)));
            payload.insert("reason".into(), json!("scriptMade"));
            payload.insert("offset".into(), json!(120.0));
        }),
        false,
    ) else {
        panic!("a pick with a long excerpt parses");
    };
    assert_eq!(reported.reason, PlaceReason::ScriptMade);
    assert_eq!(reported.offset, 120);
}

type PickChange = Box<dyn FnOnce(&mut Map<String, Value>)>;

fn set(field: &'static str, value: Value) -> PickChange {
    Box::new(move |payload| {
        payload.insert(field.into(), value);
    })
}

fn set_style(property: &'static str, value: Option<Value>) -> PickChange {
    Box::new(move |payload| {
        let styles = payload["styles"].as_object_mut().expect("styles");
        match value {
            Some(value) => styles.insert(property.into(), value),
            None => styles.remove(property),
        };
    })
}

#[test]
fn picks_out_of_bounds_or_with_unknown_fields_are_rejected() {
    let step = json!({ "tag": "div", "id": "", "classes": "" });
    let cases: Vec<(PickChange, String)> = vec![
        (
            set("offset", json!(120.5)),
            "offset is 120.5, not a whole number".into(),
        ),
        (set("offset", json!(-1)), "offset is -1, less than 0".into()),
        (
            set("offset", json!(TEXT_LIMIT + 1)),
            format!("offset is {}, beyond {TEXT_LIMIT}", TEXT_LIMIT + 1),
        ),
        (
            set("offset", Value::Null),
            "offset is not a finite number".into(),
        ),
        (
            set("reason", json!("guessed")),
            "reason is not one of own, scriptMade, browserAdded".into(),
        ),
        (
            set("path", json!(vec![step; 33])),
            "path has 33 items, more than 32".into(),
        ),
        (set("path", json!([])), "path has no steps".into()),
        (
            set(
                "path",
                json!([{ "tag": "div", "id": "", "classes": "", "style": "x" }]),
            ),
            "path: it has the unknown field \"style\"".into(),
        ),
        (
            set(
                "path",
                json!([{ "tag": "div", "id": "a".repeat(257), "classes": "" }]),
            ),
            "path: id is 257 bytes, more than 256".into(),
        ),
        (
            set("text", json!("a".repeat(201))),
            "text is 201 characters, more than 200".into(),
        ),
        (
            set("name", json!("é".repeat(201))),
            "name is 201 characters, more than 200".into(),
        ),
        (
            set("role", json!("button\"><img")),
            "role is not a role name".into(),
        ),
        (set("bounds", Value::Null), "bounds is not an object".into()),
        (
            set(
                "bounds",
                json!({ "x": 0, "y": 0, "width": -1, "height": 1 }),
            ),
            "bounds: width is -1, less than 0".into(),
        ),
        (
            set_style("zIndex", Some(json!("9"))),
            "styles: it has the unknown field \"zIndex\"".into(),
        ),
        (set_style("gap", None), "styles: gap is missing".into()),
        (
            set_style("color", Some(json!("a".repeat(201)))),
            "styles: color is 201 bytes, more than 200".into(),
        ),
        (
            set("tool", json!("select")),
            "it has the unknown field \"tool\"".into(),
        ),
    ];
    for (change, expected) in cases {
        assert_eq!(reason(parse_frame_message(&pick(change), false)), expected);
    }
}

#[test]
fn a_pick_reason_must_fit_its_place() {
    let reported = |reason: &str, clicked: &str| {
        let FrameMessage::Pick(reported) = parse_frame_message(
            &pick(|payload| {
                payload.insert("reason".into(), json!(reason));
                payload.insert(
                    "path".into(),
                    json!([{ "tag": clicked, "id": "", "classes": "" }]),
                );
            }),
            false,
        ) else {
            panic!("the pick parses");
        };
        *reported
    };
    let own = reported("own", "BUTTON").checked("button", false).unwrap();
    assert_eq!((own.tag.as_str(), own.reason), ("button", PlaceReason::Own));
    assert!(reported("own", "span").checked("button", false).is_err());
    assert!(reported("scriptMade", "span").checked("div", false).is_ok());
    assert!(
        reported("browserAdded", "tbody")
            .checked("table", false)
            .is_ok()
    );
    assert_eq!(
        reported("browserAdded", "div").checked("table", false),
        Err("a browser does not add div elements".into())
    );
}

fn component() -> Value {
    json!({
        "offset": 40, "reason": "own", "tag": "table", "role": "table", "name": "Plans",
        "children": 3, "bounds": bounds(), "item": null,
        "cell": { "row": 2, "column": 3, "rowHeader": "Pro", "columnHeader": "Price" },
    })
}

/// Design §6: a pick and a hover carry the clicked element's nearest component with its cell;
/// a component is a bounded record like the pick itself.
#[test]
fn a_pick_and_a_hover_carry_the_nearest_component() {
    let FrameMessage::Pick(reported) = parse_frame_message(
        &pick(|payload| {
            payload.insert("component".into(), component());
        }),
        false,
    ) else {
        panic!("a pick with a component parses");
    };
    assert_eq!(
        reported.component,
        Some(DesignPlaceComponent {
            offset: 40,
            reason: PlaceReason::Own,
            tag: "table".into(),
            role: "table".into(),
            name: "Plans".into(),
            children: 3,
            bounds: DesignPlaceBox {
                x: 10.0,
                y: -20.5,
                width: 120.0,
                height: 44.0,
            },
            item: None,
            cell: Some(DesignPlaceCell {
                row: 2,
                column: 3,
                row_header: "Pro".into(),
                column_header: "Price".into(),
            }),
        })
    );
    let FrameMessage::Hover {
        component: hovered, ..
    } = parse_frame_message(
        &envelope(
            "hover",
            json!({ "offset": 7, "bounds": bounds(), "component": component() }),
        ),
        false,
    )
    else {
        panic!("a hover with a component parses");
    };
    assert_eq!(hovered, reported.component);
    let mut wrong = component();
    wrong["role"] = json!("Table");
    assert_eq!(
        reason(parse_frame_message(
            &pick(|payload| {
                payload.insert("component".into(), wrong);
            }),
            false
        )),
        "the component's role is not a role name"
    );
    let mut unknown = component();
    unknown["extra"] = json!(1);
    assert!(matches!(
        parse_frame_message(
            &pick(|payload| {
                payload.insert("component".into(), unknown);
            }),
            false
        ),
        FrameMessage::Rejected { .. }
    ));
    assert_eq!(
        reason(parse_frame_message(
            &envelope(
                "hover",
                json!({ "offset": null, "bounds": null, "component": component() }),
            ),
            false
        )),
        "a component is given without an element"
    );
}

#[test]
fn hover_clear_and_boxes_are_bounded() {
    let box_of = DesignBounds {
        x: 10.0,
        y: -20.5,
        width: 120.0,
        height: 44.0,
    };
    assert_eq!(
        parse_frame_message(
            &envelope(
                "hover",
                json!({ "offset": 7, "bounds": bounds(), "component": null })
            ),
            false
        ),
        FrameMessage::Hover {
            offset: Some(7),
            bounds: Some(box_of),
            component: None,
        }
    );
    assert_eq!(
        parse_frame_message(
            &envelope(
                "hover",
                json!({ "offset": null, "bounds": null, "component": null })
            ),
            false
        ),
        FrameMessage::Hover {
            offset: None,
            bounds: None,
            component: None,
        }
    );
    assert_eq!(
        reason(parse_frame_message(
            &envelope(
                "hover",
                json!({ "offset": 7, "bounds": null, "component": null })
            ),
            false
        )),
        "offset and bounds are not both given or both null"
    );
    assert_eq!(
        reason(parse_frame_message(
            &envelope("hover", json!({ "offset": null, "component": null })),
            false
        )),
        "bounds is missing"
    );
    assert_eq!(
        parse_frame_message(&envelope("clear", json!({ "shift": true })), false),
        FrameMessage::Clear { shift: true }
    );
    let place = |offset: u64| json!({ "offset": offset, "bounds": bounds(), "visible": true, "styles": styles() });
    let FrameMessage::Boxes(places) = parse_frame_message(
        &envelope(
            "boxes",
            json!({ "places": [place(7), { "offset": 9, "bounds": null, "visible": false, "styles": null }] }),
        ),
        false,
    ) else {
        panic!("well-formed boxes parse");
    };
    assert_eq!(
        places
            .iter()
            .map(|place| (place.offset, place.bounds, place.visible))
            .collect::<Vec<_>>(),
        vec![(7, Some(box_of), true), (9, None, false)]
    );
    // The styles follow the element, so the properties panel shows its values after a change.
    assert_eq!(
        places[0]
            .styles
            .as_ref()
            .map(|styles| styles.padding.as_str()),
        Some("8px 16px")
    );
    assert_eq!(places[1].styles, None);
    for (payload, expected) in [
        (
            json!({ "places": vec![place(7); 25] }),
            "places has 25 items, more than 24",
        ),
        (
            json!({ "places": [{ "place": 0, "offset": 7, "bounds": null, "visible": true, "styles": null }] }),
            "places: it has the unknown field \"place\"",
        ),
        (
            json!({ "places": [{ "offset": 7, "bounds": bounds(), "styles": null }] }),
            "places: visible is missing",
        ),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope("boxes", payload), false)),
            expected
        );
    }
}

/// A review side reports its scroll position as two bounded numbers (REQ-186.1).
#[test]
fn scroll_reports_a_bounded_position() {
    assert_eq!(
        parse_frame_message(&envelope("scroll", json!({ "x": 0, "y": 412.5 })), false),
        FrameMessage::Scroll { x: 0.0, y: 412.5 }
    );
    for (payload, expected) in [
        (json!({ "x": 0 }), "y is missing"),
        (json!({ "x": 0, "y": "12" }), "y is not a finite number"),
        (
            json!({ "x": 0, "y": 2_000_000 }),
            "y is 2000000, beyond 1000000",
        ),
        (
            json!({ "x": 0, "y": 1, "z": 2 }),
            "it has the unknown field \"z\"",
        ),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope("scroll", payload), false)),
            expected
        );
    }
}

/// A canvas screen reports where its steps' start elements are, by step, with null for a selector
/// that matched nothing (REQ-232.1); the list and its strings are bounded.
#[test]
fn step_boxes_are_bounded_and_name_their_steps() {
    assert_eq!(
        parse_frame_message(
            &envelope(
                "stepBoxes",
                json!({ "steps": [{ "step": "reserve", "bounds": bounds() }, { "step": "gone", "bounds": null }] }),
            ),
            false,
        ),
        FrameMessage::StepBoxes(vec![
            StepBounds {
                step: "reserve".into(),
                bounds: Some(DesignBounds {
                    x: 10.0,
                    y: -20.5,
                    width: 120.0,
                    height: 44.0
                }),
            },
            StepBounds {
                step: "gone".into(),
                bounds: None,
            },
        ])
    );
    let many: Vec<Value> = (0..65)
        .map(|index| json!({ "step": index.to_string(), "bounds": null }))
        .collect();
    for (payload, expected) in [
        (json!({ "steps": many }), "steps has 65 items, more than 64"),
        (
            json!({ "steps": [{ "step": "x".repeat(257), "bounds": null }] }),
            "steps: step is 257 bytes, more than 256",
        ),
        (
            json!({ "steps": [{ "step": "a" }] }),
            "steps: bounds is missing",
        ),
        (
            json!({ "steps": [{ "step": "a", "bounds": { "x": 0, "y": 0, "width": -1, "height": 1 } }] }),
            "steps: bounds: width is -1, less than 0",
        ),
        (
            json!({ "steps": [], "selector": "#a" }),
            "it has the unknown field \"selector\"",
        ),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope("stepBoxes", payload), false)),
            expected
        );
    }
    let document: Value = serde_json::from_str(&document()).expect("JSON");
    assert_eq!(document["limits"]["maximumSteps"], json!(64));
    assert_eq!(document["limits"]["maximumSelectorBytes"], json!(512));
    assert_eq!(
        document["hostMessages"]["setSteps"]["fields"]["steps"],
        json!({ "type": "array", "items": "stepSelector", "limit": "maximumSteps" })
    );
}

/// Design §6: a drag with Point draws an area; it passes only while the interface holds a tool,
/// with a bounded, non-negative rectangle.
#[test]
fn a_drag_is_an_area_in_the_viewport_while_a_tool_is_active() {
    let drag = json!({ "x": 10, "y": 20.5, "width": 120, "height": 44, "done": true, "cancelled": false, "shift": true });
    assert_eq!(
        parse_frame_message(&envelope("drag", drag.clone()), true),
        FrameMessage::Drag {
            area: DesignBounds {
                x: 10.0,
                y: 20.5,
                width: 120.0,
                height: 44.0,
            },
            done: true,
            cancelled: false,
            shift: true,
        }
    );
    assert_eq!(
        reason(parse_frame_message(&envelope("drag", drag), false)),
        "it is sent only while a tool is active"
    );
    assert!(matches!(
        parse_frame_message(
            &envelope(
                "drag",
                json!({ "x": -1, "y": 0, "width": 1, "height": 1, "done": false, "cancelled": false, "shift": false })
            ),
            true
        ),
        FrameMessage::Rejected { .. }
    ));
}

/// Play's clicks (REQ-233.2): `stepClicked` names a bounded step id and `missed` carries nothing;
/// both pass only while the interface holds a tool, so a screen outside Play cannot post them.
#[test]
fn play_clicks_pass_only_while_a_tool_is_active() {
    assert_eq!(
        parse_frame_message(
            &envelope("stepClicked", json!({ "step": "step-start" })),
            true
        ),
        FrameMessage::StepClicked("step-start".into())
    );
    assert_eq!(
        parse_frame_message(&envelope("missed", json!({})), true),
        FrameMessage::Missed
    );
    for (name, payload) in [
        ("stepClicked", json!({ "step": "step-start" })),
        ("missed", json!({})),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope(name, payload), false)),
            "it is sent only while a tool is active"
        );
    }
    for (name, payload, expected) in [
        (
            "stepClicked",
            json!({ "step": "x".repeat(257) }),
            "step is 257 bytes, more than 256",
        ),
        ("stepClicked", json!({}), "step is missing"),
        ("stepClicked", json!({ "step": 3 }), "step is not a string"),
        (
            "missed",
            json!({ "step": "a" }),
            "it has the unknown field \"step\"",
        ),
    ] {
        assert_eq!(
            reason(parse_frame_message(&envelope(name, payload), true)),
            expected
        );
    }
}

/// The host's own messages are listed for the probe and the interface; the frame cannot post
/// them to the host.
#[test]
fn host_messages_are_documented_and_never_accepted_from_the_frame() {
    let document: Value = serde_json::from_str(&document()).expect("JSON");
    for name in [
        "setTool",
        "setPlaces",
        "selectRelative",
        "select",
        "measure",
        "preview",
        "applyTweaks",
        "revertPreviews",
        "scrollTo",
        "setSteps",
    ] {
        assert!(document["hostMessages"][name].is_object(), "{name}");
        assert_eq!(
            reason(parse_frame_message(&envelope(name, json!({})), true)),
            "it is not defined in the design protocol"
        );
    }
    assert_eq!(
        document["hostMessages"]["setTool"]["fields"]["tool"]["values"],
        json!(["none", "select", "play"])
    );
    assert_eq!(
        document["hostMessages"]["selectRelative"]["fields"]["direction"]["values"],
        json!(["parent", "child"])
    );
    // A preview sets only the properties of the panel (no width or height, D58).
    assert_eq!(
        document["records"]["stylePreview"]["property"]["values"],
        json!([
            "font-family",
            "font-size",
            "font-weight",
            "line-height",
            "color",
            "background-color",
            "padding",
            "margin",
            "gap",
            "border-radius"
        ])
    );
    assert_eq!(document["limits"]["maximumTweaks"], json!(64));
    // Sketch and Hand are cut (D58), so their keys are no tool keys.
    assert_eq!(
        document["keys"]["tool"],
        json!(["v", "r", "a", "p", "[", "]", "Enter"])
    );
    for cut in ["d", "h"] {
        assert!(matches!(
            parse_frame_message(&key(cut, false, false, false, false), true),
            FrameMessage::Rejected { .. }
        ));
    }
}

//! Canvas parsing, writing, limits, opening and the canvas map (SPEC-024 T6.1, REQ-231).
use super::*;
use crate::design::request_context::DesignRequestContext;
use crate::design::requests::{DesignAction, DesignViewport};
use serde_json::json;
use std::path::PathBuf;

/// A file in the shape of the JSON Canvas 1.0 sample (jsoncanvas.org): a group, file, text and
/// link nodes, preset and hex colours, an edge with ends and a colour, and fields of other tools
/// at every level, a non-integer position among them.
const SAMPLE: &str = r##"{
	"nodes":[
		{"id":"8132d4d894c80022","type":"group","x":-1060,"y":-400,"width":1600,"height":1080,"label":"JSON Canvas","background":"assets/back.png","backgroundStyle":"cover"},
		{"id":"7efdbbe0c4742315","type":"file","file":"readme.md","x":-280,"y":-200,"width":760,"height":800.4,"color":"6"},
		{"id":"59e896bc8da20699","type":"text","text":"Learn more:\n\n- [Apps](/docs/apps)\n- [Spec](spec/1.0.md)","x":-1000,"y":-60,"width":400,"height":400,"styleAttributes":{"textAlign":"center"}},
		{"id":"0ba565e7f30e0652","type":"file","file":"_site/logo.svg","subpath":"#top","x":-1000,"y":-340,"width":356,"height":178},
		{"id":"2a1b3c4d5e6f7a8b","type":"link","url":"https://jsoncanvas.org","x":-560,"y":320,"width":300,"height":80,"color":"#ff7a00"}
	],
	"edges":[
		{"id":"6fa11ab87f90b8af","fromNode":"0ba565e7f30e0652","fromSide":"right","fromEnd":"none","toNode":"59e896bc8da20699","toSide":"left","toEnd":"arrow","color":"4","label":"read","styleAttributes":{"path":"square"}}
	],
	"metadata":{"version":"1.0-1.0","frontmatter":{}}
}"##;

#[test]
fn the_sample_round_trips_with_unknown_fields_kept() {
    let canvas = Canvas::parse(SAMPLE).unwrap();
    assert_eq!(canvas.nodes.len(), 5);
    assert_eq!(canvas.nodes[2].kind, NodeKind::Other("text".to_owned()));
    assert_eq!(canvas.edges[0].from_side, Some(CanvasSide::Right));
    let written = canvas.write().unwrap();
    let mut expected: Value = serde_json::from_str(SAMPLE).unwrap();
    // The one non-integer number is written rounded.
    expected["nodes"][1]["height"] = json!(800);
    assert_eq!(serde_json::from_str::<Value>(&written).unwrap(), expected);
    // Written again, the text is the same: nothing is lost or reordered a second time.
    assert_eq!(Canvas::parse(&written).unwrap().write().unwrap(), written);
}

/// Keys are written sorted at every level (D57), with two-space indentation and a final newline.
#[test]
fn keys_are_written_sorted_with_two_space_indentation() {
    let canvas = Canvas::parse(
        r#"{"peerspec":{"start":"a","version":1},"nodes":[{"y":0,"x":0,"width":1,"type":"file","id":"a","height":1,"file":"a.html","zeta":{"b":1,"a":2}}],"edges":[]}"#,
    )
    .unwrap();
    assert_eq!(
        canvas.write().unwrap(),
        "{\n  \"edges\": [],\n  \"nodes\": [\n    {\n      \"file\": \"a.html\",\n      \"height\": 1,\n      \"id\": \"a\",\n      \"type\": \"file\",\n      \"width\": 1,\n      \"x\": 0,\n      \"y\": 0,\n      \"zeta\": {\n        \"a\": 2,\n        \"b\": 1\n      }\n    }\n  ],\n  \"peerspec\": {\n    \"start\": \"a\",\n    \"version\": 1\n  }\n}\n"
    );
}

#[test]
fn peerspec_keys_are_read_and_unknown_ones_kept() {
    let canvas = Canvas::parse(
        r##"{"peerspec":{"version":1,"start":"details","later":true},
             "nodes":[
               {"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852},
               {"id":"details","type":"file","file":"screens/details.html","subpath":"#payment-failed","x":500,"y":0,"width":393,"height":852}],
             "edges":[
               {"id":"e1","fromNode":"map","toNode":"details","label":"Open bike","peerspec":{"from":"#bike-card"}},
               {"id":"e2","fromNode":"details","toNode":"map","peerspec":{"from":"main > div:nth-child(2)","fragile":true,"note":"x"}}]}"##,
    )
    .unwrap();
    let meta = canvas.peerspec.as_ref().unwrap();
    assert_eq!(
        (meta.version, meta.start.as_deref()),
        (Some(1), Some("details"))
    );
    assert_eq!(meta.extra["later"], json!(true));
    let layout = canvas
        .layout(|_| {
            Ok(ScreenResolution::Design {
                revision: "r".into(),
                dependencies_revision: "d".into(),
            })
        })
        .unwrap();
    assert_eq!(layout.start.as_deref(), Some("details"));
    assert!(layout.problems.is_empty());
    let details = &layout.nodes[1];
    assert!(matches!(
        &details.kind,
        CanvasNodeKind::Screen { name, state: Some(state), .. }
            if name == "details" && state == "payment-failed"
    ));
    assert_eq!(layout.steps[0].start_element.as_deref(), Some("#bike-card"));
    assert!(!layout.steps[0].fragile);
    assert_eq!(layout.steps[0].label.as_deref(), Some("Open bike"));
    assert!(layout.steps[1].fragile);
    let written: Value = serde_json::from_str(&canvas.write().unwrap()).unwrap();
    assert_eq!(written["edges"][1]["peerspec"]["note"], "x");
    assert_eq!(written["peerspec"]["later"], true);
}

/// Without `peerspec.start`, or with one that is not a screen, Play starts at the first screen;
/// the second case is reported.
#[test]
fn the_start_falls_back_to_the_first_screen() {
    let nodes = r#"[{"id":"s","type":"group","x":0,"y":0,"width":900,"height":900,"label":"Rent"},
                    {"id":"a","type":"file","file":"a.html","x":10,"y":10,"width":100,"height":100}]"#;
    let resolve = |_: &str| Ok(ScreenResolution::NotFound);
    let plain = Canvas::parse(&format!(r#"{{"nodes":{nodes}}}"#)).unwrap();
    let layout = plain.layout(resolve).unwrap();
    assert_eq!(layout.start.as_deref(), Some("a"));
    assert!(layout.problems.is_empty());
    assert!(matches!(
        &layout.nodes[1].kind,
        CanvasNodeKind::Screen { section: Some(section), .. } if section == "s"
    ));
    let wrong = Canvas::parse(&format!(
        r#"{{"nodes":{nodes},"peerspec":{{"start":"s"}}}}"#
    ))
    .unwrap();
    let layout = wrong.layout(resolve).unwrap();
    assert_eq!(layout.start.as_deref(), Some("a"));
    assert_eq!(
        layout.problems,
        ["The start \"s\" is not a screen of this canvas."]
    );
}

#[test]
fn unknown_node_types_are_placeholders_and_missing_ends_are_named() {
    let canvas = Canvas::parse(
        r#"{"nodes":[{"id":"t","type":"text","text":"hi","x":0,"y":0,"width":10,"height":10},
                     {"id":"w","type":"widget","x":0,"y":0,"width":10,"height":10},
                     {"id":"f","type":"file","x":0,"y":0,"width":10,"height":10}],
            "edges":[{"id":"e","fromNode":"t","toNode":"gone"}]}"#,
    )
    .unwrap();
    let layout = canvas
        .layout(|_| unreachable!("no screen to resolve"))
        .unwrap();
    let kinds: Vec<&CanvasNodeKind> = layout.nodes.iter().map(|node| &node.kind).collect();
    assert_eq!(
        kinds,
        [
            &CanvasNodeKind::Placeholder {
                node_type: "text".into()
            },
            &CanvasNodeKind::Placeholder {
                node_type: "widget".into()
            },
            &CanvasNodeKind::Placeholder {
                node_type: "file".into()
            },
        ]
    );
    assert_eq!(layout.start, None);
    assert_eq!(layout.steps[0].missing_nodes, ["gone"]);
}

#[test]
fn a_parse_error_reports_its_position() {
    let syntax = Canvas::parse("{\n  \"nodes\": [\n    {\"id\": \"a\",}\n  ]\n}").unwrap_err();
    assert_eq!((syntax.line, syntax.column), (Some(3), Some(16)));
    assert!(!syntax.message.contains(" at line "), "{}", syntax.message);
    let wrong_type = Canvas::parse(
        "{\"nodes\": [\n{\"id\": \"a\", \"type\": \"file\", \"x\": \"left\", \"y\": 0, \"width\": 1, \"height\": 1}]}",
    )
    .unwrap_err();
    assert_eq!(wrong_type.line, Some(2));
    assert!(wrong_type.column.is_some());
    let side =
        Canvas::parse(r#"{"edges":[{"id":"e","fromNode":"a","toNode":"b","fromSide":"middle"}]}"#)
            .unwrap_err();
    assert!(side.message.contains("middle"), "{}", side.message);
    assert_eq!(
        syntax.to_string(),
        format!("{} (line 3, column 16)", syntax.message)
    );
    // An empty file is a canvas without nodes, not an error.
    assert_eq!(Canvas::parse(" \n").unwrap(), Canvas::default());
}

#[test]
fn limits_and_repeated_ids_are_refused_without_a_position() {
    let node = |index: usize| json!({"id": format!("n{index}"), "type": "text", "x": 0, "y": 0, "width": 1, "height": 1});
    let edge = |index: usize| json!({"id": format!("e{index}"), "fromNode": "n0", "toNode": "n0"});
    let canvas = |nodes: usize, edges: usize| {
        json!({
            "nodes": (0..nodes).map(node).collect::<Vec<_>>(),
            "edges": (0..edges).map(edge).collect::<Vec<_>>(),
        })
        .to_string()
    };
    assert!(Canvas::parse(&canvas(MAXIMUM_NODES, MAXIMUM_EDGES)).is_ok());
    assert_eq!(
        Canvas::parse(&canvas(MAXIMUM_NODES + 1, 0)).unwrap_err(),
        CanvasProblem {
            message: "A canvas holds at most 200 nodes; this one has 201.".into(),
            line: None,
            column: None,
        }
    );
    assert_eq!(
        Canvas::parse(&canvas(1, MAXIMUM_EDGES + 1))
            .unwrap_err()
            .message,
        "A canvas holds at most 400 edges; this one has 401."
    );
    let repeated = json!({"nodes": [node(1), node(1)]}).to_string();
    assert_eq!(
        Canvas::parse(&repeated).unwrap_err().message,
        "Two nodes have the id \"n1\"."
    );
    let repeated = json!({"nodes": [node(0)], "edges": [edge(1), edge(1)]}).to_string();
    assert_eq!(
        Canvas::parse(&repeated).unwrap_err().message,
        "Two edges have the id \"e1\"."
    );
    let far = r#"{"nodes":[{"id":"a","type":"text","x":1e12,"y":0,"width":1,"height":1}]}"#;
    assert!(
        Canvas::parse(far)
            .unwrap_err()
            .message
            .contains("out of range")
    );
}

/// The canvas map an agent receives (REQ-231.5), pinned.
#[test]
fn the_canvas_map_lists_sections_screens_and_steps() {
    let canvas = Canvas::parse(
        r##"{"peerspec":{"version":1,"start":"map"},
             "nodes":[
               {"id":"rent","type":"group","label":"Rent a bike","x":0,"y":0,"width":2000,"height":1000},
               {"id":"empty","type":"group","x":0,"y":2000,"width":100,"height":100},
               {"id":"map","type":"file","file":"screens/map.html","x":20,"y":40,"width":393,"height":852},
               {"id":"details","type":"file","file":"screens/details.html","subpath":"#payment-failed","x":500,"y":40,"width":393,"height":852},
               {"id":"settings","type":"file","file":"screens/settings.html","x":3000,"y":0,"width":1280,"height":800},
               {"id":"note","type":"text","text":"todo","x":0,"y":0,"width":10,"height":10},
               {"id":"site","type":"link","url":"https://example.com","x":0,"y":0,"width":10,"height":10}],
             "edges":[
               {"id":"e1","fromNode":"map","toNode":"details","label":"Open bike","peerspec":{"from":"#bike-card"}},
               {"id":"e2","fromNode":"details","toNode":"settings","peerspec":{"from":"main > button","fragile":true}},
               {"id":"e3","fromNode":"settings","toNode":"rent"},
               {"id":"e4","fromNode":"note","toNode":"gone","label":"later"}]}"##,
    )
    .unwrap();
    assert_eq!(
        canvas_map("app.canvas", &canvas),
        "Canvas app.canvas. Play starts at screens/map.html.
Section \"Rent a bike\" (node \"rent\"):
- screens/map.html, 393 × 852 (node \"map\")
- screens/details.html, state #payment-failed, 393 × 852 (node \"details\")
Section \"Untitled\" (node \"empty\"):
- no screens
Screens outside sections:
- screens/settings.html, 1280 × 800 (node \"settings\")
Other nodes (shown as placeholders): 1 text, 1 link.
Steps:
- screens/map.html › “#bike-card” → screens/details.html#payment-failed: Open bike
- screens/details.html#payment-failed › “main > button” (start element may move) → screens/settings.html
- screens/settings.html (no start element) → section \"Rent a bike\"
- text node \"note\" (no start element) → missing node \"gone\": later"
    );
    assert_eq!(
        canvas_map("empty.canvas", &Canvas::default()),
        "Canvas empty.canvas. It has no screens."
    );
    assert_eq!(
        canvas_map_of("broken.canvas", b"{\"nodes\": 1}"),
        "Canvas broken.canvas does not parse: invalid type: integer `1`, expected a sequence (line 1, column 11)."
    );
}

/// A map longer than 8 KiB keeps whole lines and says how many it left out.
#[test]
fn a_long_canvas_map_is_cut_with_a_count() {
    let nodes: Vec<Value> = (0..MAXIMUM_NODES)
        .map(|index| {
            json!({"id": format!("screen-{index}"), "type": "file",
                   "file": format!("screens/a-rather-long-screen-name-{index}.html"),
                   "x": index * 500, "y": 0, "width": 393, "height": 852})
        })
        .collect();
    let canvas = Canvas::parse(&json!({ "nodes": nodes }).to_string()).unwrap();
    let map = canvas_map("app.canvas", &canvas);
    assert!(map.len() <= MAXIMUM_MAP_BYTES, "{}", map.len());
    let last = map.lines().last().unwrap();
    let kept = map.lines().count() - 1;
    // The heading line, "Screens outside sections:" and one line per screen.
    assert_eq!(
        last,
        format!("… {} more lines left out.", MAXIMUM_NODES + 2 - kept)
    );
    assert!(map.lines().nth(kept - 1).unwrap().ends_with("\")"));
}

/// A specification `spec/` with designs, a Markdown file and canvases, opened in a workbench.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification_id: String,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-canvas-{}", uuid::Uuid::new_v4()));
        let specification = root.join("spec");
        for (path, contents) in [("README.md", "# App\n")].iter().chain(files) {
            let path = specification.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        std::fs::write(root.join("outside.html"), "<p>Outside</p>").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(specification.to_str().unwrap())
            .unwrap()
            .id;
        Self {
            root,
            app,
            specification_id,
        }
    }

    fn open(&self, path: &str) -> Result<CanvasDocument, WorkbenchError> {
        self.app
            .open_canvas(&self.specification_id, path, &Cancellation::new())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const MAP: &str = "<p>Map</p>";

/// Screens resolve to the specification's designs with their revision; a missing file, a path
/// that leaves the specification and a file that is not HTML are reported (REQ-231.3).
#[test]
fn open_canvas_resolves_screens_and_reports_missing_and_non_html_files() {
    let canvas = r##"{"nodes":[
        {"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852},
        {"id":"again","type":"file","file":"./screens//map.html","subpath":"#empty","x":500,"y":0,"width":393,"height":852},
        {"id":"missing","type":"file","file":"screens/missing.html","x":0,"y":0,"width":1,"height":1},
        {"id":"outside","type":"file","file":"../outside.html","x":0,"y":0,"width":1,"height":1},
        {"id":"readme","type":"file","file":"README.md","x":0,"y":0,"width":1,"height":1},
        {"id":"note","type":"text","text":"x","x":0,"y":0,"width":1,"height":1}]}"##;
    let fixture = Fixture::new(&[("screens/map.html", MAP), ("app.canvas", canvas)]);
    let document = fixture.open("app.canvas").unwrap();
    assert_eq!(document.relative_path, "app.canvas");
    assert_eq!(document.specification_id, fixture.specification_id);
    assert_eq!(document.revision, files::digest(canvas.as_bytes()));
    let CanvasContent::Arranged(layout) = document.content else {
        panic!("the canvas parses");
    };
    let resolutions: Vec<Option<&ScreenResolution>> = layout
        .nodes
        .iter()
        .map(|node| match &node.kind {
            CanvasNodeKind::Screen { resolution, .. } => Some(resolution),
            _ => None,
        })
        .collect();
    let revision = files::digest(MAP.as_bytes());
    // The design links nothing: its dependencies are its own revision only.
    let design = ScreenResolution::Design {
        dependencies_revision: crate::digest::DigestEncoder::new("canvas-screen-dependencies")
            .text(&revision)
            .finish(),
        revision,
    };
    assert_eq!(
        resolutions,
        [
            Some(&design),
            Some(&design),
            Some(&ScreenResolution::NotFound),
            Some(&ScreenResolution::NotFound),
            Some(&ScreenResolution::NotADesign),
            None,
        ]
    );
    assert_eq!(layout.start.as_deref(), Some("map"));
}

#[test]
fn open_canvas_opens_an_invalid_canvas_with_its_problem() {
    let fixture = Fixture::new(&[
        ("broken.canvas", "{\n  \"nodes\": [\n"),
        ("new.canvas", ""),
        ("notes.md", "# Notes\n"),
        ("binary.canvas", "{\u{0}}"),
    ]);
    let CanvasContent::Invalid(problem) = fixture.open("broken.canvas").unwrap().content else {
        panic!("the canvas does not parse");
    };
    assert_eq!(problem.line, Some(3));
    let CanvasContent::Arranged(empty) = fixture.open("new.canvas").unwrap().content else {
        panic!("an empty file is an empty canvas");
    };
    assert!(empty.nodes.is_empty() && empty.start.is_none());
    assert!(matches!(
        fixture.open("notes.md"),
        Err(WorkbenchError::InvalidInput(_))
    ));
    assert!(matches!(
        fixture.open("absent.canvas"),
        Err(WorkbenchError::Unavailable(_))
    ));
    assert!(matches!(
        fixture.open("binary.canvas"),
        Err(WorkbenchError::InvalidEncoding(_))
    ));
}

/// The output shape the interface reads (D28: externally tagged enums, `null` for none).
#[test]
fn a_canvas_document_has_the_interface_shape() {
    let fixture = Fixture::new(&[
        ("screens/map.html", MAP),
        (
            "app.canvas",
            r#"{"nodes":[{"id":"s","type":"group","x":0,"y":0,"width":10,"height":10},
                         {"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852,"color":"2"}],
                "edges":[{"id":"e","fromNode":"map","fromSide":"right","toNode":"s"}]}"#,
        ),
    ]);
    let document = serde_json::to_value(fixture.open("app.canvas").unwrap()).unwrap();
    let revision = files::digest(MAP.as_bytes());
    let dependencies_revision = crate::digest::DigestEncoder::new("canvas-screen-dependencies")
        .text(&revision)
        .finish();
    assert_eq!(
        document["content"],
        json!({"Arranged": {
            "nodes": [
                {"id": "s", "x": 0, "y": 0, "width": 10, "height": 10, "color": null,
                 "kind": {"Section": {"label": null}}},
                {"id": "map", "x": 0, "y": 0, "width": 393, "height": 852, "color": "2",
                 "kind": {"Screen": {"file": "screens/map.html", "name": "map", "state": null,
                          "section": null,
                          "resolution": {"Design": {
                              "revision": revision,
                              "dependencies_revision": dependencies_revision}}}}}],
            "steps": [{"id": "e", "from_node": "map", "from_side": "right", "to_node": "s",
                       "to_side": null, "label": null, "start_element": null, "fragile": false,
                       "missing_nodes": []}],
            "start": "map",
            "problems": []}})
    );
}

/// The request context freezes the map of the saved canvas, or says why there is none.
#[test]
fn a_canvas_request_freezes_the_canvas_map() {
    let fixture = Fixture::new(&[(
        "app.canvas",
        r#"{"nodes":[{"id":"map","type":"file","file":"screens/map.html","x":0,"y":0,"width":393,"height":852}]}"#,
    )]);
    let root = files::open_root(&fixture.root.join("spec"), None).unwrap();
    let context = |canvas: Option<&str>| DesignRequestContext {
        action: DesignAction::Describe,
        component: None,
        canvas: canvas.map(str::to_owned),
        beside: None,
        canvas_map: None,
        viewport: DesignViewport {
            width: 393,
            height: 852,
            name: None,
        },
        places: Vec::new(),
        blocked_requests: Vec::new(),
        pictures: Vec::new(),
        missing_pictures: Vec::new(),
        look_again: false,
        project: false,
    };
    let mut on_canvas = context(Some("app.canvas"));
    on_canvas
        .freeze_canvas_map(&root, &Cancellation::new())
        .unwrap();
    assert_eq!(
        on_canvas.canvas_map.as_deref(),
        Some(
            "Canvas app.canvas. Play starts at screens/map.html.\nScreens outside sections:\n- screens/map.html, 393 × 852 (node \"map\")"
        )
    );
    assert!(on_canvas.guide().text().contains("JSON Canvas 1.0"));
    let mut gone = context(Some("gone.canvas"));
    gone.freeze_canvas_map(&root, &Cancellation::new()).unwrap();
    assert!(
        gone.canvas_map
            .unwrap()
            .starts_with("Canvas gone.canvas could not be read: ")
    );
    let mut plain = context(None);
    plain
        .freeze_canvas_map(&root, &Cancellation::new())
        .unwrap();
    assert_eq!(plain.canvas_map, None);
    assert!(!plain.guide().text().contains("JSON Canvas"));
}

/// REQ-187.2: of the requests sent from a canvas, only those that may change it get the canvas
/// format. The others change screens or the design system and still carry the canvas map, which
/// says what it lists without the format.
#[test]
fn only_requests_that_may_change_their_canvas_get_the_canvas_format() {
    let map = "Canvas app.canvas. Play starts at screens/map.html.";
    for (action, format) in [
        (DesignAction::Describe, true),
        (DesignAction::Variations, true),
        (DesignAction::AddStates, true),
        (DesignAction::NewScreen, true),
        (DesignAction::Polish, false),
        (DesignAction::ComponentEdit, false),
        (DesignAction::ComponentUse, false),
        (DesignAction::FillContent, false),
        (DesignAction::CheckSizes, false),
    ] {
        let context = DesignRequestContext {
            action,
            component: None,
            canvas: Some("app.canvas".into()),
            beside: None,
            canvas_map: Some(map.into()),
            viewport: DesignViewport {
                width: 393,
                height: 852,
                name: None,
            },
            places: Vec::new(),
            blocked_requests: Vec::new(),
            pictures: Vec::new(),
            missing_pictures: Vec::new(),
            look_again: false,
            project: false,
        };
        let guide = context.guide();
        assert_eq!(guide.canvas_format.is_some(), format, "{action:?}");
        assert_eq!(guide.text().contains("JSON Canvas"), format, "{action:?}");
        let entry: serde_json::Value =
            serde_json::from_str(&context.entry(|_| None, false, true).unwrap()).unwrap();
        assert_eq!(entry["canvas_map"], map, "{action:?}");
    }
}

/// A screen's dependencies revision follows the local files it links: a changed stylesheet or an
/// image that appears changes it while the design's own revision stays (canvas pictures are keyed
/// by it); a percent-encoded reference names the same file.
#[test]
fn a_screens_dependencies_revision_follows_its_linked_files() {
    const HOME: &str = "<link rel=stylesheet href=\"%73tyle.css?v=1\"><img src=\"img/logo.png\">\
                        <link rel=stylesheet href=\"style.css\"><p>Home</p>";
    let canvas = r##"{"nodes":[
        {"id":"home","type":"file","file":"screens/home.html","x":0,"y":0,"width":393,"height":852}]}"##;
    let fixture = Fixture::new(&[
        ("screens/home.html", HOME),
        ("screens/style.css", ":root{--brand:red}"),
        ("app.canvas", canvas),
    ]);
    let revisions = || {
        let CanvasContent::Arranged(layout) = fixture.open("app.canvas").unwrap().content else {
            panic!("the canvas parses");
        };
        match &layout.nodes[0].kind {
            CanvasNodeKind::Screen {
                resolution:
                    ScreenResolution::Design {
                        revision,
                        dependencies_revision,
                    },
                ..
            } => (revision.clone(), dependencies_revision.clone()),
            kind => panic!("not a design screen: {kind:?}"),
        }
    };
    let (revision, first) = revisions();
    assert_eq!(revision, files::digest(HOME.as_bytes()));
    assert_eq!(revisions().1, first, "nothing changed");
    let screens = fixture.root.join("spec").join("screens");
    std::fs::write(screens.join("style.css"), ":root{--brand:blue;}").unwrap();
    let (same, second) = revisions();
    assert_eq!(same, revision);
    assert_ne!(second, first, "the stylesheet changed");
    std::fs::create_dir_all(screens.join("img")).unwrap();
    std::fs::write(
        screens.join("img").join("logo.png"),
        [0x89, b'P', b'N', b'G'],
    )
    .unwrap();
    assert_ne!(revisions().1, second, "the image appeared");
}

/// The exact example delivered to agents resolves to real screens and playable transitions.
#[test]
fn the_design_command_flow_example_opens_as_a_connected_canvas() {
    let fixture = Fixture::new(&[
        ("flows/app.canvas", include_str!("flow-example.canvas")),
        (
            "designs/sign-in.html",
            "<h1>Sign in</h1><button id=\"sign-in\">Sign in</button><button id=\"retry\">Try again</button>",
        ),
        ("designs/home.html", "<h1>Home</h1>"),
    ]);
    let document = fixture.open("flows/app.canvas").unwrap();
    let CanvasContent::Arranged(layout) = document.content else {
        panic!("The built-in example must open as an arranged canvas");
    };
    assert!(layout.problems.is_empty(), "{:?}", layout.problems);
    assert_eq!(layout.start.as_deref(), Some("sign-in"));
    assert_eq!(layout.steps.len(), 3);
    assert_eq!(layout.steps[0].start_element.as_deref(), Some("#sign-in"));
    assert!(
        layout
            .nodes
            .iter()
            .filter_map(|node| match &node.kind {
                CanvasNodeKind::Screen { resolution, .. } => Some(resolution),
                _ => None,
            })
            .all(|resolution| matches!(resolution, ScreenResolution::Design { .. }))
    );
    assert!(layout.nodes.iter().any(|node| matches!(&node.kind,
        CanvasNodeKind::Screen { state: Some(state), .. } if state == "error")));
    let guide = crate::design::guide::design_guide(DesignAction::NewScreen).text();
    assert!(guide.contains(include_str!("flow-example.canvas").trim_end()));
}

//! Arranging a canvas (SPEC-024 T6.5): moves, resizes and batches written as one own change,
//! refusals (stale canvas, pending agent proposal), drawing order of new sections and screens,
//! step selectors, Set start, unknown fields kept and Undo.
use super::*;
use crate::review::test_support::ProposalFixture;
use serde_json::{Value, json};

const CANVAS_PATH: &str = "app.canvas";
const CANVAS: &str = r#"{
  "nodes": [
    {"id": "flow", "type": "group", "label": "Flow", "x": 0, "y": 0, "width": 1000, "height": 900, "x-note": "keep"},
    {"id": "login", "type": "file", "file": "login.html", "x": 40, "y": 40, "width": 390, "height": 844},
    {"id": "home", "type": "file", "file": "home.html", "x": 500, "y": 40, "width": 390, "height": 844, "x-future": {"b": 2, "a": 1}}
  ],
  "edges": [
    {"id": "e1", "fromNode": "login", "toNode": "home", "label": "Sign in", "x-custom": 1}
  ],
  "x-top": true
}
"#;
const LOGIN: &str = "<!doctype html>
<html>
<body>
  <button id=\"go\">Go</button>
  <a data-id=\"help\">Help</a>
  <main>
    <ul><li>One</li><li><span>Two</span></li></ul>
  </main>
  <section id=\"card\"><p>x</p><p>y</p></section>
</body>
</html>
";

/// A specification holding `app.canvas` with a section and two screens, `login.html`,
/// `home.html` and `settings.html`.
struct Fixture {
    // Dropped before `proposals`, which removes the folder the workbench keeps open.
    app: Workbench,
    proposals: ProposalFixture,
}

impl Fixture {
    fn new() -> Self {
        let proposals = ProposalFixture::new();
        for (path, contents) in [
            (CANVAS_PATH, CANVAS),
            ("login.html", LOGIN),
            ("home.html", "<main><h1>Home</h1></main>\n"),
            ("settings.html", "<main><h1>Settings</h1></main>\n"),
        ] {
            std::fs::write(proposals.root.join("spec").join(path), contents).unwrap();
        }
        let app = proposals.app();
        Self { app, proposals }
    }

    fn id(&self) -> &str {
        &self.proposals.specification_id
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.proposals.root.join("spec").join(CANVAS_PATH)).unwrap()
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.text()).unwrap()
    }

    fn arrange(&self, edits: Vec<ArrangeEdit>) -> Result<OwnChangeReceipt, WorkbenchError> {
        self.app.arrange_canvas(
            self.id(),
            CANVAS_PATH,
            &files::digest(self.text().as_bytes()),
            &edits,
        )
    }

    /// The newest history entry's summary.
    fn summary(&self) -> String {
        let history = self.app.version_history(self.id(), CANVAS_PATH).unwrap();
        history.entries.first().unwrap().summary.clone()
    }

    fn login_element(&self, start: &str) -> StepStart {
        StepStart {
            revision: files::digest(LOGIN.as_bytes()),
            element: DesignEditElement {
                offset: LOGIN.find(start).unwrap() as u64,
                stand_in: None,
            },
        }
    }
}

fn refusal(result: Result<OwnChangeReceipt, WorkbenchError>) -> OwnChangeRefusal {
    match result {
        Err(WorkbenchError::OwnChangeRefused { refusal, .. }) => refusal,
        other => panic!("not an own change refusal: {other:?}"),
    }
}

fn invalid(result: Result<OwnChangeReceipt, WorkbenchError>) {
    assert!(
        matches!(result, Err(WorkbenchError::InvalidInput(_))),
        "{result:?}"
    );
}

fn node<'v>(canvas: &'v Value, id: &str) -> &'v Value {
    canvas["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()
}

fn step(from: &str, to: &str, start: Option<StepStart>) -> ArrangeEdit {
    ArrangeEdit::AddStep {
        from_node: from.into(),
        to_node: to.into(),
        start,
        label: None,
    }
}

#[test]
fn move_and_resize_write_the_canvas_sorted_with_unknown_fields_kept() {
    let fixture = Fixture::new();
    fixture
        .arrange(vec![ArrangeEdit::MoveNode {
            id: "login".into(),
            x: -20,
            y: 60,
        }])
        .unwrap();
    assert_eq!(fixture.summary(), "Moved login");
    fixture
        .arrange(vec![ArrangeEdit::ResizeNode {
            id: "home".into(),
            width: 1280,
            height: 800,
        }])
        .unwrap();
    assert_eq!(fixture.summary(), "Resized home");
    let canvas = fixture.json();
    assert_eq!(
        (
            node(&canvas, "login")["x"].clone(),
            node(&canvas, "login")["y"].clone()
        ),
        (json!(-20), json!(60))
    );
    assert_eq!(
        (
            node(&canvas, "home")["width"].clone(),
            node(&canvas, "home")["height"].clone()
        ),
        (json!(1280), json!(800))
    );
    // Unknown fields at every level survive, and the file is written sorted (D57).
    assert_eq!(node(&canvas, "flow")["x-note"], "keep");
    assert_eq!(node(&canvas, "home")["x-future"], json!({"a": 1, "b": 2}));
    assert_eq!(canvas["edges"][0]["x-custom"], 1);
    assert_eq!(canvas["x-top"], true);
    let text = fixture.text();
    assert!(text.find("\"edges\"").unwrap() < text.find("\"nodes\"").unwrap());
    assert!(text.find("\"a\": 1").unwrap() < text.find("\"b\": 2").unwrap());
    assert!(text.ends_with("}\n"));
}

#[test]
fn a_batch_is_one_change_and_writes_nothing_when_an_edit_is_refused() {
    let fixture = Fixture::new();
    invalid(fixture.arrange(vec![
        ArrangeEdit::MoveNode {
            id: "login".into(),
            x: 1,
            y: 1,
        },
        ArrangeEdit::MoveNode {
            id: "missing".into(),
            x: 1,
            y: 1,
        },
    ]));
    invalid(fixture.arrange(vec![ArrangeEdit::ResizeNode {
        id: "home".into(),
        width: 0,
        height: 10,
    }]));
    invalid(fixture.arrange(Vec::new()));
    assert_eq!(fixture.text(), CANVAS);
    // A section drag moves the section and its screens in one batch (design §22).
    fixture
        .arrange(vec![
            ArrangeEdit::MoveNode {
                id: "flow".into(),
                x: 100,
                y: 0,
            },
            ArrangeEdit::MoveNode {
                id: "login".into(),
                x: 140,
                y: 40,
            },
            ArrangeEdit::MoveNode {
                id: "home".into(),
                x: 600,
                y: 40,
            },
        ])
        .unwrap();
    let history = fixture
        .app
        .version_history(fixture.id(), CANVAS_PATH)
        .unwrap();
    assert_eq!(history.entries.len(), 1);
    assert_eq!(fixture.summary(), "Moved 3 items");
    let canvas = fixture.json();
    assert_eq!(node(&canvas, "flow")["x"], 100);
    assert_eq!(node(&canvas, "home")["x"], 600);
    fixture
        .arrange(vec![
            ArrangeEdit::RenameSection {
                id: "flow".into(),
                label: " Sign-up ".into(),
            },
            ArrangeEdit::RelabelStep {
                id: "e1".into(),
                label: Some(String::new()),
            },
        ])
        .unwrap();
    assert_eq!(fixture.summary(), "Arranged the canvas (2 changes)");
    let canvas = fixture.json();
    assert_eq!(node(&canvas, "flow")["label"], "Sign-up");
    assert!(canvas["edges"][0].get("label").is_none());
}

#[test]
fn a_stale_canvas_and_a_pending_agent_proposal_are_refused() {
    let fixture = Fixture::new();
    let edits = [ArrangeEdit::MoveNode {
        id: "login".into(),
        x: 1,
        y: 1,
    }];
    assert_eq!(
        refusal(fixture.app.arrange_canvas(
            fixture.id(),
            CANVAS_PATH,
            &files::digest(b"an older canvas"),
            &edits,
        )),
        OwnChangeRefusal::CanvasChanged
    );
    let proposal = fixture
        .proposals
        .propose_workspace(&fixture.app, |workspace| {
            std::fs::write(workspace.join(CANVAS_PATH), CANVAS.replace("Flow", "Agent")).unwrap();
        });
    assert_eq!(
        refusal(fixture.arrange(edits.to_vec())),
        OwnChangeRefusal::ProposalPending
    );
    assert_eq!(fixture.text(), CANVAS);
    fixture
        .app
        .reject_proposal(
            &proposal.summary.proposal_id,
            &proposal.summary.group_digest,
            &proposal.summary.base_revision,
        )
        .unwrap();
    fixture.arrange(edits.to_vec()).unwrap();
}

#[test]
fn a_new_section_is_written_first_and_a_new_screen_last() {
    let fixture = Fixture::new();
    fixture
        .arrange(vec![
            ArrangeEdit::AddScreen {
                file: "settings.html".into(),
                state: Some("empty".into()),
                x: 1100,
                y: 40,
                width: 390,
                height: 844,
            },
            ArrangeEdit::AddSection {
                label: "Settings".into(),
                x: 1060,
                y: 0,
                width: 500,
                height: 900,
            },
        ])
        .unwrap();
    let canvas = fixture.json();
    let nodes = canvas["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 5);
    assert_eq!(nodes[0]["type"], "group");
    assert_eq!(nodes[0]["label"], "Settings");
    assert_eq!(nodes[4]["type"], "file");
    assert_eq!(nodes[4]["file"], "settings.html");
    assert_eq!(nodes[4]["subpath"], "#empty");
    assert_eq!(nodes[4]["id"].as_str().unwrap().len(), 16);
    for file in ["README.md", "missing.html", "../other/screen.html"] {
        assert!(
            fixture
                .arrange(vec![ArrangeEdit::AddScreen {
                    file: file.into(),
                    state: None,
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10,
                }])
                .is_err(),
            "{file}"
        );
    }
    invalid(fixture.arrange(vec![ArrangeEdit::AddSection {
        label: "  ".into(),
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    }]));
}

#[test]
fn a_step_starts_from_its_id_its_data_id_or_a_fragile_structural_selector() {
    let fixture = Fixture::new();
    fixture
        .arrange(vec![
            step("login", "home", Some(fixture.login_element("<button"))),
            step("login", "home", Some(fixture.login_element("<a "))),
            step("login", "home", Some(fixture.login_element("<span"))),
            step("login", "home", Some(fixture.login_element("<p>y"))),
            step("home", "login", None),
        ])
        .unwrap();
    let canvas = fixture.json();
    let edges = canvas["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 6);
    assert_eq!(edges[0]["id"], "e1");
    assert_eq!(edges[1]["peerspec"], json!({"from": "#go"}));
    assert_eq!(edges[2]["peerspec"], json!({"from": "[data-id=\"help\"]"}));
    assert_eq!(
        edges[3]["peerspec"],
        json!({
            "from": "body > main:nth-of-type(1) > ul:nth-of-type(1) > li:nth-of-type(2) > span:nth-of-type(1)",
            "fragile": true
        })
    );
    assert_eq!(
        edges[4]["peerspec"],
        json!({"from": "#card > p:nth-of-type(2)", "fragile": true})
    );
    assert!(edges[5].get("peerspec").is_none());
    assert_eq!(edges[5]["fromNode"], "home");

    let stale = StepStart {
        revision: files::digest(b"an older screen"),
        ..fixture.login_element("<button")
    };
    assert_eq!(
        refusal(fixture.arrange(vec![step("login", "home", Some(stale))])),
        OwnChangeRefusal::DocumentChanged
    );
    let mut stand_in = fixture.login_element("<button");
    stand_in.element.stand_in = Some(crate::anchors::StandInReason::ScriptMade);
    assert_eq!(
        refusal(fixture.arrange(vec![step("login", "home", Some(stand_in))])),
        OwnChangeRefusal::StandIn
    );
    invalid(fixture.arrange(vec![step("login", "flow", None)]));
    invalid(fixture.arrange(vec![step("login", "login", None)]));
}

#[test]
fn structural_selectors_count_same_tag_siblings_under_an_implied_body() {
    let source = "<div></div><p>a</p><div><b>x</b><i>y</i><b>z</b></div>";
    let map = SourceMap::parse(source).unwrap();
    let at = |start: &str| map.element_at(source.find(start).unwrap()).unwrap();
    assert_eq!(
        step_selector(&map, at("<b>z")),
        StepSelector {
            selector: "body > div:nth-of-type(2) > b:nth-of-type(2)".into(),
            fragile: true
        }
    );
    assert_eq!(css_identifier("1a"), "\\31 a");
    assert_eq!(css_identifier("a.b"), "a\\.b");
    assert_eq!(css_string("say \"hi\""), "say \\\"hi\\\"");
}

#[test]
fn set_start_and_removing_nodes_keep_the_canvas_consistent() {
    let fixture = Fixture::new();
    fixture
        .arrange(vec![ArrangeEdit::SetStart {
            node: "home".into(),
        }])
        .unwrap();
    assert_eq!(fixture.summary(), "Set start to home");
    assert_eq!(fixture.json()["peerspec"], json!({"start": "home"}));
    invalid(fixture.arrange(vec![ArrangeEdit::SetStart {
        node: "flow".into(),
    }]));
    // Removing a section keeps its screens; removing a screen takes its steps and the start.
    fixture
        .arrange(vec![
            ArrangeEdit::RemoveNode { id: "flow".into() },
            ArrangeEdit::RemoveNode { id: "home".into() },
        ])
        .unwrap();
    let canvas = fixture.json();
    let ids: Vec<&str> = canvas["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["login"]);
    assert_eq!(canvas["edges"], json!([]));
    assert!(canvas.get("peerspec").is_none());
}

#[test]
fn undo_of_an_arrangement_restores_the_canvas_bytes() {
    let fixture = Fixture::new();
    let receipt = fixture
        .arrange(vec![ArrangeEdit::MoveNode {
            id: "login".into(),
            x: 5,
            y: 5,
        }])
        .unwrap();
    assert_ne!(fixture.text(), CANVAS);
    assert_eq!(receipt.revision, files::digest(fixture.text().as_bytes()));
    fixture.app.undo_own_change(receipt.entry_id).unwrap();
    assert_eq!(fixture.text(), CANVAS);
}

//! Rendered review: the designs a proposal contains, their changed elements, and proposal views
//! that serve the proposal's sides with live files for the rest (REQ-186.2, .3).
use super::*;
use crate::design::views::{DesignBody, DesignView, DesignViewRequest, DesignViewSource};
use crate::review::test_support::ProposalFixture;

const ORIGIN: &str = "http://peerspec-design.localhost";
const WINDOW: &str = "main";
const SCREEN: &str = "<!doctype html>\n<html>\n<head>\n<link rel=\"preload\" href=\"tokens.json\" as=\"fetch\">\n</head>\n<body>\n<p id=\"pay\">Pay</p>\n<p id=\"total\">Total</p>\n</body>\n</html>\n";
const TOKENS: &str = ":root { --brand: red; }\n";
const OTHER: &str = "<p>Other</p>\n";

/// A proposal fixture whose specification holds `screen.html` (loading `tokens.json`),
/// `other.html` and `app.js`, and a proposal that edits the screen's first paragraph, changes
/// the tokens and adds `new.html`.
struct Fixture {
    // Dropped before `proposals`, which removes the folder the workbench keeps open.
    app: Workbench,
    proposals: ProposalFixture,
    proposal_id: String,
}

impl Fixture {
    fn new() -> Self {
        let proposals = ProposalFixture::new();
        for (path, contents) in [
            ("screen.html", SCREEN),
            ("tokens.json", TOKENS),
            ("other.html", OTHER),
            ("app.js", "console.log(1);\n"),
        ] {
            std::fs::write(proposals.root.join("spec").join(path), contents).unwrap();
        }
        let app = proposals.app();
        let proposal = proposals.propose_workspace(&app, |workspace| {
            std::fs::write(
                workspace.join("screen.html"),
                SCREEN.replace(">Pay<", ">Place order<"),
            )
            .unwrap();
            std::fs::write(workspace.join("tokens.json"), ":root { --brand: blue; }\n").unwrap();
            std::fs::write(
                workspace.join("new.html"),
                "<main>\n<h1>New</h1>\n</main>\n",
            )
            .unwrap();
        });
        Self {
            proposal_id: proposal.summary.proposal_id,
            proposals,
            app,
        }
    }

    fn register(
        &self,
        relative_path: &str,
        source: DesignViewSource,
    ) -> Result<DesignView, WorkbenchError> {
        self.app.register_design_view(
            WINDOW,
            ORIGIN,
            DesignViewRequest {
                specification_id: self.proposals.specification_id.clone(),
                relative_path: relative_path.into(),
                source,
                replaces: None,
            },
            &Cancellation::new(),
        )
    }

    fn before(&self) -> DesignViewSource {
        DesignViewSource::ProposalBefore {
            proposal_id: self.proposal_id.clone(),
        }
    }

    fn after(&self) -> DesignViewSource {
        DesignViewSource::ProposalAfter {
            proposal_id: self.proposal_id.clone(),
            variant: None,
        }
    }

    /// The bytes view `view` serves for `name`, a file next to its design.
    fn served(&self, view: &DesignView, name: &str) -> Result<DesignBody, crate::DesignRefusal> {
        let design = view.url.strip_prefix(ORIGIN).unwrap();
        let folder = &design[..design.rfind('/').unwrap()];
        self.app
            .design_resource(
                WINDOW,
                &format!("{folder}/{name}"),
                None,
                &Cancellation::new(),
            )
            .map(|served| served.body)
    }

    fn design_text(&self, view: &DesignView) -> String {
        match self.app.design_resource(
            WINDOW,
            view.url.strip_prefix(ORIGIN).unwrap(),
            None,
            &Cancellation::new(),
        ) {
            Ok(served) => match served.body {
                DesignBody::Document(text) => text,
                body => panic!("the design is served as a document, not {body:?}"),
            },
            Err(refusal) => panic!("the design is served: {refusal:?}"),
        }
    }

    fn file_text(&self, view: &DesignView, name: &str) -> String {
        match self.served(view, name) {
            Ok(DesignBody::File { bytes, .. }) => String::from_utf8(bytes).unwrap(),
            other => panic!("{name} is served as a file, not {other:?}"),
        }
    }
}

/// The start tag at each offset of `offsets` in `text`.
fn start_tags(text: &str, offsets: &[u32]) -> Vec<String> {
    let map = SourceMap::parse(text).unwrap();
    offsets
        .iter()
        .map(|offset| text[map.element_at(*offset as usize).unwrap().start_tag()].to_owned())
        .collect()
}

#[test]
fn review_views_list_the_designs_with_their_changed_elements() {
    let fixture = Fixture::new();
    let views = fixture
        .app
        .design_review_views(&fixture.proposal_id, &Cancellation::new())
        .unwrap();
    assert_eq!(views.specification_id, fixture.proposals.specification_id);
    let paths: Vec<_> = views
        .screens
        .iter()
        .map(|screen| (screen.relative_path.as_str(), screen.kind))
        .collect();
    assert_eq!(
        paths,
        [
            ("new.html", EntryKind::Added),
            ("screen.html", EntryKind::Modified)
        ]
    );
    let added = &views.screens[0].changed_elements;
    assert!(added.before.is_empty());
    assert_eq!(
        start_tags("<main>\n<h1>New</h1>\n</main>\n", &added.after),
        ["<main>"]
    );
    let modified = &views.screens[1].changed_elements;
    assert_eq!(start_tags(SCREEN, &modified.before), ["<p id=\"pay\">"]);
    assert_eq!(
        start_tags(&SCREEN.replace(">Pay<", ">Place order<"), &modified.after),
        ["<p id=\"pay\">"]
    );

    assert!(matches!(
        fixture
            .app
            .design_review_views(&uuid::Uuid::new_v4().to_string(), &Cancellation::new()),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn proposal_views_serve_the_recorded_sides_and_live_files_for_the_rest() {
    let fixture = Fixture::new();
    // The files on disk change after the proposal: its sides still show what it recorded.
    let spec = fixture.proposals.root.join("spec");
    std::fs::write(spec.join("tokens.json"), ":root { --brand: green; }\n").unwrap();
    std::fs::write(spec.join("app.js"), "console.log(2);\n").unwrap();

    let before = fixture.register("screen.html", fixture.before()).unwrap();
    assert_eq!(before.revision, files::digest(SCREEN.as_bytes()));
    assert!(fixture.design_text(&before).contains(">Pay</p>"));
    assert_eq!(fixture.file_text(&before, "tokens.json"), TOKENS);
    let after = fixture.register("screen.html", fixture.after()).unwrap();
    assert!(fixture.design_text(&after).contains(">Place order</p>"));
    assert_eq!(
        fixture.file_text(&after, "tokens.json"),
        ":root { --brand: blue; }\n"
    );
    // A file the proposal does not contain is the live one on both sides.
    assert_eq!(fixture.file_text(&before, "app.js"), "console.log(2);\n");
    assert_eq!(fixture.file_text(&after, "app.js"), "console.log(2);\n");
    // The added design exists only after; on the before side the protocol refuses it as a file.
    assert!(
        fixture
            .design_text(&fixture.register("new.html", fixture.after()).unwrap())
            .contains("<h1")
    );
    assert!(matches!(
        fixture.register("new.html", fixture.before()),
        Err(WorkbenchError::NotFound(_))
    ));
}

#[test]
fn a_design_outside_the_proposal_is_shown_live() {
    let fixture = Fixture::new();
    let spec = fixture.proposals.root.join("spec");
    std::fs::write(spec.join("other.html"), "<p>Other, edited</p>\n").unwrap();
    for source in [fixture.before(), fixture.after()] {
        let view = fixture.register("other.html", source).unwrap();
        assert_eq!(view.revision, files::digest(b"<p>Other, edited</p>\n"));
        assert!(fixture.design_text(&view).contains("Other, edited"));
        // Its links into the proposal's files still get the proposal's side.
        assert!(matches!(
            fixture.served(&view, "tokens.json"),
            Ok(DesignBody::File { .. })
        ));
    }
    let after = fixture.register("other.html", fixture.after()).unwrap();
    assert_eq!(
        fixture.file_text(&after, "tokens.json"),
        ":root { --brand: blue; }\n"
    );
    // A design that is neither in the proposal nor in the inventory is refused as a live one is.
    assert!(matches!(
        fixture.register("missing.html", fixture.after()),
        Err(WorkbenchError::Unavailable(_))
    ));
}

#[test]
fn proposal_views_keep_the_script_and_navigation_rules_of_live_views() {
    let fixture = Fixture::new();
    let live = fixture
        .register(
            "screen.html",
            DesignViewSource::Live {
                expected_revision: files::digest(SCREEN.as_bytes()),
            },
        )
        .unwrap();
    let after = fixture.register("screen.html", fixture.after()).unwrap();
    assert_eq!(after.scripts, live.scripts);
    let probe_inserted =
        |view: &DesignView| fixture.design_text(view).contains("__peerspec/probe.js");
    assert_eq!(probe_inserted(&after), live.scripts);
    // Another design of the proposal is a navigation, answered with no content.
    assert!(matches!(
        fixture.served(&after, "new.html"),
        Ok(DesignBody::NoContent)
    ));
    // An after side without variation markup has no variation to show.
    assert!(matches!(
        fixture.register(
            "screen.html",
            DesignViewSource::ProposalAfter {
                proposal_id: fixture.proposal_id.clone(),
                variant: Some(1),
            },
        ),
        Err(WorkbenchError::InvalidInput(_))
    ));
}

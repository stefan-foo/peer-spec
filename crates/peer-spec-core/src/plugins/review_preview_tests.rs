//! Review previews (SPEC-035 T14): which changed files an extension can draw, and the read-only
//! request path that answers its viewer from a retained side of a change.
use super::*;
use crate::plugins::test_support::{
    install_manifest, install_program, logged, program_manifest, write_script,
};
use crate::review::test_support::ProposalFixture;
use serde_json::json;
use std::path::PathBuf;

const BEFORE: &str = "format: before\n";
const AFTER: &str = "format: after\n";

/// A proposal that modifies `order.demo.yaml`, adds `new.demo.yaml`, deletes `old.demo.yaml` and
/// modifies `model.bare.json` and `README.md`. The extension `flow` draws `.demo.yaml` files and
/// may ask `analyze` in a preview; `bare` makes requests for `.bare.json` but names no preview
/// method. Every request `flow`'s program gets is logged.
struct Fixture {
    // Dropped before `proposals`, which removes the folder the workbench keeps open.
    app: Workbench,
    proposals: ProposalFixture,
    proposal_id: String,
    log: PathBuf,
    flow_program: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let proposals = ProposalFixture::new();
        let spec = proposals.root.join("spec");
        for (path, text) in [
            ("order.demo.yaml", BEFORE),
            ("old.demo.yaml", "format: old\n"),
            ("model.bare.json", "{}\n"),
        ] {
            std::fs::write(spec.join(path), text).unwrap();
        }
        let app = proposals.app();
        let packages = proposals.root.join("packages");
        std::fs::create_dir_all(&packages).unwrap();
        let flow_program = install_manifest(
            &app,
            &packages,
            "flow",
            &program_manifest("flow", "Flow", ".demo.yaml").replace(
                "requests = true",
                "requests = true\npreview_methods = [\"analyze\"]",
            ),
        );
        let log = proposals.root.join("requests.jsonl");
        write_script(
            &flow_program,
            &json!({
                "log": log,
                "by_source": [
                    {"contains": "before", "answer": {"result": {"drawn": "before"}}},
                    {"contains": "after", "answer": {"result": {"drawn": "after"}}},
                ],
                "answers": {"simulate": {"result": {"ran": true}}},
            }),
        );
        install_program(&app, &packages, "bare", "Bare", ".bare.json");
        let proposal = proposals.propose_workspace(&app, |workspace| {
            std::fs::write(workspace.join("order.demo.yaml"), AFTER).unwrap();
            std::fs::write(workspace.join("new.demo.yaml"), AFTER).unwrap();
            std::fs::remove_file(workspace.join("old.demo.yaml")).unwrap();
            std::fs::write(workspace.join("model.bare.json"), "{\"a\": 1}\n").unwrap();
            std::fs::write(workspace.join("README.md"), "# Changed\n").unwrap();
        });
        Self {
            proposal_id: proposal.summary.proposal_id,
            proposals,
            app,
            log,
            flow_program,
        }
    }

    fn ask(
        &self,
        plugin_id: &str,
        path: &str,
        side: ReviewSide,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, WorkbenchError> {
        self.app.plugin_review_request(
            &self.proposal_id,
            plugin_id,
            path,
            side,
            method,
            &params,
            &Cancellation::new(),
        )
    }

    fn analyze(&self, path: &str, side: ReviewSide) -> Result<serde_json::Value, WorkbenchError> {
        self.ask("flow", path, side, "analyze", json!({}))
    }
}

/// Only files an active viewer claims and the review page can draw are listed, with their kind.
#[test]
fn the_review_lists_the_files_an_extension_can_draw() {
    let fixture = Fixture::new();
    let listed = fixture.app.review_viewers(&fixture.proposal_id).unwrap();
    assert_eq!(listed.specification_id, fixture.proposals.specification_id);
    let mut files: Vec<(String, EntryKind, String)> = listed
        .files
        .into_iter()
        .map(|file| (file.relative_path, file.kind, file.viewer.plugin_id))
        .collect();
    files.sort_by(|left, right| left.0.cmp(&right.0));
    // README.md has no extension viewer; the viewer of model.bare.json names no preview method.
    assert_eq!(
        files,
        vec![
            (
                "new.demo.yaml".to_owned(),
                EntryKind::Added,
                "flow".to_owned()
            ),
            (
                "old.demo.yaml".to_owned(),
                EntryKind::Deleted,
                "flow".to_owned()
            ),
            (
                "order.demo.yaml".to_owned(),
                EntryKind::Modified,
                "flow".to_owned()
            ),
        ]
    );
    let error = fixture
        .app
        .review_viewers(&uuid::Uuid::new_v4().to_string())
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Unavailable(_)), "{error:?}");
}

/// Each side is answered from its retained object, whatever the file on disk holds now.
#[test]
fn a_review_request_runs_the_program_on_the_retained_side() {
    let fixture = Fixture::new();
    // The live file moves on after the proposal; the preview still shows the recorded sides.
    std::fs::write(
        fixture.proposals.root.join("spec/order.demo.yaml"),
        "format: live\n",
    )
    .unwrap();
    let before = fixture
        .analyze("order.demo.yaml", ReviewSide::Before)
        .unwrap();
    let after = fixture
        .analyze("order.demo.yaml", ReviewSide::After)
        .unwrap();
    assert_eq!(before, json!({"drawn": "before"}));
    assert_eq!(after, json!({"drawn": "after"}));
    fixture.analyze("new.demo.yaml", ReviewSide::After).unwrap();
    fixture.analyze("old.demo.yaml", ReviewSide::Before).unwrap();

    let requests = logged(&fixture.log);
    assert_eq!(requests.len(), 4);
    assert_eq!(
        requests[0]["request"],
        json!({"version": 1, "method": "analyze", "params": {},
            "document": {"path": "order.demo.yaml", "source": BEFORE}})
    );
    assert_eq!(requests[1]["request"]["document"]["source"], AFTER);
    assert_eq!(requests[2]["request"]["document"]["path"], "new.demo.yaml");
}

/// A refused preview request never runs the program: not a method the manifest names, a side the
/// change lacks, a file it does not change, another extension, a bad method or oversized params.
#[test]
fn a_review_request_is_refused_before_the_program_runs() {
    let fixture = Fixture::new();
    let simulate = fixture
        .ask(
            "flow",
            "order.demo.yaml",
            ReviewSide::After,
            "simulate",
            json!({}),
        )
        .unwrap_err();
    assert!(
        matches!(&simulate, WorkbenchError::InvalidInput(message) if message.contains("cannot ask `simulate`")),
        "{simulate:?}"
    );
    for (path, side) in [
        ("new.demo.yaml", ReviewSide::Before),
        ("old.demo.yaml", ReviewSide::After),
        ("unchanged.demo.yaml", ReviewSide::After),
    ] {
        let error = fixture.analyze(path, side).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::NotFound(_)),
            "{path}: {error:?}"
        );
    }
    for (plugin, path) in [("bare", "order.demo.yaml"), ("flow", "model.bare.json")] {
        let error = fixture
            .ask(plugin, path, ReviewSide::After, "analyze", json!({}))
            .unwrap_err();
        assert!(
            matches!(error, WorkbenchError::Conflict(_)),
            "{plugin} {path}: {error:?}"
        );
    }
    let readme = fixture.analyze("README.md", ReviewSide::After).unwrap_err();
    assert!(matches!(readme, WorkbenchError::Conflict(_)), "{readme:?}");
    let error = fixture
        .ask(
            "flow",
            "order.demo.yaml",
            ReviewSide::After,
            "Analyze",
            json!({}),
        )
        .unwrap_err();
    assert!(
        matches!(error, WorkbenchError::InvalidInput(_)),
        "{error:?}"
    );
    let large = json!({"text": "x".repeat(1024 * 1024)});
    let error = fixture
        .ask(
            "flow",
            "order.demo.yaml",
            ReviewSide::After,
            "analyze",
            large,
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error:?}");
    let error = fixture
        .app
        .plugin_review_request(
            &uuid::Uuid::new_v4().to_string(),
            "flow",
            "order.demo.yaml",
            ReviewSide::After,
            "analyze",
            &json!({}),
            &Cancellation::new(),
        )
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Unavailable(_)), "{error:?}");
    assert!(
        logged(&fixture.log).is_empty(),
        "no refused request ran the program"
    );
}

/// A viewer that makes requests but names no preview method is not drawn, so it is not answered.
#[test]
fn a_viewer_without_preview_methods_is_not_answered() {
    let fixture = Fixture::new();
    let error = fixture
        .ask(
            "bare",
            "model.bare.json",
            ReviewSide::After,
            "analyze",
            json!({}),
        )
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message) if message.contains("no longer shown")),
        "{error:?}"
    );
}

/// The program's own error reaches the viewer as the error of its request.
#[test]
fn a_program_error_is_the_error_of_the_request() {
    let fixture = Fixture::new();
    write_script(
        &fixture.flow_program,
        &json!({"answer": {"error": {"message": "Cannot read this model."}}}),
    );
    let error = fixture
        .analyze("order.demo.yaml", ReviewSide::After)
        .unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message == "Cannot read this model."),
        "{error:?}"
    );
}

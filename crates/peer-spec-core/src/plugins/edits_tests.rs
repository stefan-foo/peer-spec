//! Viewer edits: a viewer's edit runs its extension's program and writes a changed answer as the
//! person's own change, in local history and undoable from the viewer; an unchanged, malformed
//! or stale edit writes nothing. The program is the test-only `fake-plugin`.
use super::*;
use crate::local_history::HistoryKind;
use crate::people::SELF_PERSON_ID;
use crate::plugins::test_support::{install_manifest, logged, program_manifest, write_script};
use serde_json::{Value, json};
use std::path::PathBuf;

/// A claimed file whose name no built-in kind knows, so only the extension makes it text.
const DOCUMENT: &str = "order.flowx";
const OTHER: &str = "other.flowx";
const SOURCE: &str = "flow: 1\n";
const PLUGIN: &str = "flow";

/// A specification with two `.flowx` documents and the program extension `flow` claiming them,
/// whose viewer opts in to edits (unless made [`Fixture::without_edits`]) and whose fake program
/// answers as the script says and logs every request.
struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification_id: String,
    program: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        Self::with_manifest(
            &program_manifest(PLUGIN, "Flow", ".flowx")
                .replace("requests = true", "requests = true\nedits = true"),
        )
    }

    /// The extension's manifest does not opt in to edits.
    fn without_edits() -> Self {
        Self::with_manifest(&program_manifest(PLUGIN, "Flow", ".flowx"))
    }

    fn with_manifest(manifest: &str) -> Self {
        let root = std::env::temp_dir().join(format!("peer-edits-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::create_dir_all(root.join("packages")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Readme\n").unwrap();
        std::fs::write(root.join("spec").join(DOCUMENT), SOURCE).unwrap();
        std::fs::write(root.join("spec").join(OTHER), SOURCE).unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification_id = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        let program = install_manifest(&app, &root.join("packages"), PLUGIN, manifest);
        let log = root.join("requests.jsonl");
        Self {
            root,
            app,
            specification_id,
            program,
            log,
        }
    }

    /// Makes the program answer `method` with `result`.
    fn answers(&self, method: &str, result: Value) {
        write_script(
            &self.program,
            &json!({"log": self.log, "answers": {method: {"result": result}}}),
        );
    }

    fn revision(&self, path: &str) -> String {
        self.app
            .read_document(&self.specification_id, path)
            .unwrap()
            .revision
    }

    fn text(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join("spec").join(path)).unwrap()
    }

    fn edit_at(
        &self,
        path: &str,
        revision: &str,
        method: &str,
    ) -> Result<ViewerEditReceipt, WorkbenchError> {
        self.app.edit_from_viewer(
            &self.specification_id,
            PLUGIN,
            path,
            revision,
            method,
            &json!({"name": "Order"}),
            &Cancellation::new(),
        )
    }

    fn edit(&self, path: &str, method: &str) -> Result<ViewerEditReceipt, WorkbenchError> {
        self.edit_at(path, &self.revision(path), method)
    }

    fn history(&self, path: &str) -> Vec<crate::local_history::VersionEntry> {
        self.app
            .version_history(&self.specification_id, path)
            .unwrap()
            .entries
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_viewer_edit_is_an_own_change_the_viewer_can_undo() {
    let fixture = Fixture::new();
    let viewer = fixture
        .app
        .read_document(&fixture.specification_id, DOCUMENT)
        .unwrap()
        .viewer
        .unwrap();
    assert!(viewer.requests && viewer.edits, "{viewer:?}");
    fixture.answers(
        "rename",
        json!({"source": "flow: 2\n", "changed": true, "summary": "Renamed the flow"}),
    );

    let receipt = fixture.edit(DOCUMENT, "rename").unwrap();

    let change = receipt.change.expect("an entry");
    assert_eq!(
        receipt,
        ViewerEditReceipt {
            changed: true,
            change: Some(change),
            summary: Some("Renamed the flow".into()),
        }
    );
    assert_eq!(fixture.text(DOCUMENT), "flow: 2\n");
    let request = &logged(&fixture.log)[0]["request"];
    assert_eq!(request["method"], "rename");
    assert_eq!(request["params"], json!({"name": "Order"}));
    assert_eq!(
        request["document"],
        json!({"path": DOCUMENT, "source": SOURCE})
    );
    let history = fixture.history(DOCUMENT);
    assert_eq!(history[0].entry_id, change);
    assert_eq!(history[0].kind, HistoryKind::OwnChange);
    assert_eq!(history[0].person_id.as_deref(), Some(SELF_PERSON_ID));
    assert_eq!(history[0].summary, "Renamed the flow");

    fixture
        .app
        .undo_edit_from_viewer(&fixture.specification_id, DOCUMENT, change)
        .unwrap();
    assert_eq!(fixture.text(DOCUMENT), SOURCE);
    assert_eq!(fixture.history(DOCUMENT)[0].kind, HistoryKind::Undo);
}

#[test]
fn a_read_only_viewer_cannot_undo_a_persons_change() {
    // JSON is editable as source text even when its viewer is read-only.
    let fixture = Fixture::with_manifest(&program_manifest(PLUGIN, "Flow", ".flow.json"));
    let path = "order.flow.json";
    std::fs::write(fixture.root.join("spec").join(path), r#"{"flow":1}"#).unwrap();
    let document = fixture
        .app
        .read_document(&fixture.specification_id, path)
        .unwrap();
    assert!(!document.viewer.unwrap().edits);
    let change = own_changes::write_own_change(
        &fixture.app.core,
        &fixture.specification_id,
        path,
        &document.revision,
        br#"{"flow":2}"#,
        OwnChangeRecord {
            kind: OwnChangeKind::OwnChange,
            summary: "Changed the flow".into(),
            undoes: None,
        },
    )
    .unwrap()
    .entry_id;
    assert!(matches!(
        fixture
            .app
            .undo_edit_from_viewer(&fixture.specification_id, path, change),
        Err(WorkbenchError::Conflict(_))
    ));
    assert_eq!(fixture.text(path), r#"{"flow":2}"#);
    fixture.app.undo_own_change(change).unwrap();
    assert_eq!(fixture.text(path), r#"{"flow":1}"#);
}

#[test]
fn an_edit_without_a_summary_is_named_after_the_extension() {
    let fixture = Fixture::new();
    fixture.answers("rename", json!({"source": "flow: 2\n", "changed": true}));

    let receipt = fixture.edit(DOCUMENT, "rename").unwrap();

    assert_eq!(receipt.summary.as_deref(), Some("Changed in Flow"));
    assert_eq!(fixture.history(DOCUMENT)[0].summary, "Changed in Flow");
}

#[test]
fn an_unchanged_edit_writes_nothing() {
    let fixture = Fixture::new();
    fixture.answers(
        "rename",
        json!({"source": "ignored", "changed": false, "summary": "Already named"}),
    );
    let revision = fixture.revision(DOCUMENT);

    let receipt = fixture.edit(DOCUMENT, "rename").unwrap();

    assert_eq!(
        receipt,
        ViewerEditReceipt {
            changed: false,
            change: None,
            summary: Some("Already named".into()),
        }
    );
    assert_eq!(fixture.revision(DOCUMENT), revision);
    assert!(fixture.history(DOCUMENT).is_empty());
}

#[test]
fn a_malformed_answer_is_a_readable_error_and_writes_nothing() {
    let fixture = Fixture::new();
    for result in [
        json!({"changed": true}),
        json!({"source": "flow: 2\n", "changed": "yes"}),
        json!({"source": "flow: 2\n", "changed": true, "extra": 1}),
        json!(["flow: 2\n"]),
    ] {
        fixture.answers("rename", result.clone());
        let error = fixture.edit(DOCUMENT, "rename").unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::InvalidInput(message) if message.starts_with("Flow answered the edit wrongly")),
            "{result}: {error:?}"
        );
    }
    assert_eq!(fixture.text(DOCUMENT), SOURCE);
    assert!(fixture.history(DOCUMENT).is_empty());
}

#[test]
fn a_viewer_whose_manifest_does_not_opt_in_cannot_edit() {
    let fixture = Fixture::without_edits();
    let viewer = fixture
        .app
        .read_document(&fixture.specification_id, DOCUMENT)
        .unwrap()
        .viewer
        .unwrap();
    assert!(viewer.requests && !viewer.edits, "{viewer:?}");
    fixture.answers("rename", json!({"source": "flow: 2\n", "changed": true}));

    let error = fixture.edit(DOCUMENT, "rename").unwrap_err();

    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error:?}");
    assert!(logged(&fixture.log).is_empty());
    assert_eq!(fixture.text(DOCUMENT), SOURCE);
    assert!(fixture.history(DOCUMENT).is_empty());
}

#[test]
fn a_stale_revision_is_refused_before_the_program_runs() {
    let fixture = Fixture::new();
    fixture.answers("rename", json!({"source": "flow: 2\n", "changed": true}));
    let shown = fixture.revision(DOCUMENT);
    std::fs::write(fixture.root.join("spec").join(DOCUMENT), "flow: 3\n").unwrap();

    let error = fixture.edit_at(DOCUMENT, &shown, "rename").unwrap_err();

    assert!(
        matches!(
            error,
            WorkbenchError::OwnChangeRefused {
                refusal: OwnChangeRefusal::DocumentChanged,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(logged(&fixture.log).is_empty());
    assert_eq!(fixture.text(DOCUMENT), "flow: 3\n");
}

#[test]
fn a_viewer_undoes_only_changes_of_its_own_document() {
    let fixture = Fixture::new();
    fixture.answers("rename", json!({"source": "flow: 2\n", "changed": true}));
    let other = fixture.edit(OTHER, "rename").unwrap().change.unwrap();

    let error = fixture
        .app
        .undo_edit_from_viewer(&fixture.specification_id, DOCUMENT, other)
        .unwrap_err();

    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains(DOCUMENT)),
        "{error:?}"
    );
    assert_eq!(fixture.text(OTHER), "flow: 2\n");
    let missing = fixture
        .app
        .undo_edit_from_viewer(&fixture.specification_id, DOCUMENT, other + 100)
        .unwrap_err();
    assert!(
        matches!(
            missing,
            WorkbenchError::OwnChangeRefused {
                refusal: OwnChangeRefusal::NoLongerInHistory,
                ..
            }
        ),
        "{missing:?}"
    );
}

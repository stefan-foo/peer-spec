//! Artifact authorization and path validation, using the installed fake program where needed.
use super::*;
use crate::plugins::test_support::{install_manifest, logged, program_manifest, write_script};
use serde_json::json;

struct Fixture {
    root: PathBuf,
    app: Workbench,
    specification: String,
    program: PathBuf,
    log: PathBuf,
    image: PathBuf,
}

impl Fixture {
    fn new(opted_in: bool) -> Self {
        let root = std::env::temp_dir().join(format!("peer-artifacts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        let root = platform::canonicalize(&root).unwrap();
        std::fs::create_dir(root.join("packages")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Readme\n").unwrap();
        std::fs::write(root.join("spec/model.flowx"), "flow: 1\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let specification = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        let manifest = program_manifest("flow", "Flow", ".flowx").replace(
            "requests = true",
            &format!(
                "requests = true\nreveal_artifacts = {opted_in}\npreview_methods = [\"analyze\"]"
            ),
        );
        let program = install_manifest(&app, &root.join("packages"), "flow", &manifest);
        let log = root.join("requests.jsonl");
        let image = root.join("original.png");
        std::fs::write(&image, b"\x89PNG\r\n\x1a\noriginal render bytes").unwrap();
        write_script(
            &program,
            &json!({"log": log, "answers": {"artifact.resolve": {"result": {"path": image}}}}),
        );
        Self {
            root,
            app,
            specification,
            program,
            log,
            image,
        }
    }

    fn revision(&self) -> String {
        self.app
            .read_document(&self.specification, "model.flowx")
            .unwrap()
            .revision
    }

    fn resolve(&self, revision: &str, id: &str) -> Result<PathBuf, WorkbenchError> {
        self.app.resolve_viewer_artifact(
            &self.specification,
            "flow",
            "model.flowx",
            revision,
            id,
            &Cancellation::new(),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.app.close();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn artifact_reveal_resolves_only_through_the_installed_program() {
    let fixture = Fixture::new(true);
    assert_eq!(
        fixture
            .resolve(&fixture.revision(), "r123456-12345678")
            .unwrap(),
        fixture.image
    );
    let request = &logged(&fixture.log)[0]["request"];
    assert_eq!(request["method"], "artifact.resolve");
    assert_eq!(request["params"], json!({"id": "r123456-12345678"}));
    assert_eq!(
        request["document"],
        json!({"path": "model.flowx", "source": "flow: 1\n"})
    );
    let claims = fixture.app.core.plugin_claims().unwrap();
    assert!(!claims.previewer("model.flowx").unwrap().0.reveal_artifacts);
}

#[test]
fn artifact_reveal_refuses_unapproved_stale_or_disabled_viewers_before_running() {
    let unapproved = Fixture::new(false);
    assert!(
        unapproved
            .resolve(&unapproved.revision(), "render1")
            .is_err()
    );
    assert!(logged(&unapproved.log).is_empty());
    let fixture = Fixture::new(true);
    let revision = fixture.revision();
    assert!(fixture.resolve("stale", "render1").is_err());
    for id in [
        "",
        "../image",
        "C:\\image.png",
        "https://image",
        "image.png",
        &"a".repeat(129),
    ] {
        assert!(fixture.resolve(&revision, id).is_err(), "{id}");
    }
    fixture.app.set_plugin_enabled("flow", false).unwrap();
    assert!(fixture.resolve(&revision, "render1").is_err());
    assert!(logged(&fixture.log).is_empty());
}

#[test]
fn artifact_reveal_rejects_unexpected_answers_paths_directories_and_wrong_content() {
    let fixture = Fixture::new(true);
    for result in [
        json!(null),
        json!({"path": fixture.image, "method": "open"}),
        json!({"path": "https://example.com/render.png"}),
        json!({"path": "file:///render.png"}),
        json!({"path": "relative.png"}),
        json!({"path": r"\\server\share\render.png"}),
        json!({"path": fixture.root.join("missing.png")}),
        json!({"path": fixture.root.join("sub/../original.png")}),
    ] {
        assert!(artifact_path(result.clone()).is_err(), "{result}");
    }
    let directory = fixture.root.join("directory.png");
    std::fs::create_dir(&directory).unwrap();
    assert!(artifact_path(json!({"path": directory})).is_err());
    std::fs::write(&fixture.image, b"not an image").unwrap();
    write_script(
        &fixture.program,
        &json!({"answers": {"artifact.resolve": {"result": {"path": fixture.image}}}}),
    );
    assert!(fixture.resolve(&fixture.revision(), "render1").is_err());
}

#[test]
fn artifact_reveal_rejects_file_links_linked_ancestors_and_hard_links() {
    let fixture = Fixture::new(true);
    let link = fixture.root.join("linked.png");
    platform::symlink(&fixture.image, &link).unwrap();
    assert!(artifact_path(json!({"path": link})).is_err());
    let linked_dir = fixture.root.join("linked");
    platform::symlink(&fixture.root, &linked_dir).unwrap();
    assert!(artifact_path(json!({"path": linked_dir.join("original.png")})).is_err());
    std::fs::hard_link(&fixture.image, fixture.root.join("hard.png")).unwrap();
    assert!(artifact_path(json!({"path": fixture.image})).is_err());
}

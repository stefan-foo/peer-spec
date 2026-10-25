use super::package::tests::{TestEntry, manifest_text, zip_of};
use super::*;

/// A workbench with one specification and a folder for package files, removed when dropped
/// (the workbench first).
struct Fixture {
    app: Option<Workbench>,
    spec: String,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("peer-plugins-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::create_dir_all(root.join("packages")).unwrap();
        std::fs::write(root.join("spec/README.md"), "# Readme\n").unwrap();
        std::fs::write(root.join("spec/model.hello.json"), "{\"hello\":1}\n").unwrap();
        std::fs::write(root.join("spec/data.json"), "{}\n").unwrap();
        std::fs::write(root.join("spec/system.c4x"), "workspace {}\n").unwrap();
        let app = Workbench::new(root.join("state").to_str().unwrap()).unwrap();
        let spec = app
            .open_specification(root.join("spec").to_str().unwrap())
            .unwrap()
            .id;
        Self {
            app: Some(app),
            spec,
            root,
        }
    }

    fn app(&self) -> &Workbench {
        self.app.as_ref().unwrap()
    }

    /// Writes a package of extension `id` claiming `suffix`, with `extra` files, and returns its
    /// path.
    fn package(
        &self,
        id: &str,
        name: &str,
        version: &str,
        suffix: &str,
        extra: &[(&str, &[u8])],
    ) -> String {
        let manifest = manifest_text(id, name, version, suffix);
        let mut entries = vec![
            TestEntry::File("plugin.toml", manifest.as_bytes()),
            TestEntry::File("viewer.html", b"<!doctype html><p>viewer</p>"),
        ];
        entries.extend(
            extra
                .iter()
                .map(|(name, bytes)| TestEntry::File(name, bytes)),
        );
        let path = self
            .root
            .join("packages")
            .join(format!("{id}-{version}-{}.zip", uuid::Uuid::new_v4()));
        std::fs::write(&path, zip_of(&entries)).unwrap();
        path.to_str().unwrap().to_owned()
    }

    /// Inspects and installs the package at `path`.
    fn install(&self, path: &str) -> InstalledPlugin {
        let preview = self.app().inspect_plugin_package(path).unwrap();
        self.app().install_plugin(path, &preview.checksum).unwrap()
    }

    fn installed_folder(&self, id: &str) -> PathBuf {
        self.root.join("state").join("plugins").join(id)
    }

    fn entry(&self, relative: &str) -> crate::DocumentEntry {
        self.app()
            .list_documents(&self.spec)
            .unwrap()
            .into_iter()
            .find(|entry| entry.relative_path == relative)
            .unwrap()
    }

    fn kind(&self, relative: &str) -> DocumentKind {
        self.entry(relative).kind
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.app.take());
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn inspect_then_install_lists_the_extension_enabled_and_announces_it() {
    let fixture = Fixture::new();
    let path = fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]);
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    assert_eq!(
        preview,
        PluginPackagePreview {
            id: "hello-viewer".into(),
            name: "Hello viewer".into(),
            version: "1.0.0".into(),
            publisher: "Tests".into(),
            description: None,
            viewers: vec![".hello.json".into()],
            checksum: crate::files::digest(&std::fs::read(&path).unwrap()),
            installed_version: None,
        }
    );
    assert!(fixture.app().plugins().unwrap().is_empty());
    let before = fixture.app().latest_change_sequence();
    let installed = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap();
    assert!(installed.enabled);
    assert_eq!(installed.problem, None);
    assert!(fixture.app().latest_change_sequence() > before);
    assert_eq!(fixture.app().plugins().unwrap(), vec![installed]);
    assert!(
        fixture
            .installed_folder("hello-viewer")
            .join("viewer.html")
            .is_file()
    );
    let leftovers: Vec<_> = std::fs::read_dir(fixture.root.join("state/plugins"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec![std::ffi::OsString::from("hello-viewer")]);
}

#[test]
fn a_package_that_changed_after_inspection_is_not_installed() {
    let fixture = Fixture::new();
    let path = fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]);
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    let replacement = fixture.package("hello-viewer", "Hello viewer", "1.0.1", ".hello.json", &[]);
    std::fs::copy(&replacement, &path).unwrap();
    let error = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Conflict(_)), "{error:?}");
    assert!(fixture.app().plugins().unwrap().is_empty());
    assert!(!fixture.installed_folder("hello-viewer").exists());
}

#[test]
fn installing_another_version_replaces_the_installed_one() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package(
        "hello-viewer",
        "Hello viewer",
        "1.0.0",
        ".hello.json",
        &[("old.js", b"old")],
    ));
    let path = fixture.package("hello-viewer", "Hello viewer", "2.0.0", ".hello.json", &[]);
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    assert_eq!(preview.installed_version.as_deref(), Some("1.0.0"));
    let installed = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap();
    assert_eq!(installed.version, "2.0.0");
    assert_eq!(installed.checksum, preview.checksum);
    let listed = fixture.app().plugins().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "2.0.0");
    assert!(
        !fixture
            .installed_folder("hello-viewer")
            .join("old.js")
            .exists()
    );
    assert_eq!(
        std::fs::read_dir(fixture.root.join("state/plugins"))
            .unwrap()
            .count(),
        1,
        "the earlier version's folder is removed"
    );
}

#[test]
fn installing_another_version_keeps_an_extension_that_was_turned_off_off() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    fixture.app().set_plugin_enabled("hello-viewer", false).unwrap();
    let path = fixture.package("hello-viewer", "Hello viewer", "2.0.0", ".hello.json", &[]);
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    let installed = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap();
    assert_eq!(installed.version, "2.0.0");
    assert!(!installed.enabled);
    assert_eq!(installed.problem, None);
}

#[test]
fn a_claimed_suffix_keeps_a_second_extension_off_until_the_first_is_off() {
    let fixture = Fixture::new();
    let first = fixture.install(&fixture.package("alpha", "Alpha", "1.0.0", ".hello.json", &[]));
    assert!(first.enabled);
    let second = fixture.install(&fixture.package("beta", "Beta", "1.0.0", ".hello.json", &[]));
    assert!(!second.enabled);
    assert_eq!(
        second.problem.as_deref(),
        Some("Alpha already opens .hello.json files.")
    );
    let error = fixture.app().set_plugin_enabled("beta", true).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message) if message.contains("Alpha")),
        "{error:?}"
    );
    let listed = fixture.app().plugins().unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|p| (p.id.as_str(), p.enabled))
            .collect::<Vec<_>>(),
        vec![("alpha", true), ("beta", false)]
    );
    assert!(
        !fixture
            .app()
            .set_plugin_enabled("alpha", false)
            .unwrap()
            .enabled
    );
    let enabled = fixture.app().set_plugin_enabled("beta", true).unwrap();
    assert!(enabled.enabled);
    assert_eq!(enabled.problem, None);
    let viewer = fixture
        .app()
        .read_document(&fixture.spec, "model.hello.json")
        .unwrap()
        .viewer
        .unwrap();
    assert_eq!(viewer.plugin_id, "beta");
    let error = fixture
        .app()
        .set_plugin_enabled("missing", true)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
}

#[test]
fn uninstalling_removes_the_folder_and_the_entry() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    let before = fixture.app().latest_change_sequence();
    fixture.app().uninstall_plugin("hello-viewer").unwrap();
    assert!(fixture.app().latest_change_sequence() > before);
    assert!(fixture.app().plugins().unwrap().is_empty());
    assert!(!fixture.installed_folder("hello-viewer").exists());
    let error = fixture.app().uninstall_plugin("hello-viewer").unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
}

#[test]
fn assets_are_served_only_for_enabled_extensions_and_paths_inside_them() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package(
        "hello-viewer",
        "Hello viewer",
        "1.0.0",
        ".hello.json",
        &[("assets/app.js", b"run()")],
    ));
    let page = fixture
        .app()
        .plugin_asset("hello-viewer", "viewer.html")
        .unwrap();
    assert_eq!(page.mime, "text/html");
    assert_eq!(page.bytes, b"<!doctype html><p>viewer</p>");
    let script = fixture
        .app()
        .plugin_asset("hello-viewer", "assets/app.js")
        .unwrap();
    assert_eq!(
        (script.mime.as_str(), script.bytes.as_slice()),
        ("text/javascript", b"run()".as_slice())
    );
    std::fs::write(fixture.root.join("state/secret.txt"), "secret").unwrap();
    for (id, path) in [
        ("hello-viewer", "../secret.txt"),
        ("hello-viewer", "../../state/plugins.json"),
        ("hello-viewer", "/etc/passwd"),
        ("hello-viewer", "assets\\app.js"),
        ("hello-viewer", "C:/Windows/win.ini"),
        ("hello-viewer", "missing.js"),
        ("hello-viewer", "assets"),
        ("hello-viewer", ""),
        ("other", "viewer.html"),
        ("..", "secret.txt"),
    ] {
        let error = fixture.app().plugin_asset(id, path).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::NotFound(_)),
            "{id}/{path}: {error:?}"
        );
    }
    fixture
        .app()
        .set_plugin_enabled("hello-viewer", false)
        .unwrap();
    let error = fixture
        .app()
        .plugin_asset("hello-viewer", "viewer.html")
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
}

#[test]
fn claimed_files_are_listed_and_read_as_source_text_with_their_viewer() {
    let fixture = Fixture::new();
    assert!(matches!(
        fixture.kind("system.c4x"),
        DocumentKind::Unsupported
    ));
    assert!(
        fixture
            .app()
            .read_document(&fixture.spec, "system.c4x")
            .is_err()
    );
    fixture.install(&fixture.package("c4", "C4 viewer", "1.0.0", ".c4x", &[]));
    fixture.install(&fixture.package("json", "JSON cards", "1.0.0", ".json", &[]));
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));

    assert!(matches!(
        fixture.kind("system.c4x"),
        DocumentKind::SourceText
    ));
    let document = fixture
        .app()
        .read_document(&fixture.spec, "system.c4x")
        .unwrap();
    assert_eq!(document.source, "workspace {}\n");
    let c4 = PluginViewer {
        plugin_id: "c4".into(),
        plugin_name: "C4 viewer".into(),
        entry: "viewer.html".into(),
    };
    assert_eq!(document.viewer, Some(c4.clone()));
    assert_eq!(fixture.entry("system.c4x").viewer, Some(c4));
    assert_eq!(fixture.entry("README.md").viewer, None);
    assert_eq!(
        fixture
            .app()
            .document_revision(&fixture.spec, "system.c4x")
            .unwrap(),
        document.revision
    );
    // The longest claimed suffix wins, case-insensitively on the file name.
    std::fs::write(fixture.root.join("spec/Other.HELLO.JSON"), "{}\n").unwrap();
    let viewer_of = |relative: &str| {
        fixture
            .app()
            .read_document(&fixture.spec, relative)
            .unwrap()
            .viewer
            .map(|viewer| viewer.plugin_id)
    };
    assert_eq!(
        viewer_of("model.hello.json").as_deref(),
        Some("hello-viewer")
    );
    assert_eq!(
        viewer_of("Other.HELLO.JSON").as_deref(),
        Some("hello-viewer")
    );
    assert_eq!(viewer_of("data.json").as_deref(), Some("json"));
    assert_eq!(viewer_of("README.md"), None);

    fixture.app().set_plugin_enabled("c4", false).unwrap();
    assert!(matches!(
        fixture.kind("system.c4x"),
        DocumentKind::Unsupported
    ));
    assert_eq!(fixture.entry("system.c4x").viewer, None);
    assert!(
        fixture
            .app()
            .read_document(&fixture.spec, "system.c4x")
            .is_err()
    );
    fixture
        .app()
        .set_plugin_enabled("hello-viewer", false)
        .unwrap();
    assert_eq!(viewer_of("model.hello.json").as_deref(), Some("json"));
}

#[test]
fn a_missing_installed_folder_is_listed_with_a_problem_and_never_used() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    std::fs::remove_dir_all(fixture.installed_folder("hello-viewer")).unwrap();
    let listed = fixture.app().plugins().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "hello-viewer");
    assert!(listed[0].enabled);
    assert!(listed[0].problem.as_deref().unwrap().contains("missing"));
    let document = fixture
        .app()
        .read_document(&fixture.spec, "model.hello.json")
        .unwrap();
    assert_eq!(document.viewer, None);
    let error = fixture
        .app()
        .plugin_asset("hello-viewer", "viewer.html")
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
    fixture.app().uninstall_plugin("hello-viewer").unwrap();
    assert!(fixture.app().plugins().unwrap().is_empty());
}

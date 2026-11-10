use super::package::tests::{TestEntry, manifest_text, zip_of};
use super::test_support::{
    install_program, logged, package_with, program_entry, program_manifest, write_script,
};
use super::*;
use serde_json::json;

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
            program: false,
            agent_tools: false,
            validators: Vec::new(),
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
    fixture
        .app()
        .set_plugin_enabled("hello-viewer", false)
        .unwrap();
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
    let leftovers: Vec<_> =
        std::fs::read_dir(fixture.installed_folder("hello-viewer").parent().unwrap())
            .unwrap()
            .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// A file in use (a running program on Windows) refuses the whole uninstall: nothing of the
/// installed folder is deleted and the extension stays installed and usable.
#[cfg(windows)]
#[test]
fn uninstalling_an_extension_with_a_file_in_use_changes_nothing() {
    use std::os::windows::fs::OpenOptionsExt;
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    let folder = fixture.installed_folder("hello-viewer");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(folder.join("plugin.toml"))
        .unwrap();
    fixture.app().uninstall_plugin("hello-viewer").unwrap_err();
    drop(held);
    let listed = fixture.app().plugins().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].problem, None, "{listed:?}");
    assert!(folder.join("plugin.toml").is_file());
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
        requests: false,
        edits: false,
        request_snapshots: false,
        reveal_artifacts: false,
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

impl Fixture {
    fn packages(&self) -> PathBuf {
        self.root.join("packages")
    }

    /// The installed program of extension `id`.
    fn installed_program(&self, id: &str) -> PathBuf {
        program_entry(id)
            .split('/')
            .fold(self.installed_folder(id), |path, part| path.join(part))
    }

    /// Installs the program extension `flow` (`.demo.yaml`, see
    /// [`super::test_support::program_manifest`]) with a fake program that answers as `script`
    /// says and logs to the returned file, and writes `spec/order.demo.yaml`.
    fn install_flow(&self, mut script: serde_json::Value) -> PathBuf {
        std::fs::write(self.root.join("spec/order.demo.yaml"), "flow: 1\n").unwrap();
        let program = install_program(self.app(), &self.packages(), "flow", "Flow", ".demo.yaml");
        let log = self
            .root
            .join(format!("requests-{}.jsonl", uuid::Uuid::new_v4()));
        script["log"] = json!(log);
        write_script(&program, &script);
        log
    }

    /// A viewer request of `flow` for `order.demo.yaml` at its current revision.
    fn ask_flow(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, WorkbenchError> {
        let revision = self
            .app()
            .document_revision(&self.spec, "order.demo.yaml")
            .unwrap();
        self.app().plugin_request(
            &self.spec,
            "flow",
            "order.demo.yaml",
            &revision,
            method,
            &params,
            &Cancellation::new(),
        )
    }
}

/// SPEC-031 §1: a program extension installs on, lists its program, tools and validators, and
/// gives the core its program, tool flag and note through the claims.
#[test]
fn a_program_extension_installs_active_with_its_program_tools_and_note() {
    let fixture = Fixture::new();
    let path = package_with(
        &fixture.packages(),
        &program_manifest("flow", "Flow", ".demo.yaml"),
        Some(&program_entry("flow")),
    );
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    assert!(preview.program && preview.agent_tools);
    assert_eq!(preview.validators, vec![".demo.yaml".to_owned()]);
    let installed = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap();
    assert!(installed.enabled && installed.program && installed.agent_tools);
    assert_eq!(installed.validators, vec![".demo.yaml".to_owned()]);
    assert_eq!(installed.problem, None);

    let claims = fixture.app().core.plugin_claims().unwrap();
    let expected = fixture.installed_program("flow");
    assert_eq!(
        claims.programs(),
        [ActiveProgram {
            id: "flow".into(),
            name: "Flow".into(),
            checksum: preview.checksum.clone(),
            program: expected.clone(),
            agent_tools: true,
            request_session: false,
            agent_note: Some("Flow note.".into()),
        }]
    );
    assert!(expected.is_absolute() && expected.is_file());
    assert_eq!(
        claims
            .validator("models/Order.DEMO.yaml")
            .map(|program| program.id.as_str()),
        Some("flow")
    );
    assert!(claims.validator("README.md").is_none());
    std::fs::write(fixture.root.join("spec/order.demo.yaml"), "flow: 1\n").unwrap();
    let viewer = fixture
        .app()
        .read_document(&fixture.spec, "order.demo.yaml")
        .unwrap()
        .viewer
        .unwrap();
    assert!(viewer.requests);

    fixture.app().set_plugin_enabled("flow", false).unwrap();
    assert!(
        fixture
            .app()
            .core
            .plugin_claims()
            .unwrap()
            .programs()
            .is_empty()
    );
}

/// SPEC-031 §1: a package without a program for this computer installs, is listed with that
/// problem and is never active; one that names this computer's program must contain it.
#[test]
fn a_program_extension_without_a_program_for_this_computer_is_never_active() {
    let fixture = Fixture::new();
    let system = manifest::current_system();
    let other = manifest::PROGRAM_SYSTEMS
        .iter()
        .find(|candidate| **candidate != system)
        .unwrap();
    let manifest = program_manifest("flow", "Flow", ".demo.yaml")
        .replace(&format!("{system} = "), &format!("{other} = "));
    let path = package_with(&fixture.packages(), &manifest, None);
    let preview = fixture.app().inspect_plugin_package(&path).unwrap();
    let installed = fixture
        .app()
        .install_plugin(&path, &preview.checksum)
        .unwrap();
    assert!(!installed.enabled);
    assert_eq!(installed.name, "Flow");
    assert_eq!(installed.problem.as_deref(), Some(NO_PROGRAM));
    assert_eq!(fixture.app().plugins().unwrap(), vec![installed]);
    let error = fixture.app().set_plugin_enabled("flow", true).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Conflict(message) if message == NO_PROGRAM),
        "{error:?}"
    );
    assert!(
        fixture
            .app()
            .core
            .plugin_claims()
            .unwrap()
            .programs()
            .is_empty()
    );
    std::fs::write(fixture.root.join("spec/order.demo.yaml"), "flow: 1\n").unwrap();
    assert_eq!(fixture.entry("order.demo.yaml").viewer, None);

    let missing = package_with(
        &fixture.packages(),
        &program_manifest("flow", "Flow", ".demo.yaml"),
        None,
    );
    let error = fixture.app().inspect_plugin_package(&missing).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message.contains("for this computer is not in the package")),
        "{error:?}"
    );
}

/// SPEC-031 §1: on Unix the installed program is executable (`0755`).
#[cfg(unix)]
#[test]
fn the_installed_program_is_executable() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let program = install_program(
        fixture.app(),
        &fixture.packages(),
        "flow",
        "Flow",
        ".demo.yaml",
    );
    let mode = std::fs::metadata(&program).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

/// SPEC-031 §2, §3: a viewer request runs the program once with the document's saved text, a
/// cleared environment and a run folder that is removed afterwards; stderr is not part of the
/// answer.
#[test]
fn a_viewer_request_sends_the_document_to_the_program_and_returns_its_result() {
    let fixture = Fixture::new();
    let log = fixture.install_flow(json!({
        "answers": {"analyze": {"result": {"model": 7}}},
        "stderr": "diagnostic detail",
    }));
    let answer = fixture.ask_flow("analyze", json!({"depth": 2})).unwrap();
    assert_eq!(answer, json!({"model": 7}));

    let requests = logged(&log);
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request["argv"].as_array().unwrap().len(), 2);
    assert_eq!(request["argv"][1], "request");
    assert_eq!(
        request["request"],
        json!({"version": 1, "method": "analyze", "params": {"depth": 2},
            "document": {"path": "order.demo.yaml", "source": "flow: 1\n"}})
    );
    let environment = request["env"].as_object().unwrap();
    let kept = [
        "path",
        "systemroot",
        "home",
        "userprofile",
        "lang",
        "temp",
        "tmp",
        "tmpdir",
    ];
    for name in environment.keys() {
        assert!(kept.contains(&name.to_lowercase().as_str()), "{name}");
    }
    let cwd = request["cwd"].as_str().unwrap();
    assert!(
        Path::new(cwd).starts_with(fixture.root.join("state").join("plugin-runs")),
        "{cwd}"
    );
    for name in ["TEMP", "TMP", "TMPDIR"] {
        assert_eq!(environment[name], cwd, "{name}");
    }
    let leftovers = std::fs::read_dir(fixture.root.join("state/plugin-runs"))
        .unwrap()
        .count();
    assert_eq!(leftovers, 0, "the run folder is removed");
}

#[cfg(windows)]
#[test]
fn request_sessions_keep_children_between_replies_and_stop_them_on_disable_and_close() {
    use super::test_support::{install_manifest, program_manifest};
    use crate::platform::fixtures::process_is_gone;
    let fixture = Fixture::new();
    std::fs::write(fixture.root.join("spec/order.demo.yaml"), "flow: 1\n").unwrap();
    let manifest = program_manifest("flow", "Flow", ".demo.yaml")
        .replace("[program]\n", "[program]\nrequest_mode = \"session\"\n");
    install_manifest(fixture.app(), &fixture.packages(), "flow", &manifest);
    let first = fixture.ask_flow("child", json!({})).unwrap();
    let pid = first["pid"].as_u64().unwrap() as u32;
    let child = first["child"].as_u64().unwrap() as u32;
    assert_eq!(first["host_session"], "1");
    assert!(
        !process_is_gone(child),
        "the child survives the creating reply"
    );
    let second = fixture.ask_flow("status", json!({})).unwrap();
    assert_eq!(second["pid"], first["pid"], "one host-owned session");
    assert_eq!(second["request"]["document"]["source"], "flow: 1\n");
    // A queued caller gets its full execution budget after the preceding request finishes.
    std::thread::scope(|scope| {
        let first = scope.spawn(|| fixture.ask_flow("status", json!({"wait_ms":6500})));
        std::thread::sleep(std::time::Duration::from_millis(100));
        let second = fixture.ask_flow("status", json!({"wait_ms":6500})).unwrap();
        assert_eq!(second["pid"].as_u64(), Some(pid as u64));
        assert_eq!(
            first.join().unwrap().unwrap()["pid"].as_u64(),
            Some(pid as u64)
        );
    });
    let cancelled = Cancellation::new();
    std::thread::scope(|scope| {
        let signal = cancelled.clone();
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            signal.cancel();
        });
        let revision = fixture
            .app()
            .document_revision(&fixture.spec, "order.demo.yaml")
            .unwrap();
        assert!(matches!(
            fixture.app().plugin_request(
                &fixture.spec,
                "flow",
                "order.demo.yaml",
                &revision,
                "status",
                &json!({"wait_ms":150}),
                &cancelled
            ),
            Err(WorkbenchError::Cancelled(_))
        ));
    });
    assert!(
        !process_is_gone(child),
        "a cancelled status call must not kill an earlier render"
    );
    assert_eq!(
        fixture.ask_flow("status", json!({})).unwrap()["pid"],
        first["pid"],
        "the cancelled reply was drained"
    );
    fixture.app().set_plugin_enabled("flow", false).unwrap();
    assert!(process_is_gone(pid));
    assert!(process_is_gone(child));
    assert!(fixture.ask_flow("status", json!({})).is_err());
    fixture.app().set_plugin_enabled("flow", true).unwrap();
    let restarted = fixture.ask_flow("child", json!({})).unwrap();
    let child = restarted["child"].as_u64().unwrap() as u32;
    assert!(!process_is_gone(child));
    fixture.app().close().unwrap();
    assert!(process_is_gone(child));
}

#[cfg(windows)]
#[test]
fn request_sessions_refuse_mismatched_replies_and_never_replay_a_request() {
    use super::test_support::{install_manifest, program_manifest};
    let fixture = Fixture::new();
    std::fs::write(fixture.root.join("spec/order.demo.yaml"), "flow: 1\n").unwrap();
    let manifest = program_manifest("flow", "Flow", ".demo.yaml")
        .replace("[program]\n", "[program]\nrequest_mode = \"session\"\n");
    install_manifest(fixture.app(), &fixture.packages(), "flow", &manifest);
    let first = fixture.ask_flow("status", json!({})).unwrap();
    assert!(
        fixture
            .ask_flow("mismatch", json!({}))
            .unwrap_err()
            .to_string()
            .contains("different request")
    );
    let next = fixture.ask_flow("status", json!({})).unwrap();
    assert_ne!(
        first["pid"], next["pid"],
        "only a new explicit call restarts the session"
    );
}

/// SPEC-031 §3: the core refuses a request for another revision, a document another extension
/// draws, a viewer without requests, a bad method or oversized parameters, without running the
/// program.
#[test]
fn viewer_requests_are_refused_before_the_program_runs() {
    let fixture = Fixture::new();
    let log = fixture.install_flow(json!({}));
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    let ask =
        |plugin: &str, path: &str, revision: &str, method: &str, params: serde_json::Value| {
            fixture.app().plugin_request(
                &fixture.spec,
                plugin,
                path,
                revision,
                method,
                &params,
                &Cancellation::new(),
            )
        };
    let revision = fixture
        .app()
        .document_revision(&fixture.spec, "order.demo.yaml")
        .unwrap();
    let hello = fixture
        .app()
        .document_revision(&fixture.spec, "model.hello.json")
        .unwrap();
    for (plugin, path, revision) in [
        ("flow", "order.demo.yaml", "stale"),
        ("flow", "model.hello.json", hello.as_str()),
        ("hello-viewer", "order.demo.yaml", revision.as_str()),
    ] {
        let error = ask(plugin, path, revision, "analyze", json!({})).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::Conflict(_)),
            "{plugin} {path}: {error:?}"
        );
    }
    let no_requests = ask(
        "hello-viewer",
        "model.hello.json",
        &hello,
        "analyze",
        json!({}),
    )
    .unwrap_err();
    assert!(
        matches!(&no_requests, WorkbenchError::InvalidInput(message) if message.contains("does not make requests")),
        "{no_requests:?}"
    );
    for method in ["", "Analyze", "1st", "a b", &"a".repeat(65)] {
        let error = ask("flow", "order.demo.yaml", &revision, method, json!({})).unwrap_err();
        assert!(
            matches!(error, WorkbenchError::InvalidInput(_)),
            "{method}: {error:?}"
        );
    }
    let large = json!({"text": "x".repeat(1024 * 1024)});
    let error = ask("flow", "order.demo.yaml", &revision, "analyze", large).unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error:?}");
    assert!(
        logged(&log).is_empty(),
        "no refused request ran the program"
    );
    ask(
        "flow",
        "order.demo.yaml",
        &revision,
        &"a".repeat(64),
        json!({}),
    )
    .unwrap();
    assert_eq!(logged(&log).len(), 1);
}

/// SPEC-031 §2: an error answer reaches the viewer as the program's message; anything that is
/// not one answer object is "<name> did not answer".
#[test]
fn a_program_that_does_not_answer_properly_is_unavailable() {
    let fixture = Fixture::new();
    fixture.install_flow(json!({"answer": {"error": {"message": "Unknown step."}}}));
    let error = fixture.ask_flow("simulate", json!({})).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::InvalidInput(message) if message == "Unknown step."),
        "{error:?}"
    );
    let program = fixture.installed_program("flow");
    for (script, detail) in [
        (json!({"exit_code": 1}), "it exited with an error."),
        (
            json!({"raw": "not json"}),
            "its answer is not a result or error object.",
        ),
        (
            json!({"raw": "{\"result\": 1, \"error\": {\"message\": \"x\"}}"}),
            "its answer is not a result or error object.",
        ),
        (
            json!({"stdout_bytes": 8 * 1024 * 1024 + 1}),
            "its answer is larger than 8 MiB.",
        ),
    ] {
        write_script(&program, &script);
        let error = fixture.ask_flow("analyze", json!({})).unwrap_err();
        assert!(
            matches!(&error, WorkbenchError::Unavailable(message) if *message == format!("Flow did not answer: {detail}")),
            "{script}: {error:?}"
        );
    }
}

/// SPEC-031 §2: a program that runs past its time limit is stopped.
#[test]
fn a_program_that_runs_too_long_is_stopped() {
    let fixture = Fixture::new();
    fixture.install_flow(json!({"sleep_seconds": 60}));
    let started = std::time::Instant::now();
    let error = fixture.ask_flow("analyze", json!({})).unwrap_err();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message) if message == "Flow did not answer: no answer within 10 seconds."),
        "{error:?}"
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

/// The saved preferences file of the fixture's workbench, as JSON.
fn saved_preferences(fixture: &Fixture) -> serde_json::Value {
    serde_json::from_slice(
        &std::fs::read(fixture.root.join("state").join("plugin-preferences.json")).unwrap(),
    )
    .unwrap()
}

#[test]
fn viewer_preferences_round_trip_and_are_removed_on_uninstall() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    assert_eq!(
        fixture.app().plugin_preferences("hello-viewer").unwrap(),
        None
    );
    let before = fixture.app().latest_change_sequence();
    fixture
        .app()
        .save_plugin_preferences("hello-viewer", r#"{"zoom":2}"#.into())
        .unwrap();
    assert!(fixture.app().latest_change_sequence() > before);
    assert_eq!(
        fixture
            .app()
            .plugin_preferences("hello-viewer")
            .unwrap()
            .as_deref(),
        Some(r#"{"zoom":2}"#)
    );
    assert_eq!(
        saved_preferences(&fixture),
        json!({"preferences": {"hello-viewer": "{\"zoom\":2}"}})
    );

    fixture.app().uninstall_plugin("hello-viewer").unwrap();
    assert_eq!(saved_preferences(&fixture), json!({"preferences": {}}));
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    assert_eq!(
        fixture.app().plugin_preferences("hello-viewer").unwrap(),
        None
    );
}

#[test]
fn viewer_preferences_refuse_non_objects_oversized_text_and_unknown_extensions() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    for refused in ["[1]", "null", "3", "{", ""] {
        let error = fixture
            .app()
            .save_plugin_preferences("hello-viewer", refused.into())
            .unwrap_err();
        assert!(
            matches!(error, WorkbenchError::InvalidInput(_)),
            "{refused}: {error:?}"
        );
    }
    let oversized = format!(r#"{{"text":"{}"}}"#, "x".repeat(16 * 1024));
    let error = fixture
        .app()
        .save_plugin_preferences("hello-viewer", oversized)
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::Limit(_)), "{error:?}");
    let error = fixture
        .app()
        .save_plugin_preferences("missing", "{}".into())
        .unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
    let error = fixture.app().plugin_preferences("missing").unwrap_err();
    assert!(matches!(error, WorkbenchError::NotFound(_)), "{error:?}");
    assert_eq!(
        fixture.app().plugin_preferences("hello-viewer").unwrap(),
        None
    );
    assert!(
        !fixture
            .root
            .join("state")
            .join("plugin-preferences.json")
            .exists()
    );
}

#[test]
fn a_malformed_preferences_file_is_an_error_not_an_empty_one() {
    let fixture = Fixture::new();
    fixture.install(&fixture.package("hello-viewer", "Hello viewer", "1.0.0", ".hello.json", &[]));
    let file = fixture.root.join("state").join("plugin-preferences.json");
    for malformed in [
        r#"{"preferences":{"hello-viewer":"[1]"}}"#,
        r#"{"preferences":{"Bad Id":"{}"}}"#,
        r#"{"preferences":{},"other":1}"#,
    ] {
        std::fs::write(&file, malformed).unwrap();
        let error = fixture
            .app()
            .plugin_preferences("hello-viewer")
            .unwrap_err();
        assert!(
            matches!(error, WorkbenchError::InvalidInput(_)),
            "{malformed}: {error:?}"
        );
    }
}

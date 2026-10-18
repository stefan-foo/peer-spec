use super::*;
use crate::Cancellation;
use crate::test_support::fake_provider;
use serde_json::json;

/// A disposable directory removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("peer-executable-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(crate::platform::canonicalize(&path).unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn program() -> String {
    format!("codex{}", std::env::consts::EXE_SUFFIX)
}

fn stop() -> StopCheckpoint {
    StopCheckpoint::from(&Cancellation::new())
}

/// An npm global prefix with only Codex's launcher shims on its top level and the native binary
/// (the fake provider running `script`) inside the package layout. Each shim would create
/// `marker` if it ever ran. Returns the prefix and the native binary.
fn npm_install(root: &Path, marker: &Path, script: &serde_json::Value) -> (PathBuf, PathBuf) {
    let prefix = root.join("npm");
    let package = prefix.join("node_modules/@openai/codex");
    std::fs::create_dir_all(&package).unwrap();
    let marker = marker.display();
    std::fs::write(
        prefix.join("codex.cmd"),
        format!("@echo off\r\ntype nul > \"{marker}\"\r\n"),
    )
    .unwrap();
    std::fs::write(
        prefix.join("codex.ps1"),
        format!("New-Item -ItemType File '{marker}'\r\n"),
    )
    .unwrap();
    std::fs::write(
        prefix.join("codex.bat"),
        format!("@echo off\r\ntype nul > \"{marker}\"\r\n"),
    )
    .unwrap();
    // npm's extensionless shell shim; on Unix it is not executable, so it is no candidate either.
    std::fs::write(
        prefix.join("codex"),
        format!("#!/bin/sh\ntouch '{marker}'\n"),
    )
    .unwrap();
    std::fs::write(
        package.join("package.json"),
        json!({
            "name": "@openai/codex",
            "optionalDependencies": {
                "../../outside": "npm:@openai/codex@0.0.0",
                "@openai/codex-absent": "npm:@openai/codex@0.0.0-absent",
                "@openai/codex-native": "npm:@openai/codex@0.0.0-native"
            }
        })
        .to_string(),
    )
    .unwrap();
    let platform_package = package.join("node_modules/@openai/codex-native");
    let bin = platform_package
        .join("vendor")
        .join(platform::NATIVE_TARGET_TRIPLE)
        .join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(platform_package.join("package.json"), "{}").unwrap();
    let native = fake_provider::install(&bin, "codex", script);
    (prefix, native)
}

#[test]
fn candidates_follow_the_design_order() {
    let scratch = Scratch::new();
    let (prefix, native) = npm_install(&scratch.0, &scratch.0.join("marker"), &json!({}));
    let first = scratch.0.join("first");
    let second = scratch.0.join("second");
    let install = scratch.0.join("install");
    let path =
        std::env::join_paths([first.as_path(), Path::new("relative"), second.as_path()]).unwrap();
    let official = scratch.0.join("official").join(program());
    let package = scratch.0.join("package").join(program());
    let found = candidates(
        Some(install.as_os_str()),
        Some(&path),
        CodexLocations {
            official: vec![official.clone()],
            packages: vec![package.clone()],
            npm_module_roots: vec![prefix.join("node_modules")],
        },
    );
    // The nested platform package is used; the absent one falls back to the hoisted directory;
    // a manifest name outside node_modules is ignored.
    let hoisted = prefix
        .join("node_modules/@openai/codex-absent/vendor")
        .join(platform::NATIVE_TARGET_TRIPLE)
        .join("bin")
        .join(program());
    assert_eq!(
        found,
        [
            install.join(program()),
            official,
            first.join(program()),
            second.join(program()),
            package,
            hoisted,
            native,
        ]
    );
    assert_eq!(
        candidates(
            Some(OsStr::new("relative")),
            None,
            CodexLocations::default()
        ),
        Vec::<PathBuf>::new()
    );
}

/// SCN-168: Codex is installed only through npm. Resolution selects the native executable from
/// the package layout and launches it; the `.cmd`, `.bat`, `.ps1` and extensionless shims on
/// `PATH` are never executed, and naming one explicitly is refused.
#[test]
fn npm_only_install_resolves_the_native_binary_and_never_runs_a_shim() {
    let scratch = Scratch::new();
    let marker = scratch.0.join("shim-ran");
    let (prefix, native) = npm_install(
        &scratch.0,
        &marker,
        &json!({"rules": [{"method": "model/list", "steps": [{"respond": {
            "data": [{"model": "fixture", "displayName": "Fixture", "description": "",
                      "supportedReasoningEfforts": [{"reasoningEffort": "low"}],
                      "defaultReasoningEffort": "low", "hidden": false}],
            "nextCursor": null}}]}]}),
    );
    let path = std::env::join_paths([prefix.as_path()]).unwrap();
    let locations = CodexLocations {
        npm_module_roots: vec![prefix.join("node_modules")],
        ..CodexLocations::default()
    };
    let resolved = select(
        None,
        None,
        || Ok(candidates(None, Some(&path), locations)),
        is_launchable,
    )
    .unwrap()
    .unwrap();
    assert_eq!(resolved, native);
    verify_binary(&resolved).unwrap();
    let work = scratch.0.join("work");
    std::fs::create_dir(&work).unwrap();
    let discovery = super::super::policy::discover(
        &resolved,
        &work,
        &work,
        &crate::agent::SessionSwitches::default(),
        &stop(),
    )
    .unwrap();
    assert_eq!(discovery.models[0].id, "fixture");
    for shim in ["codex.cmd", "codex.bat", "codex.ps1"] {
        assert!(matches!(
            verify_binary(&prefix.join(shim)),
            Err(WorkbenchError::Unavailable(_))
        ));
    }
    assert!(!marker.exists(), "a launcher shim was executed");
}

#[test]
fn candidates_that_are_not_native_programs_are_skipped() {
    let scratch = Scratch::new();
    let plain = scratch
        .0
        .join(format!("plain{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&plain, "#!/bin/sh\nexit 0\n").unwrap();
    let native = fake_provider::install(&scratch.0, "native", &json!({}));
    let found = select(
        None,
        None,
        || {
            Ok(vec![
                scratch.0.join("missing"),
                scratch.0.clone(),
                plain.clone(),
                native.clone(),
            ])
        },
        is_launchable,
    )
    .unwrap();
    assert_eq!(found, Some(native));
    assert_eq!(
        select(None, None, || Ok(Vec::new()), is_launchable).unwrap(),
        None
    );
}

#[test]
fn saved_paths_stay_authoritative_unless_their_installation_moved() {
    let scratch = Scratch::new();
    let native = fake_provider::install(&scratch.0, "native", &json!({}));
    let missing = scratch.0.join("missing").join(program());
    let other = scratch.0.join("other").join(program());
    let unused = || -> Result<Vec<PathBuf>, WorkbenchError> { panic!("searched") };
    // An existing or unknown saved path is used as is, without a search.
    assert_eq!(
        select(
            Some(native.as_path()),
            Some(CodexRelocation::Reresolve),
            unused,
            |_| true
        )
        .unwrap(),
        Some(native.clone())
    );
    assert_eq!(
        select(Some(missing.as_path()), None, unused, |_| true).unwrap(),
        Some(missing.clone())
    );
    // A relocated bundle follows its new layout before any other candidate.
    assert_eq!(
        select(
            Some(missing.as_path()),
            Some(CodexRelocation::To(native.clone())),
            || Ok(vec![other.clone()]),
            |_| true,
        )
        .unwrap(),
        Some(native.clone())
    );
    assert_eq!(
        select(
            Some(missing.as_path()),
            Some(CodexRelocation::To(scratch.0.join("gone"))),
            || Ok(vec![other.clone()]),
            |path| path == other,
        )
        .unwrap(),
        Some(other.clone())
    );
    // A replaced package version is searched again; with nothing found the saved path is kept.
    assert_eq!(
        select(
            Some(missing.as_path()),
            Some(CodexRelocation::Reresolve),
            || Ok(vec![native.clone()]),
            is_launchable,
        )
        .unwrap(),
        Some(native)
    );
    assert_eq!(
        select(
            Some(missing.as_path()),
            Some(CodexRelocation::Reresolve),
            || Ok(Vec::new()),
            is_launchable,
        )
        .unwrap(),
        Some(missing)
    );
}

#[test]
fn configuration_refusal_needs_a_failure_that_only_the_user_configuration_causes() {
    let scratch = Scratch::new();
    let cases = [
        (json!({"exit": 1, "empty_configuration_exit": 0}), true),
        (json!({"exit": 1, "empty_configuration_exit": 1}), false),
        (json!({"exit": 0}), false),
    ];
    for (index, (features, refused)) in cases.into_iter().enumerate() {
        let executable = fake_provider::install(
            &scratch.0,
            &format!("codex-{index}"),
            &json!({"features": features}),
        );
        let refusal = configuration_refusal(&executable, &scratch.0, &stop()).unwrap();
        assert_eq!(refusal.is_some(), refused, "{features}");
        if let Some(WorkbenchError::Unavailable(message)) = refusal {
            assert!(message.contains("cannot load your Codex configuration"));
            assert!(message.contains("Update Codex"));
        }
    }
    // The disposable configuration directory is removed.
    assert!(std::fs::read_dir(&scratch.0).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("codex-home-")
    }));
}

/// A program that cannot start is inconclusive, so the caller keeps its own start error.
#[test]
fn configuration_refusal_is_inconclusive_when_the_program_cannot_start() {
    let scratch = Scratch::new();
    let missing = scratch.0.join("no-such-codex");
    assert!(
        configuration_refusal(&missing, &scratch.0, &stop())
            .unwrap()
            .is_none()
    );
}

/// A Codex that cannot load the user's configuration exits before it answers; discovery, which
/// every turn runs first, reports update guidance instead of the disconnect.
#[test]
fn discovery_with_an_unloadable_configuration_reports_update_guidance() {
    let scratch = Scratch::new();
    let executable = fake_provider::install(
        &scratch.0,
        "codex",
        &json!({"start": [{"exit": 1}],
                "features": {"exit": 1, "empty_configuration_exit": 0}}),
    );
    let error = super::super::policy::discover(
        &executable,
        &scratch.0,
        &scratch.0,
        &crate::agent::SessionSwitches::default(),
        &stop(),
    )
    .err()
    .unwrap();
    assert!(
        matches!(&error, WorkbenchError::Unavailable(message) if message.contains("Update Codex")),
        "{error:?}"
    );
}

//! Program extensions for tests (SPEC-031): packages whose program is `fake-plugin`
//! (`tools/fake-plugin`), installed into a workbench, for the plugin and review tests.
use super::manifest::current_system;
use super::package::tests::{TestEntry, zip_of};
use crate::Workbench;
use crate::test_support::fake_provider;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The package-relative path of the program for this computer.
pub(crate) fn program_entry(id: &str) -> String {
    format!(
        "bin/{}/{id}{}",
        current_system(),
        std::env::consts::EXE_SUFFIX
    )
}

/// The manifest of program extension `id` whose viewer claims and validates `suffix` and makes
/// requests, with agent tools and a note, and a program for this computer only.
pub(crate) fn program_manifest(id: &str, name: &str, suffix: &str) -> String {
    format!(
        "schema_version = 1\nid = \"{id}\"\nname = \"{name}\"\nversion = \"1.0.0\"\npublisher = \"Tests\"\nkind = \"program\"\n\n[program]\n{system} = \"{program}\"\n\n[[contributes.viewers]]\nsuffix = \"{suffix}\"\nentry = \"viewer.html\"\nrequests = true\n\n[[contributes.validators]]\nsuffix = \"{suffix}\"\n\n[contributes.agent_tools]\n\n[contributes.agent_notes]\ntext = \"{name} note.\"\n\n[[contributes.commands]]\nname = \"design\"\ndescription = \"Design a flow\"\ninstructions = \"Use the flow tools to design the model.\"\n",
        system = current_system(),
        program = program_entry(id),
    )
}

/// Writes a package with `manifest`, `viewer.html` and `fake-plugin` at `program` (when given)
/// into `folder` and returns its path.
pub(crate) fn package_with(folder: &Path, manifest: &str, program: Option<&str>) -> String {
    let fake = std::fs::read(fake_provider::built_program("fake-plugin")).unwrap();
    let mut entries = vec![
        TestEntry::File("plugin.toml", manifest.as_bytes()),
        TestEntry::File("viewer.html", b"<!doctype html><p>viewer</p>"),
    ];
    if let Some(program) = program {
        entries.push(TestEntry::File(program, &fake));
    }
    let path = folder.join(format!("package-{}.zip", uuid::Uuid::new_v4()));
    std::fs::write(&path, zip_of(&entries)).unwrap();
    path.to_str().unwrap().to_owned()
}

/// Installs program extension `id` (see [`program_manifest`]) into `app`, with its package
/// written to `folder`, and returns the installed program's path.
pub(crate) fn install_program(
    app: &Workbench,
    folder: &Path,
    id: &str,
    name: &str,
    suffix: &str,
) -> PathBuf {
    install_manifest(app, folder, id, &program_manifest(id, name, suffix))
}

/// Installs the program extension `id` whose manifest is `manifest` (a [`program_manifest`] with
/// changes), with its package written to `folder`, and returns the installed program's path.
pub(crate) fn install_manifest(
    app: &Workbench,
    folder: &Path,
    id: &str,
    manifest: &str,
) -> PathBuf {
    let path = package_with(folder, manifest, Some(&program_entry(id)));
    let preview = app.inspect_plugin_package(&path).unwrap();
    let installed = app.install_plugin(&path, &preview.checksum).unwrap();
    assert!(installed.enabled, "{installed:?}");
    program_entry(id).split('/').fold(
        app.data_directory().join("plugins").join(id),
        |path, part| path.join(part),
    )
}

/// Replaces the script of the installed fake program at `program`.
pub(crate) fn write_script(program: &Path, script: &Value) {
    std::fs::write(
        program.with_extension("json"),
        serde_json::to_vec_pretty(script).unwrap(),
    )
    .unwrap();
}

/// The requests a fake program logged to `log`, the file its script names.
pub(crate) fn logged(log: &Path) -> Vec<Value> {
    match std::fs::read_to_string(log) {
        Ok(text) => text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("{}: {error}", log.display()),
    }
}

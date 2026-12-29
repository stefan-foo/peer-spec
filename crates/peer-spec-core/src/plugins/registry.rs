//! The installed-extension registry, the personal settings file `<data>/plugins.json`
//! (`{"plugins":[{"id","enabled","checksum"}]}`), and the installed folders it names.
//!
//! The registry is the only record of what is installed and whether it is on; an installed
//! folder holds the package's files. Reading never repairs anything: an absent registry is the
//! empty one, a malformed registry is an error, and a missing or invalid folder is reported as a
//! problem of its entry. Writing goes through [`crate::WriterSection::save_personal_settings`]
//! (in [`super`]), so each change publishes `SettingsChanged { area: Plugins }`.
use super::manifest::{self, MANIFEST_LIMIT, MANIFEST_NAME, Manifest};
use crate::platform::{self, OpenGuard};
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The registry's file name in the data directory.
pub(crate) const REGISTRY_NAME: &str = "plugins.json";
/// The folder of installed extensions in the data directory.
pub(crate) const PLUGINS_FOLDER: &str = "plugins";
const REGISTRY_LIMIT: u64 = 1024 * 1024;

/// The saved registry, in install order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Registry {
    pub plugins: Vec<RegistryEntry>,
}

/// One installed extension: its id, whether it is on, and the checksum of the package it was
/// installed from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegistryEntry {
    pub id: String,
    pub enabled: bool,
    pub checksum: String,
}

impl Registry {
    pub(crate) fn entry(&self, id: &str) -> Option<&RegistryEntry> {
        self.plugins.iter().find(|entry| entry.id == id)
    }

    pub(crate) fn entry_mut(&mut self, id: &str) -> Option<&mut RegistryEntry> {
        self.plugins.iter_mut().find(|entry| entry.id == id)
    }

    /// Replaces the entry with `entry`'s id, or appends `entry` when there is none.
    pub(crate) fn upsert(&mut self, entry: RegistryEntry) {
        match self.entry_mut(&entry.id) {
            Some(existing) => *existing = entry,
            None => self.plugins.push(entry),
        }
    }

    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>, WorkbenchError> {
        Ok(serde_json::to_vec_pretty(self)?)
    }
}

/// Reads the registry of `directory`. Only an absent file is the empty registry.
pub(crate) fn load(directory: &Path) -> Result<Registry, WorkbenchError> {
    let file = match platform::open_guarded(
        OpenOptions::new().read(true),
        &directory.join(REGISTRY_NAME),
        OpenGuard::NoFollowNonBlocking,
    ) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Registry::default());
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(WorkbenchError::InvalidInput(
            "plugins.json must be a regular file.".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(REGISTRY_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > REGISTRY_LIMIT {
        return Err(WorkbenchError::Limit(
            "plugins.json exceeds its size limit.".into(),
        ));
    }
    let registry: Registry = serde_json::from_slice(&bytes)
        .map_err(|error| WorkbenchError::InvalidInput(format!("Invalid plugins.json: {error}")))?;
    for (index, entry) in registry.plugins.iter().enumerate() {
        manifest::require_id(&entry.id).map_err(|error| {
            WorkbenchError::InvalidInput(format!("Invalid plugins.json: {error}"))
        })?;
        if entry.checksum.len() != 64
            || !entry
                .checksum
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "Invalid plugins.json: the checksum of {} is not a SHA-256 in lowercase hex.",
                entry.id
            )));
        }
        if registry.plugins[..index]
            .iter()
            .any(|earlier| earlier.id == entry.id)
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "Invalid plugins.json: {} is listed twice.",
                entry.id
            )));
        }
    }
    Ok(registry)
}

/// The folder of installed extensions below `directory`.
pub(crate) fn plugins_folder(directory: &Path) -> PathBuf {
    directory.join(PLUGINS_FOLDER)
}

/// The installed folder of extension `id` below `directory`.
pub(crate) fn installed_folder(directory: &Path, id: &str) -> PathBuf {
    plugins_folder(directory).join(id)
}

/// Reads the manifest of the installed folder of `id` and checks that it is that extension and
/// that its viewer entries and this computer's program (if it names one) exist. `Err` is the problem shown for the entry; the folder is then
/// never used.
pub(crate) fn installed_manifest(directory: &Path, id: &str) -> Result<Manifest, String> {
    let folder = installed_folder(directory, id);
    let root = match files::open_root(&folder, None) {
        Ok(root) => root,
        Err(WorkbenchError::NotFound(_)) => {
            return Err("The extension's files are missing. Install it again.".into());
        }
        Err(error) => return Err(format!("The extension's files cannot be read: {error}")),
    };
    let invalid = |detail: String| format!("The extension's files are invalid: {detail}");
    let manifest_path =
        SpecPath::name(MANIFEST_NAME).map_err(|error| invalid(error.to_string()))?;
    let bytes = files::read_verified_with_cancellation(
        &root,
        &manifest_path,
        MANIFEST_LIMIT,
        &Cancellation::new(),
    )
    .map_err(|error| invalid(error.to_string()))?;
    let text = String::from_utf8(bytes).map_err(|_| invalid("plugin.toml is not UTF-8.".into()))?;
    let manifest = manifest::parse(&text).map_err(|error| invalid(error.to_string()))?;
    if manifest.id != id {
        return Err(invalid(format!(
            "its plugin.toml names {} instead of {id}.",
            manifest.id
        )));
    }
    // Each file the manifest names: its viewer entries and this computer's program.
    let named = manifest
        .viewers
        .iter()
        .map(|viewer| ("viewer entry", viewer.entry.as_str()))
        .chain(manifest.viewers.iter().filter_map(|viewer| {
            viewer
                .importer
                .as_ref()
                .map(|import| ("import entry", import.entry.as_str()))
        }))
        .chain(
            manifest
                .current_program()
                .map(|program| ("program", program)),
        );
    for (what, path) in named {
        let entry = SpecPath::parse(path).map_err(|error| invalid(error.to_string()))?;
        let is_file = match files::open_relative(&root, &entry, false) {
            Ok(file) => file
                .metadata()
                .map_err(|error| invalid(error.to_string()))?
                .is_file(),
            Err(WorkbenchError::NotFound(_)) => {
                return Err(invalid(format!("the {what} {path} is missing.")));
            }
            Err(error) => return Err(invalid(error.to_string())),
        };
        if !is_file {
            return Err(invalid(format!("the {what} {path} is not a file.")));
        }
    }
    Ok(manifest)
}

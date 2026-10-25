//! Extensions (SPEC-022, first increment D9): view extensions installed from a zip package, kept
//! in `<data>/plugins/<id>/` and recorded in the personal settings file `<data>/plugins.json`.
//!
//! An installed extension is *active* when it is enabled, its folder is valid and none of its
//! suffixes is already claimed by another active extension. Only active extensions claim file
//! suffixes (`Claims`, kept in [`ClaimsCache`] until a registry write) and serve files
//! ([`Workbench::plugin_asset`]). Nothing here starts a
//! program or reaches the network; installing only unpacks files.
//!
//! Submodules: `manifest` (the `plugin.toml` rules), `package` (zip checks, limits and
//! extraction) and `registry` (`plugins.json` and installed folders). Depends on `files` for
//! handle-relative reads and on the writer section for registry writes and their change notices.
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, CoreState, DocumentKind, SettingsArea, Workbench, WorkbenchError, WriterSection,
    files, storage,
};
use manifest::Manifest;
use package::Package;
use registry::{Registry, RegistryEntry};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

mod manifest;
mod package;
mod registry;

/// What an extension package would install, read from the package without installing it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginPackagePreview {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: Option<String>,
    /// The file suffixes its viewers claim, such as `.hello.json`.
    pub viewers: Vec<String>,
    /// The SHA-256 of the package file in lowercase hex; [`Workbench::install_plugin`] requires
    /// the same value.
    pub checksum: String,
    /// The version of the same extension that is installed now, if its files are readable.
    pub installed_version: Option<String>,
}

/// One installed extension as the Extensions page lists it.
///
/// When its folder is missing or invalid, `problem` says so, `name` is the id, `version` and
/// `publisher` are empty and `viewers` is empty: nothing of the folder is used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InstalledPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: Option<String>,
    pub viewers: Vec<String>,
    /// The checksum of the package it was installed from.
    pub checksum: String,
    /// Whether it is turned on. An enabled extension with a `problem` is still not used.
    pub enabled: bool,
    /// Why it is not used, or a suffix conflict that keeps it off; `None` when nothing is wrong.
    pub problem: Option<String>,
}

/// The extension viewer that draws a document, carried by [`crate::DocumentSnapshot::viewer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginViewer {
    pub plugin_id: String,
    pub plugin_name: String,
    /// The viewer page, a path inside the extension's folder.
    pub entry: String,
}

/// A file of an active extension, served to the viewer frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginAsset {
    pub bytes: Vec<u8>,
    /// The media type from the file's extension; `application/octet-stream` when unknown.
    pub mime: String,
}

/// What the active extensions claim: their viewers by suffix, longest first, and their ids.
///
/// A value read from the registry and installed folders at one moment. [`ClaimsCache`] keeps the
/// latest one until a registry change replaces it.
pub(crate) struct Claims {
    viewers: Vec<(String, PluginViewer)>,
    active: Vec<String>,
}

impl Claims {
    /// Reads the claims of the extensions installed in `directory`.
    fn read(directory: &Path) -> Result<Self, WorkbenchError> {
        let active: Vec<Manifest> = evaluate(directory, &registry::load(directory)?, None)
            .into_iter()
            .filter(Evaluated::active)
            .filter_map(|evaluated| evaluated.manifest.ok())
            .collect();
        let mut viewers: Vec<(String, PluginViewer)> = active
            .iter()
            .flat_map(|manifest| {
                manifest.viewers.iter().map(|viewer| {
                    (
                        viewer.suffix.clone(),
                        PluginViewer {
                            plugin_id: manifest.id.clone(),
                            plugin_name: manifest.name.clone(),
                            entry: viewer.entry.clone(),
                        },
                    )
                })
            })
            .collect();
        viewers.sort_by(|(left, _), (right, _)| right.len().cmp(&left.len()).then(left.cmp(right)));
        Ok(Self {
            viewers,
            active: active.into_iter().map(|manifest| manifest.id).collect(),
        })
    }

    /// The viewer claiming `relative`'s file name (case-insensitively; the longest claimed suffix
    /// wins), if any.
    pub(crate) fn viewer(&self, relative: &str) -> Option<&PluginViewer> {
        if self.viewers.is_empty() {
            return None;
        }
        let name = relative.rsplit('/').next()?.to_lowercase();
        self.viewers
            .iter()
            .find(|(suffix, _)| name.ends_with(suffix.as_str()))
            .map(|(_, viewer)| viewer)
    }

    /// The document kind of `relative`: source text when an extension claims it, else the
    /// built-in kind.
    pub(crate) fn kind(&self, relative: &str) -> DocumentKind {
        if self.viewer(relative).is_some() {
            DocumentKind::SourceText
        } else {
            files::kind(relative)
        }
    }

    /// Whether extension `plugin_id` is active (enabled, valid and without a conflict).
    fn is_active(&self, plugin_id: &str) -> bool {
        self.active.iter().any(|id| id == plugin_id)
    }
}

/// The latest [`Claims`] of the data directory, shared by inventories, document reads, the watch
/// set's revision checks and extension file requests.
///
/// Built on first use and dropped by `invalidate`, which every registry write calls in its writer
/// section after the write and before its change notice, so a reader that saw the notice reads
/// the new registry. A build that started before an invalidation is returned to its caller but not
/// kept (the generation tells them apart). The lock is a leaf, never held while reading files.
#[derive(Default)]
pub(crate) struct ClaimsCache {
    state: Mutex<CachedClaims>,
}

#[derive(Default)]
struct CachedClaims {
    generation: u64,
    claims: Option<Arc<Claims>>,
}

impl ClaimsCache {
    /// The kept claims, or claims read from `directory` now.
    fn current(&self, directory: &Path) -> Result<Arc<Claims>, WorkbenchError> {
        let generation = {
            let state = self.lock();
            if let Some(claims) = &state.claims {
                return Ok(Arc::clone(claims));
            }
            state.generation
        };
        let claims = Arc::new(Claims::read(directory)?);
        let mut state = self.lock();
        if state.generation == generation {
            state.claims = Some(Arc::clone(&claims));
        }
        Ok(claims)
    }

    /// Forgets the kept claims, after the registry or an installed folder changed.
    fn invalidate(&self) {
        let mut state = self.lock();
        state.generation += 1;
        state.claims = None;
    }

    fn lock(&self) -> MutexGuard<'_, CachedClaims> {
        // A kept value is a complete snapshot; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.state)
    }
}

impl CoreState {
    /// The current claims of this data directory's extensions (see [`ClaimsCache`]).
    pub(crate) fn plugin_claims(&self) -> Result<Arc<Claims>, WorkbenchError> {
        self.plugin_claims_cache().current(self.directory())
    }
}

/// One registry entry with its installed manifest (or the problem reading it) and the suffix
/// conflict that keeps it from being used.
struct Evaluated {
    entry: RegistryEntry,
    manifest: Result<Manifest, String>,
    conflict: Option<String>,
}

impl Evaluated {
    fn active(&self) -> bool {
        self.entry.enabled && self.manifest.is_ok() && self.conflict.is_none()
    }

    fn sort_key(&self) -> (String, String) {
        let name = match &self.manifest {
            Ok(manifest) => manifest.name.to_lowercase(),
            Err(_) => self.entry.id.clone(),
        };
        (name, self.entry.id.clone())
    }

    fn into_installed(self) -> InstalledPlugin {
        match self.manifest {
            Ok(manifest) => InstalledPlugin {
                viewers: manifest.suffixes().map(str::to_owned).collect(),
                id: self.entry.id,
                name: manifest.name,
                version: manifest.version,
                publisher: manifest.publisher,
                description: manifest.description,
                checksum: self.entry.checksum,
                enabled: self.entry.enabled,
                problem: self.conflict,
            },
            Err(problem) => InstalledPlugin {
                name: self.entry.id.clone(),
                id: self.entry.id,
                version: String::new(),
                publisher: String::new(),
                description: None,
                viewers: Vec::new(),
                checksum: self.entry.checksum,
                enabled: self.entry.enabled,
                problem: Some(problem),
            },
        }
    }
}

/// Reads every installed manifest of `registry`, except the entry `excluded` names, and decides
/// which extensions are active, sorted by name. Enabled extensions claim their suffixes in name
/// order; a later one whose suffix is taken, and a disabled one whose suffix an active one claims,
/// gets that conflict.
fn evaluate(directory: &Path, registry: &Registry, excluded: Option<&str>) -> Vec<Evaluated> {
    let mut evaluated: Vec<Evaluated> = registry
        .plugins
        .iter()
        .filter(|entry| Some(entry.id.as_str()) != excluded)
        .map(|entry| Evaluated {
            manifest: registry::installed_manifest(directory, &entry.id),
            entry: entry.clone(),
            conflict: None,
        })
        .collect();
    evaluated.sort_by_key(Evaluated::sort_key);
    let mut claimed: Vec<(String, String)> = Vec::new();
    for enabled_pass in [true, false] {
        for item in evaluated
            .iter_mut()
            .filter(|item| item.entry.enabled == enabled_pass)
        {
            let Ok(manifest) = &item.manifest else {
                continue;
            };
            item.conflict = conflict(manifest, &claimed);
            if enabled_pass && item.conflict.is_none() {
                claimed.extend(claimed_by(manifest));
            }
        }
    }
    evaluated
}

/// The `(suffix, extension name)` pairs `manifest` claims while it is active.
fn claimed_by(manifest: &Manifest) -> impl Iterator<Item = (String, String)> + '_ {
    manifest
        .suffixes()
        .map(|suffix| (suffix.to_owned(), manifest.name.clone()))
}

/// The `(suffix, extension name)` pairs claimed by the active extensions of `registry` other
/// than `excluded`, which is evaluated as if it claimed after all of them.
fn claimed_by_others(
    directory: &Path,
    registry: &Registry,
    excluded: &str,
) -> Vec<(String, String)> {
    evaluate(directory, registry, Some(excluded))
        .iter()
        .filter(|item| item.active())
        .filter_map(|item| item.manifest.as_ref().ok())
        .flat_map(claimed_by)
        .collect()
}

/// The conflict of `manifest` with suffixes `claimed` by active extensions, as
/// `(suffix, extension name)` pairs.
fn conflict(manifest: &Manifest, claimed: &[(String, String)]) -> Option<String> {
    manifest.suffixes().find_map(|wanted| {
        claimed
            .iter()
            .find(|(suffix, _)| suffix == wanted)
            .map(|(suffix, owner)| format!("{owner} already opens {suffix} files."))
    })
}

/// Saves `registry` in writer section `state` of `core`, then forgets the kept claims before announcing
/// `SettingsChanged { area: Plugins }`, so a reader that sees the notice reads the new registry.
/// The claims are forgotten even when the write fails, because the installed folders may already
/// have changed.
fn save_registry(
    core: &CoreState,
    state: &WriterSection<'_>,
    registry: &Registry,
) -> Result<(), WorkbenchError> {
    let written = storage::write_personal_settings(
        core.directory(),
        registry::REGISTRY_NAME,
        &registry.to_bytes()?,
    );
    core.plugin_claims_cache().invalidate();
    written?;
    state.publish_settings_changed(SettingsArea::Plugins)
}

impl Workbench {
    /// Reads and checks the package at `path` without installing anything (REQ-144.1).
    ///
    /// Errors: [`WorkbenchError::InvalidInput`] or [`WorkbenchError::Limit`] for a package the
    /// rules refuse, with the reason.
    pub fn inspect_plugin_package(
        &self,
        path: &str,
    ) -> Result<PluginPackagePreview, WorkbenchError> {
        let package = Package::read(Path::new(path))?;
        let directory = self.core.directory();
        let manifest = package.manifest;
        let installed_version = registry::load(directory)?
            .entry(&manifest.id)
            .and_then(|_| registry::installed_manifest(directory, &manifest.id).ok())
            .map(|installed| installed.version);
        Ok(PluginPackagePreview {
            viewers: manifest.suffixes().map(str::to_owned).collect(),
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            publisher: manifest.publisher,
            description: manifest.description,
            checksum: package.checksum,
            installed_version,
        })
    }

    /// Installs the package at `path`, replacing an installed version of the same extension.
    ///
    /// The package is read and checked again; when its checksum is no longer `checksum` (the
    /// value [`Self::inspect_plugin_package`] showed) nothing is installed and the error is
    /// [`WorkbenchError::Conflict`]. The files are unpacked into a staging folder under
    /// `<data>/plugins/` and then moved into place. The extension is on afterwards unless an
    /// active extension already claims one of its suffixes (then it stays off with that problem)
    /// or it replaces a version that was turned off (then it stays off).
    /// Publishes `SettingsChanged { area: Plugins }`.
    pub fn install_plugin(
        &self,
        path: &str,
        checksum: &str,
    ) -> Result<InstalledPlugin, WorkbenchError> {
        let package = Package::read(Path::new(path))?;
        if package.checksum != checksum {
            return Err(WorkbenchError::Conflict(
                "The package changed after it was reviewed. Review it again before installing."
                    .into(),
            ));
        }
        let directory = self.core.directory();
        let plugins = registry::plugins_folder(directory);
        std::fs::create_dir_all(&plugins)?;
        let staging = WorkFolder::create(&plugins, "staging")?;
        package.extract(&staging.path)?;

        let state = self.writer()?;
        let mut saved = registry::load(directory)?;
        let manifest = package.manifest;
        let problem = conflict(
            &manifest,
            &claimed_by_others(directory, &saved, &manifest.id),
        );
        // A replaced version that was turned off stays off; the update is not a choice to use it.
        let kept_off = saved.entry(&manifest.id).is_some_and(|entry| !entry.enabled);
        let entry = RegistryEntry {
            id: manifest.id.clone(),
            enabled: problem.is_none() && !kept_off,
            checksum: package.checksum,
        };
        saved.upsert(entry.clone());

        let target = registry::installed_folder(directory, &manifest.id);
        let replaced = match std::fs::symlink_metadata(&target) {
            Ok(_) => {
                let previous = WorkFolder::reserve(&plugins, "replaced");
                std::fs::rename(&target, &previous.path)?;
                Some(previous)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = std::fs::rename(&staging.path, &target) {
            return Err(restore(&target, replaced, error.into()));
        }
        staging.disarm();
        if let Err(error) = save_registry(&self.core, &state, &saved) {
            let installed = WorkFolder::reserve(&plugins, "failed");
            return Err(match std::fs::rename(&target, &installed.path) {
                Ok(()) => restore(&target, replaced, error),
                Err(move_back) => WorkbenchError::RecoveryRequired(format!(
                    "{error}; the new files of {} stay installed because they could not be moved back: {move_back}",
                    manifest.id
                )),
            });
        }
        // `replaced` drops here and removes the earlier version's files.
        drop(replaced);
        Ok(Evaluated {
            entry,
            manifest: Ok(manifest),
            conflict: problem,
        }
        .into_installed())
    }

    /// Every installed extension, sorted by name, each with its state and problem
    /// (REQ-145.1). A missing or invalid installed folder is listed with a problem.
    pub fn plugins(&self) -> Result<Vec<InstalledPlugin>, WorkbenchError> {
        let directory = self.core.directory();
        Ok(evaluate(directory, &registry::load(directory)?, None)
            .into_iter()
            .map(Evaluated::into_installed)
            .collect())
    }

    /// Turns extension `plugin_id` on or off (globally, D8). Enabling refuses with
    /// [`WorkbenchError::Conflict`] when its files are missing or invalid, or when an active
    /// extension already claims one of its suffixes (the message names it). An unknown id is
    /// [`WorkbenchError::NotFound`]. Publishes `SettingsChanged { area: Plugins }`.
    pub fn set_plugin_enabled(
        &self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<InstalledPlugin, WorkbenchError> {
        let state = self.writer()?;
        let directory = self.core.directory();
        let mut saved = registry::load(directory)?;
        let entry = saved
            .entry_mut(plugin_id)
            .ok_or_else(|| not_installed(plugin_id))?;
        entry.enabled = enabled;
        let entry = entry.clone();
        // The others' activity does not depend on this extension when it claims last, so one
        // evaluation of them decides both the refusal and the saved state.
        let manifest = registry::installed_manifest(directory, plugin_id);
        let problem = manifest.as_ref().ok().and_then(|manifest| {
            conflict(manifest, &claimed_by_others(directory, &saved, plugin_id))
        });
        if enabled {
            match (&manifest, &problem) {
                (Err(problem), _) => return Err(WorkbenchError::Conflict(problem.clone())),
                (Ok(_), Some(conflict)) => {
                    return Err(WorkbenchError::Conflict(format!(
                        "{conflict} Turn it off first."
                    )));
                }
                (Ok(_), None) => {}
            }
        }
        save_registry(&self.core, &state, &saved)?;
        Ok(Evaluated {
            entry,
            manifest,
            conflict: problem,
        }
        .into_installed())
    }

    /// Removes extension `plugin_id`: its folder, then its registry entry (REQ-144.2). A folder
    /// that is already gone is fine; an unknown id is [`WorkbenchError::NotFound`]. Publishes
    /// `SettingsChanged { area: Plugins }`.
    pub fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), WorkbenchError> {
        let state = self.writer()?;
        let directory = self.core.directory();
        let mut saved = registry::load(directory)?;
        if saved.entry(plugin_id).is_none() {
            return Err(not_installed(plugin_id));
        }
        match std::fs::remove_dir_all(registry::installed_folder(directory, plugin_id)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        saved.plugins.retain(|entry| entry.id != plugin_id);
        save_registry(&self.core, &state, &saved)
    }

    /// The file `path` (relative, `/`-separated) of extension `plugin_id`, for its viewer frame.
    /// Only an active extension serves files, and only from inside its folder; anything else is
    /// [`WorkbenchError::NotFound`].
    pub fn plugin_asset(&self, plugin_id: &str, path: &str) -> Result<PluginAsset, WorkbenchError> {
        let not_found = || {
            WorkbenchError::NotFound(format!(
                "{plugin_id}/{path} is not a file of an enabled extension."
            ))
        };
        manifest::require_id(plugin_id).map_err(|_| not_found())?;
        package::require_entry_name(path).map_err(|_| not_found())?;
        let relative = SpecPath::parse(path).map_err(|_| not_found())?;
        if !self.core.plugin_claims()?.is_active(plugin_id) {
            return Err(not_found());
        }
        let refused = |error: WorkbenchError| match error {
            WorkbenchError::NotFound(_) | WorkbenchError::InvalidInput(_) => not_found(),
            other => other,
        };
        let root = files::open_root(
            &registry::installed_folder(self.core.directory(), plugin_id),
            None,
        )
        .map_err(refused)?;
        let bytes = files::read_verified_with_cancellation(
            &root,
            &relative,
            package::UNCOMPRESSED_LIMIT,
            &Cancellation::new(),
        )
        .map_err(refused)?;
        Ok(PluginAsset {
            bytes,
            mime: mime(path).into(),
        })
    }
}

fn not_installed(plugin_id: &str) -> WorkbenchError {
    WorkbenchError::NotFound(format!("The extension {plugin_id} is not installed."))
}

/// Moves the earlier version (if any) back to `target` after a failed install step and returns
/// `error`, or a recovery error naming both failures when the move back fails too.
fn restore(target: &Path, replaced: Option<WorkFolder>, error: WorkbenchError) -> WorkbenchError {
    let Some(previous) = replaced else {
        return error;
    };
    match std::fs::rename(&previous.path, target) {
        Ok(()) => {
            previous.disarm();
            error
        }
        Err(move_back) => {
            let kept = previous.path.clone();
            previous.disarm();
            WorkbenchError::RecoveryRequired(format!(
                "{error}; the earlier version is kept at {} because it could not be moved back: {move_back}",
                kept.display()
            ))
        }
    }
}

/// A uniquely named folder under `<data>/plugins/` (`.<purpose>-<uuid>`, never a valid id) that
/// is removed with its contents when dropped, unless disarmed.
///
/// Drop cannot report a failed removal; it is logged, and the leftover is never used because no
/// registry entry names it.
struct WorkFolder {
    path: PathBuf,
    armed: bool,
}

impl WorkFolder {
    /// Creates the folder.
    fn create(plugins: &Path, purpose: &str) -> Result<Self, WorkbenchError> {
        let folder = Self::reserve(plugins, purpose);
        std::fs::create_dir(&folder.path)?;
        Ok(folder)
    }

    /// Names a folder that does not exist yet, for a rename into it.
    fn reserve(plugins: &Path, purpose: &str) -> Self {
        Self {
            path: plugins.join(format!(".{purpose}-{}", uuid::Uuid::new_v4())),
            armed: true,
        }
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        match std::fs::remove_dir_all(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => crate::diagnostics_log::warning(
                "plugins",
                format!("{} could not be removed: {error}", self.path.display()),
            ),
        }
    }
}

/// The media type of an extension file, by its extension: the image types the reader knows
/// ([`files::mime`]), then the web file types a viewer loads.
fn mime(path: &str) -> &'static str {
    if let Some(image) = files::mime(path) {
        return image;
    }
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("html" | "htm") => "text/html",
        Some("js" | "mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;

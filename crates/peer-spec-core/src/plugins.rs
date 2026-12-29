//! Extensions (SPEC-022, first increment D9; SPEC-031): view and program extensions installed
//! from a zip package, kept in `<data>/plugins/<id>/` and recorded in the personal settings file
//! `<data>/plugins.json`.
//!
//! An installed extension is *active* when it is enabled, its folder is valid, a program
//! extension has a program for this computer, and none of its suffixes is already claimed by
//! another active extension. Only active extensions claim file suffixes, validate proposed files
//! and give agents tools and notes (`Claims`, kept in [`ClaimsCache`] until a registry write) and
//! serve files ([`Workbench::plugin_asset`]). Installing only unpacks files; an active program
//! extension's program runs only for a request or an edit of its viewer
//! ([`Workbench::plugin_request`], [`Workbench::edit_from_viewer`]), a validation of a proposed
//! file (`validation`) or an agent run, never to render a view.
//!
//! Submodules: `manifest` (the `plugin.toml` rules), `package` (zip checks, limits and
//! extraction), `registry` (`plugins.json` and installed folders), `preferences` (the preferences
//! viewers save, `plugin-preferences.json`), `program` (one-shot program requests),
//! `review_preview` (a viewer drawing one side of a changed file on the review page), `asks`
//! (a viewer's requests for your own agent), `edits` (a viewer's own changes through its
//! program) and `validation` (the review gate and its cache). Depends on `files` for
//! handle-relative reads, on `bounded_process` for programs and on the writer section for
//! registry writes and their change notices.
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, CoreState, DocumentKind, SettingsArea, Workbench, WorkbenchError, WriterSection,
    files, storage,
};
use manifest::Manifest;
use package::Package;
use registry::{Registry, RegistryEntry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

mod artifacts;
pub(crate) mod ask_context;
pub(crate) mod asks;
mod edits;
mod imports;
pub(crate) mod manifest;
mod package;
mod preferences;
pub(crate) mod private_state;
mod program;
mod registry;
mod review_preview;
pub(crate) mod sessions;
pub(crate) mod snapshots;
#[cfg(test)]
pub(crate) mod test_support;
mod validation;

pub use ask_context::{ViewerAskContext, ViewerContextLabel};
pub use asks::{
    MAXIMUM_ASK_CHARACTERS, ViewerAsk, ViewerAskDecisions, ViewerAskReceipt, ViewerAskRequest,
    ViewerAskResult, ViewerAskTurn, ViewerConversation, ViewerDraftRequest, ViewerResultState,
    ViewerUndo,
};
pub use edits::ViewerEditReceipt;
pub use imports::{PluginImportDestination, PluginImportRequest, PluginImporter};
pub use private_state::{ViewerPrivateState, ViewerPrivateTarget};
pub use review_preview::{ReviewSide, ReviewViewerFile, ReviewViewers};
#[cfg(test)]
pub(crate) use validation::Finding;
pub(crate) use validation::{Findings, Refusal, Validation, ValidationCache, Verdict};
pub use validation::{ModelChange, ModelChangeKind};

/// The problem of a program extension whose package has no program for this computer.
const NO_PROGRAM: &str = "This extension has no program for this computer.";

/// What an extension package would install, read from the package without installing it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginPackagePreview {
    /// Disclosure for the installation prompt, before either capability can be used.
    #[serde(default)]
    pub private_state: bool,
    #[serde(default)]
    pub import_actions: Vec<String>,
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub description: Option<String>,
    /// The file suffixes its viewers claim, such as `.hello.json`.
    pub viewers: Vec<String>,
    /// Whether it is a program extension: it runs a program on this computer.
    pub program: bool,
    /// Whether its program gives agents tools.
    pub agent_tools: bool,
    /// The file suffixes its program validates in proposals.
    pub validators: Vec<String>,
    /// The SHA-256 of the package file in lowercase hex; [`Workbench::install_plugin`] requires
    /// the same value.
    pub checksum: String,
    /// The version of the same extension that is installed now, if its files are readable.
    pub installed_version: Option<String>,
}

/// One installed extension as the Extensions page lists it.
///
/// When its folder is missing or invalid, `problem` says so, `name` is the id, `version` and
/// `publisher` are empty, `viewers` and `validators` are empty and `program` and `agent_tools`
/// are false: nothing of the folder is used.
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
    /// Whether it is a program extension: it runs a program on this computer.
    pub program: bool,
    /// Whether its program gives agents tools.
    pub agent_tools: bool,
    /// The file suffixes its program validates in proposals.
    pub validators: Vec<String>,
    /// The checksum of the package it was installed from.
    pub checksum: String,
    /// Whether it is turned on. An enabled extension with a `problem` is still not used.
    pub enabled: bool,
    /// Why it is not used (missing files, no program for this computer) or a suffix conflict
    /// that keeps it off; `None` when nothing is wrong.
    pub problem: Option<String>,
}

/// The extension viewer that draws a document, carried by [`crate::DocumentSnapshot::viewer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PluginViewer {
    pub plugin_id: String,
    /// Identifies the installed package even if the viewer entry and document stayed the same.
    #[serde(default)]
    pub checksum: String,
    pub plugin_name: String,
    /// The viewer page, a path inside the extension's folder.
    pub entry: String,
    /// Whether the viewer may ask its program ([`Workbench::plugin_request`]).
    pub requests: bool,
    /// Whether the viewer may change the document as the person's own change through its
    /// program ([`Workbench::edit_from_viewer`]): its manifest opts in (`edits = true`, which
    /// needs `requests`) and the own-change rules admit the document now
    /// (`own_changes::refusal`). Decided for a read document ([`crate::DocumentSnapshot::viewer`]);
    /// false in inventories and on the review page.
    pub edits: bool,
    /// Saves this viewer at request time for optional agent inspection. No desktop access.
    #[serde(default)]
    pub request_snapshots: bool,
    /// Native reveal of program-resolved raster artifacts; false in review and inventories.
    #[serde(default)]
    pub reveal_artifacts: bool,
    /// A process-local fence for a viewer reinstalled after removal. The package digest alone
    /// cannot distinguish two installations of the same bytes. Never part of the saved document.
    #[serde(default)]
    pub private_installation: Option<String>,
    /// The viewer may keep device-only state for this document. Absent on older hosts.
    #[serde(default)]
    pub private_state: bool,
}

/// An active program extension, as viewer requests, validation and agent runs use it
/// (SPEC-031 §1, §5). Part of a [`Claims`] snapshot: valid until the next registry write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActiveProgram {
    pub id: String,
    pub name: String,
    /// The checksum of the package it was installed from; it changes with every install.
    pub checksum: String,
    /// The absolute path of this computer's program in the installed folder.
    pub program: PathBuf,
    /// Whether its program serves agent tools over MCP (`<program> mcp --root <dir>`).
    pub agent_tools: bool,
    pub request_session: bool,
    /// The note added to agent turns, plain text of 1 to 1,000 characters.
    pub agent_note: Option<String>,
}

/// A workflow contributed by any enabled extension, independent of whether it ships a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CommandClaim {
    pub plugin_id: String,
    pub plugin_name: String,
    pub command: manifest::CommandContribution,
}

/// A file of an active extension, served to the viewer frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginAsset {
    pub bytes: Vec<u8>,
    /// The media type from the file's extension; `application/octet-stream` when unknown.
    pub mime: String,
    /// Whether this entry may run a local parser for imported or retained files.
    pub allows_local_workers: bool,
}

/// What the active extensions claim: their viewers and validators by suffix, longest first,
/// their ids, and their programs.
///
/// A value read from the registry and installed folders at one moment. [`ClaimsCache`] keeps the
/// latest one until a registry change replaces it.
pub(crate) struct Claims {
    /// Each viewer, longest suffix first.
    viewers: Vec<ViewerClaim>,
    /// `(suffix, extension id)` of each validator.
    validators: Vec<(String, String)>,
    active: Vec<String>,
    /// Sorted by id.
    programs: Vec<ActiveProgram>,
    commands: Vec<CommandClaim>,
}

/// One active viewer's claim of a suffix in a [`Claims`] snapshot.
struct ViewerClaim {
    suffix: String,
    /// The viewer as documents name it; its `edits` is decided per read document.
    viewer: PluginViewer,
    /// The request methods it may ask while it draws one side of a change.
    preview_methods: Vec<String>,
    /// Its manifest opts in to edits (`edits = true`).
    edits: bool,
    /// Its manifest opts in to native artifact reveal, enabled only on live document reads.
    reveal_artifacts: bool,
    private_state: bool,
    importer: Option<PluginImporter>,
}

impl Claims {
    /// Reads the claims of the extensions installed in `directory`.
    fn read(directory: &Path) -> Result<Self, WorkbenchError> {
        let active: Vec<(RegistryEntry, Manifest)> =
            evaluate(directory, &registry::load(directory)?, None)
                .into_iter()
                .filter(Evaluated::active)
                .filter_map(|evaluated| Some((evaluated.entry, evaluated.manifest.ok()?)))
                .collect();
        let mut viewers: Vec<ViewerClaim> = active
            .iter()
            .flat_map(|(entry, manifest)| {
                manifest.viewers.iter().map(|viewer| ViewerClaim {
                    suffix: viewer.suffix.clone(),
                    viewer: PluginViewer {
                        plugin_id: manifest.id.clone(),
                        checksum: entry.checksum.clone(),
                        plugin_name: manifest.name.clone(),
                        entry: viewer.entry.clone(),
                        requests: viewer.requests,
                        edits: false,
                        request_snapshots: viewer.request_snapshots,
                        reveal_artifacts: false,
                        private_installation: None,
                        private_state: false,
                    },
                    preview_methods: viewer.preview_methods.clone(),
                    edits: viewer.edits,
                    reveal_artifacts: viewer.reveal_artifacts,
                    private_state: viewer.private_state,
                    importer: viewer.importer.as_ref().map(|import| PluginImporter {
                        plugin_id: manifest.id.clone(),
                        plugin_name: manifest.name.clone(),
                        checksum: entry.checksum.clone(),
                        private_installation: None,
                        entry: import.entry.clone(),
                        label: import.label.clone(),
                        file: import.file.clone(),
                        private_state: viewer.private_state,
                    }),
                })
            })
            .collect();
        viewers.sort_by(|left, right| longest_first(&left.suffix, &right.suffix));
        let mut validators: Vec<(String, String)> = active
            .iter()
            .flat_map(|(_, manifest)| {
                manifest
                    .validators
                    .iter()
                    .map(|suffix| (suffix.clone(), manifest.id.clone()))
            })
            .collect();
        validators.sort_by(|(left, _), (right, _)| longest_first(left, right));
        // An active program extension has a program for this computer (see `unusable`).
        let mut programs: Vec<ActiveProgram> = active
            .iter()
            .filter_map(|(entry, manifest)| {
                let program = manifest.current_program()?;
                Some(ActiveProgram {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    checksum: entry.checksum.clone(),
                    request_session: manifest.program.as_ref().is_some_and(|p| p.request_session),
                    program: program.split('/').fold(
                        registry::installed_folder(directory, &manifest.id),
                        |path, part| path.join(part),
                    ),
                    agent_tools: manifest.agent_tools,
                    agent_note: manifest.agent_note.clone(),
                })
            })
            .collect();
        programs.sort_by(|left, right| left.id.cmp(&right.id));
        let commands = active
            .iter()
            .flat_map(|(_, manifest)| {
                manifest
                    .commands
                    .iter()
                    .cloned()
                    .map(|command| CommandClaim {
                        plugin_id: manifest.id.clone(),
                        plugin_name: manifest.name.clone(),
                        command,
                    })
            })
            .collect();
        Ok(Self {
            commands,
            viewers,
            validators,
            active: active
                .into_iter()
                .map(|(_, manifest)| manifest.id)
                .collect(),
            programs,
        })
    }

    /// The viewer claiming `relative`'s file name (case-insensitively; the longest claimed suffix
    /// wins), if any.
    pub(crate) fn viewer(&self, relative: &str) -> Option<&PluginViewer> {
        self.claim(relative).map(|claim| &claim.viewer)
    }

    /// Whether the viewer claiming `relative` opted in to edits in its manifest (`edits = true`).
    pub(crate) fn viewer_edits(&self, relative: &str) -> bool {
        self.claim(relative).is_some_and(|claim| claim.edits)
    }

    pub(crate) fn viewer_private_state(&self, relative: &str) -> bool {
        self.claim(relative)
            .is_some_and(|claim| claim.private_state)
    }

    pub(crate) fn viewer_reveal_artifacts(&self, relative: &str) -> bool {
        self.claim(relative)
            .is_some_and(|claim| claim.reveal_artifacts)
    }

    /// The viewer claiming `relative` and the request methods it may ask in a preview of one side
    /// of a change, if the review page can draw `relative` with it: a viewer that makes no
    /// requests always can, one that does only when it names preview methods.
    pub(crate) fn previewer(&self, relative: &str) -> Option<(&PluginViewer, &[String])> {
        self.claim(relative)
            .filter(|claim| !claim.viewer.requests || !claim.preview_methods.is_empty())
            .map(|claim| (&claim.viewer, claim.preview_methods.as_slice()))
    }

    fn claim(&self, relative: &str) -> Option<&ViewerClaim> {
        if self.viewers.is_empty() {
            return None;
        }
        let name = relative.rsplit('/').next()?.to_lowercase();
        self.viewers
            .iter()
            .find(|claim| name.ends_with(claim.suffix.as_str()))
    }

    /// The program extension that validates `relative`'s file name (case-insensitively; the
    /// longest validated suffix wins), if any.
    pub(crate) fn validator(&self, relative: &str) -> Option<&ActiveProgram> {
        if self.validators.is_empty() {
            return None;
        }
        let name = relative.rsplit('/').next()?.to_lowercase();
        let (_, id) = self
            .validators
            .iter()
            .find(|(suffix, _)| name.ends_with(suffix.as_str()))?;
        self.program(id)
    }

    /// Every active program extension, sorted by id: its id, name, absolute program path,
    /// whether it gives agents tools, and its agent note. Agent runs read this snapshot once
    /// per launch; it changes only with a registry write (install, turning on or off,
    /// uninstall), which also publishes `SettingsChanged { area: Plugins }`.
    pub(crate) fn programs(&self) -> &[ActiveProgram] {
        &self.programs
    }

    /// The slash workflows of all active extensions, including viewers with no program.
    pub(crate) fn commands(&self) -> &[CommandClaim] {
        &self.commands
    }

    /// The active program extension `plugin_id`, if it is one.
    pub(crate) fn program(&self, plugin_id: &str) -> Option<&ActiveProgram> {
        self.programs.iter().find(|program| program.id == plugin_id)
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

    /// Whether extension `plugin_id` is active (enabled, valid and without a problem).
    fn is_active(&self, plugin_id: &str) -> bool {
        self.active.iter().any(|id| id == plugin_id)
    }
}

/// Orders suffixes longest first, then by text, so the first match is the longest.
fn longest_first(left: &str, right: &str) -> std::cmp::Ordering {
    right.len().cmp(&left.len()).then(left.cmp(right))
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
    // Only a successful uninstall retires this plugin's in-memory work. Do not invalidate
    // another viewer's unsaved work on a preference change or an unrelated package update.
    retired: BTreeMap<String, String>,
    claims: Option<Arc<Claims>>,
}

impl ClaimsCache {
    /// The kept claims, or claims read from `directory` now.
    fn current(&self, directory: &Path) -> Result<Arc<Claims>, WorkbenchError> {
        let (generation, retired) = {
            let state = self.lock();
            if let Some(claims) = &state.claims {
                return Ok(Arc::clone(claims));
            }
            (state.generation, state.retired.clone())
        };
        let mut claims = Claims::read(directory)?;
        for claim in &mut claims.viewers {
            if claim.private_state || claim.importer.is_some() {
                let installation = retired.get(&claim.viewer.plugin_id);
                claim.viewer.private_installation = installation.cloned();
                if let Some(importer) = &mut claim.importer {
                    importer.private_installation = installation.cloned();
                }
            }
        }
        let claims = Arc::new(claims);
        let mut state = self.lock();
        if state.generation == generation {
            state.claims = Some(Arc::clone(&claims));
        }
        Ok(claims)
    }

    /// Forgets the kept claims, after the registry or an installed folder changed.
    fn invalidate(&self, uninstalled: Option<&str>) {
        let mut state = self.lock();
        state.generation += 1;
        if let Some(id) = uninstalled {
            let generation = state.generation.to_string();
            state.retired.insert(id.to_owned(), generation);
        }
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

/// One registry entry with its installed manifest (or the problem reading it) and the problem
/// that keeps a readable one from being used: no program for this computer, or a suffix
/// conflict.
struct Evaluated {
    entry: RegistryEntry,
    manifest: Result<Manifest, String>,
    problem: Option<String>,
}

impl Evaluated {
    fn active(&self) -> bool {
        self.entry.enabled && self.manifest.is_ok() && self.problem.is_none()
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
                program: manifest.program.is_some(),
                agent_tools: manifest.agent_tools,
                validators: manifest.validators,
                id: self.entry.id,
                name: manifest.name,
                version: manifest.version,
                publisher: manifest.publisher,
                description: manifest.description,
                checksum: self.entry.checksum,
                enabled: self.entry.enabled,
                problem: self.problem,
            },
            Err(problem) => InstalledPlugin {
                name: self.entry.id.clone(),
                id: self.entry.id,
                version: String::new(),
                publisher: String::new(),
                description: None,
                viewers: Vec::new(),
                program: false,
                agent_tools: false,
                validators: Vec::new(),
                checksum: self.entry.checksum,
                enabled: self.entry.enabled,
                problem: Some(problem),
            },
        }
    }
}

/// Reads every installed manifest of `registry`, except the entry `excluded` names, and decides
/// which extensions are active, sorted by name. One that cannot be used on this computer gets
/// that problem and claims nothing. Enabled extensions claim their suffixes in name order; a
/// later one whose suffix is taken, and a disabled one whose suffix an active one claims, gets
/// that conflict.
fn evaluate(directory: &Path, registry: &Registry, excluded: Option<&str>) -> Vec<Evaluated> {
    let mut evaluated: Vec<Evaluated> = registry
        .plugins
        .iter()
        .filter(|entry| Some(entry.id.as_str()) != excluded)
        .map(|entry| Evaluated {
            manifest: registry::installed_manifest(directory, &entry.id),
            entry: entry.clone(),
            problem: None,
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
            item.problem = unusable(manifest).or_else(|| conflict(manifest, &claimed));
            if enabled_pass && item.problem.is_none() {
                claimed.extend(claimed_by(manifest));
            }
        }
    }
    evaluated
}

/// Why `manifest` cannot be used on this computer whatever the other extensions claim: a program
/// extension without a program for it.
fn unusable(manifest: &Manifest) -> Option<String> {
    (manifest.program.is_some() && manifest.current_program().is_none())
        .then(|| NO_PROGRAM.to_owned())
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
    uninstalled: Option<&str>,
) -> Result<(), WorkbenchError> {
    let written = storage::write_personal_settings(
        core.directory(),
        registry::REGISTRY_NAME,
        &registry.to_bytes()?,
    );
    core.plugin_claims_cache()
        .invalidate(uninstalled.filter(|_| written.is_ok()));
    written?;
    state.publish_settings_changed(SettingsArea::Plugins)
}

/// Saves `saved` as `plugin-preferences.json` and announces `SettingsChanged { area: Plugins }`.
fn save_preferences(
    state: &WriterSection<'_>,
    saved: &preferences::PluginPreferences,
) -> Result<(), WorkbenchError> {
    state.save_personal_settings(
        preferences::PREFERENCES_NAME,
        &saved.to_bytes()?,
        SettingsArea::Plugins,
    )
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
            private_state: manifest.viewers.iter().any(|viewer| viewer.private_state),
            import_actions: manifest
                .viewers
                .iter()
                .filter_map(|viewer| viewer.importer.as_ref().map(|import| import.label.clone()))
                .collect(),
            viewers: manifest.suffixes().map(str::to_owned).collect(),
            program: manifest.program.is_some(),
            agent_tools: manifest.agent_tools,
            validators: manifest.validators,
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
    /// `<data>/plugins/` and then moved into place. The extension is on afterwards unless it
    /// has no program for this computer or an active extension already claims one of its
    /// suffixes (then it stays off with that problem), or it replaces a version that was turned
    /// off (then it stays off). Publishes `SettingsChanged { area: Plugins }`.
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

        let _paused = self.core.plugin_sessions().pause(&package.manifest.id);

        let state = self.writer()?;
        let mut saved = registry::load(directory)?;
        let manifest = package.manifest;
        let problem = unusable(&manifest).or_else(|| {
            conflict(
                &manifest,
                &claimed_by_others(directory, &saved, &manifest.id),
            )
        });
        // A replaced version that was turned off stays off; the update is not a choice to use it.
        let kept_off = saved
            .entry(&manifest.id)
            .is_some_and(|entry| !entry.enabled);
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
        if let Err(error) = save_registry(&self.core, &state, &saved, None) {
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
            problem,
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
    /// [`WorkbenchError::Conflict`] when its files are missing or invalid, when it has no program
    /// for this computer, or when an active extension already claims one of its suffixes (the
    /// message names it). An unknown id is [`WorkbenchError::NotFound`]. Publishes
    /// `SettingsChanged { area: Plugins }`.
    pub fn set_plugin_enabled(
        &self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<InstalledPlugin, WorkbenchError> {
        let _paused = self.core.plugin_sessions().pause(plugin_id);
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
        let not_here = manifest.as_ref().ok().and_then(unusable);
        let taken = manifest.as_ref().ok().and_then(|manifest| {
            conflict(manifest, &claimed_by_others(directory, &saved, plugin_id))
        });
        if enabled {
            match (&manifest, &not_here, &taken) {
                (Err(problem), _, _) | (Ok(_), Some(problem), _) => {
                    return Err(WorkbenchError::Conflict(problem.clone()));
                }
                (Ok(_), None, Some(taken)) => {
                    return Err(WorkbenchError::Conflict(format!(
                        "{taken} Turn it off first."
                    )));
                }
                (Ok(_), None, None) => {}
            }
        }
        save_registry(&self.core, &state, &saved, None)?;
        Ok(Evaluated {
            entry,
            manifest,
            problem: not_here.or(taken),
        }
        .into_installed())
    }

    /// Removes extension `plugin_id`: its folder, then its registry entry (REQ-144.2). A folder
    /// that is already gone is fine; an unknown id is [`WorkbenchError::NotFound`]. Publishes
    /// `SettingsChanged { area: Plugins }`.
    pub fn uninstall_plugin(&self, plugin_id: &str) -> Result<(), WorkbenchError> {
        let _paused = self.core.plugin_sessions().pause(plugin_id);
        let state = self.writer()?;
        let directory = self.core.directory();
        let mut saved = registry::load(directory)?;
        if saved.entry(plugin_id).is_none() {
            return Err(not_installed(plugin_id));
        }
        // The folder is moved aside first, so a file in use (a running program, on Windows)
        // refuses the whole removal instead of leaving a half-deleted folder.
        let removed = WorkFolder::reserve(&registry::plugins_folder(directory), "removed");
        let removed = match std::fs::rename(
            registry::installed_folder(directory, plugin_id),
            &removed.path,
        ) {
            Ok(()) => Some(removed),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                removed.disarm();
                None
            }
            Err(error) => {
                removed.disarm();
                return Err(error.into());
            }
        };
        saved.plugins.retain(|entry| entry.id != plugin_id);
        if let Err(error) = private_state::quarantine_on_uninstall(directory, plugin_id, || {
            save_registry(&self.core, &state, &saved, Some(plugin_id))
        }) {
            return Err(match removed {
                Some(removed) => restore(
                    &registry::installed_folder(directory, plugin_id),
                    Some(removed),
                    error,
                ),
                None => error,
            });
        }
        // `removed` drops here and deletes the files.
        drop(removed);
        // After the registry write, so a refused removal keeps the preferences too. Should this
        // write fail, the extension is uninstalled and the error says its preferences remain.
        let mut preferences = preferences::load(directory)?;
        if preferences.preferences.remove(plugin_id).is_some() {
            save_preferences(&state, &preferences)?;
        }
        Ok(())
    }

    /// The preferences the viewer of extension `plugin_id` saved: the text of a JSON object, or
    /// `None` when it saved none. An extension that is not installed is
    /// [`WorkbenchError::NotFound`]; a malformed preferences file is
    /// [`WorkbenchError::InvalidInput`].
    pub fn plugin_preferences(&self, plugin_id: &str) -> Result<Option<String>, WorkbenchError> {
        let directory = self.core.directory();
        if registry::load(directory)?.entry(plugin_id).is_none() {
            return Err(not_installed(plugin_id));
        }
        Ok(preferences::load(directory)?.preferences.remove(plugin_id))
    }

    /// Replaces the preferences of extension `plugin_id` with `preferences`, the text of a JSON
    /// object of at most 16 KiB, kept across restarts until the extension is uninstalled.
    /// Refuses with [`WorkbenchError::InvalidInput`] or [`WorkbenchError::Limit`] when the text
    /// breaks those rules or the file would exceed 1 MiB, and with [`WorkbenchError::NotFound`]
    /// when the extension is not installed. Publishes `SettingsChanged { area: Plugins }`.
    pub fn save_plugin_preferences(
        &self,
        plugin_id: &str,
        preferences: String,
    ) -> Result<(), WorkbenchError> {
        preferences::require_preferences(&preferences)?;
        let state = self.writer()?;
        let directory = self.core.directory();
        if registry::load(directory)?.entry(plugin_id).is_none() {
            return Err(not_installed(plugin_id));
        }
        let mut saved = preferences::load(directory)?;
        saved.preferences.insert(plugin_id.to_owned(), preferences);
        save_preferences(&state, &saved)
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
        let claims = self.core.plugin_claims()?;
        if !claims.is_active(plugin_id) {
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
            allows_local_workers: claims.viewers.iter().any(|claim| {
                claim.importer.as_ref().is_some_and(|import| {
                    import.plugin_id == plugin_id
                        && (import.entry == path
                            || (claim.private_state && claim.viewer.entry == path))
                })
            }),
        })
    }

    /// Asks the program of extension `plugin_id`, for its viewer of document `path` in
    /// specification `specification_id`, to answer `method` with `params` (SPEC-031 §3). The
    /// core reads the document itself and sends its saved text with the request; runs the
    /// program once, bounded by its limits and `cancellation`. Call it on the external lane.
    ///
    /// Errors: [`WorkbenchError::InvalidInput`] for a method outside
    /// `^[a-z][a-z0-9_.-]{0,63}$`, for a viewer that does not make requests, and for the error the
    /// program answered (its message); [`WorkbenchError::Limit`] for `params` over 1 MiB of
    /// JSON; [`WorkbenchError::Conflict`] when the document's revision is no longer `revision` or
    /// extension `plugin_id` no longer draws it; [`WorkbenchError::Unavailable`] when the program
    /// did not answer; the errors of reading the document.
    pub fn plugin_request(
        &self,
        specification_id: &str,
        plugin_id: &str,
        path: &str,
        revision: &str,
        method: &str,
        params: &serde_json::Value,
        cancellation: &Cancellation,
    ) -> Result<serde_json::Value, WorkbenchError> {
        require_request(method, params)?;
        let (document, program) =
            self.viewer_program(specification_id, plugin_id, path, cancellation)?;
        if document.revision != revision {
            return Err(WorkbenchError::Conflict(format!(
                "{path} changed. The viewer asks again with the new text."
            )));
        }
        ask_viewer_program(
            &self.core,
            &program,
            method,
            params,
            path,
            &document.source,
            cancellation,
        )
    }

    /// Reads document `path` of `specification_id` for a request or an edit of extension
    /// `plugin_id`'s viewer, with that extension's program.
    ///
    /// Errors: [`WorkbenchError::Conflict`] when extension `plugin_id` no longer draws the
    /// document or has no active program; [`WorkbenchError::InvalidInput`] for a viewer that does
    /// not make requests; the errors of reading the document.
    fn viewer_program(
        &self,
        specification_id: &str,
        plugin_id: &str,
        path: &str,
        cancellation: &Cancellation,
    ) -> Result<(crate::DocumentSnapshot, ActiveProgram), WorkbenchError> {
        let document =
            self.read_document_with_cancellation(specification_id, path, cancellation)?;
        let no_longer_shown = || {
            WorkbenchError::Conflict(format!(
                "{path} is no longer shown by the extension {plugin_id}."
            ))
        };
        let viewer = document
            .viewer
            .as_ref()
            .filter(|viewer| viewer.plugin_id == plugin_id)
            .ok_or_else(no_longer_shown)?;
        if !viewer.requests {
            return Err(WorkbenchError::InvalidInput(format!(
                "The viewer of {} does not make requests.",
                viewer.plugin_name
            )));
        }
        let program = self
            .core
            .plugin_claims()?
            .program(plugin_id)
            .cloned()
            .ok_or_else(no_longer_shown)?;
        Ok((document, program))
    }
}

/// Runs `method` with `params` about document `path` with text `source` in `program` (a viewer's
/// request or edit) and returns its result. Errors: the error the program answered, as
/// [`WorkbenchError::InvalidInput`] with its message; those of [`program::request`].
fn ask_viewer_program(
    core: &CoreState,
    program: &ActiveProgram,
    method: &str,
    params: &serde_json::Value,
    path: &str,
    source: &str,
    cancellation: &Cancellation,
) -> Result<serde_json::Value, WorkbenchError> {
    let answer = if program.request_session {
        let request = serde_json::json!({ "version": 1, "method": method, "params": params,
            "document": { "path": path, "source": source } });
        if serde_json::to_vec(&request)?.len() > program::REQUEST_LIMIT {
            return Err(WorkbenchError::Limit(
                "The extension request is larger than 8 MiB.".into(),
            ));
        }
        core.plugin_sessions()
            .request(core, program, request, cancellation)?
    } else {
        program::request(
            core.directory(),
            program,
            method,
            params,
            Some(program::RequestDocument { path, source }),
            cancellation,
        )?
    };
    match answer {
        program::Answer::Result(result) => Ok(result),
        program::Answer::Error(message) => Err(WorkbenchError::InvalidInput(message)),
    }
}

/// A selected extension's agent tools route background rendering through the same owner as
/// the viewer. Source comes from the authenticated turn's folder, never tool-supplied bytes.
pub(crate) fn session_agent_request(
    core: &CoreState,
    turn: &crate::agent::tools::LiveTurn,
    value: &serde_json::Value,
) -> Result<serde_json::Value, WorkbenchError> {
    let id = value["plugin_id"]
        .as_str()
        .ok_or_else(|| WorkbenchError::InvalidInput("A plugin id is required.".into()))?;
    if !turn.plugin_sessions.iter().any(|allowed| allowed == id) {
        return Err(WorkbenchError::InvalidInput(
            "This extension is not active for the current turn.".into(),
        ));
    }
    let claims = core.plugin_claims()?;
    let program = claims
        .program(id)
        .filter(|p| p.request_session)
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The extension session is no longer available.".into())
        })?;
    let method = value["method"]
        .as_str()
        .ok_or_else(|| WorkbenchError::InvalidInput("A render method is required.".into()))?;
    if !matches!(
        method,
        "render.start" | "render.status" | "render.cancel" | "render.image"
    ) {
        return Err(WorkbenchError::InvalidInput(
            "Only render start, status, image and cancellation are available to this bridge."
                .into(),
        ));
    }
    let params = &value["params"];
    require_request(method, params)?;
    let document = if method == "render.start" {
        let relative = value["path"]
            .as_str()
            .ok_or_else(|| WorkbenchError::InvalidInput("A document path is required.".into()))?;
        let path = crate::spec_path::SpecPath::parse(relative)?;
        if !claims
            .viewer(path.as_str())
            .is_some_and(|v| v.plugin_id == id)
        {
            return Err(WorkbenchError::InvalidInput(
                "The extension does not own this document type.".into(),
            ));
        }
        let root = files::open_root(&turn.folder, None)?;
        let bytes = files::read_verified_with_cancellation(
            &root,
            &path,
            2 * 1024 * 1024,
            &turn.cancellation,
        )?;
        let source = String::from_utf8(bytes)
            .map_err(|_| WorkbenchError::InvalidInput("The document is not UTF-8.".into()))?;
        Some(serde_json::json!({"path":path.as_str(),"source":source}))
    } else {
        None
    };
    let mut request = serde_json::json!({"version":1,"method":method,"params":params});
    if let Some(document) = document {
        request["document"] = document;
    }
    match core
        .plugin_sessions()
        .request(core, program, request, &turn.cancellation)?
    {
        program::Answer::Result(result) => Ok(result),
        program::Answer::Error(message) => Err(WorkbenchError::InvalidInput(message)),
    }
}

/// The largest `params` of a viewer request, as JSON bytes.
const REQUEST_PARAMS_LIMIT: usize = 1024 * 1024;

/// Refuses a viewer request with a method that is not valid or `params` over
/// [`REQUEST_PARAMS_LIMIT`].
fn require_request(method: &str, params: &serde_json::Value) -> Result<(), WorkbenchError> {
    require_method(method)?;
    if serde_json::to_vec(params)?.len() > REQUEST_PARAMS_LIMIT {
        return Err(WorkbenchError::Limit(format!(
            "The request parameters are larger than {} MiB.",
            REQUEST_PARAMS_LIMIT / 1024 / 1024
        )));
    }
    Ok(())
}

/// Refuses a viewer request method outside `^[a-z][a-z0-9_.-]{0,63}$`.
fn require_method(method: &str) -> Result<(), WorkbenchError> {
    let mut characters = method.chars();
    let valid = characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && method.len() <= 64
        && characters
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'));
    if valid {
        Ok(())
    } else {
        Err(WorkbenchError::InvalidInput(format!(
            "The request method `{method}` is not valid: use 1 to 64 lowercase letters, digits, dots, hyphens and underscores, starting with a letter."
        )))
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

/// A uniquely named folder, under `<data>/plugins/` (`.<purpose>-<uuid>`, never a valid id) or
/// a program's run folder (`<data>/plugin-runs/<uuid>`), that is removed with its contents when
/// dropped, unless disarmed.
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
        Self::create_at(Self::name(plugins, purpose))
    }

    /// Creates the new folder `path`, whose parent exists.
    fn create_at(path: PathBuf) -> Result<Self, WorkbenchError> {
        std::fs::create_dir(&path)?;
        Ok(Self { path, armed: true })
    }

    /// Names a folder that does not exist yet, for a rename into it.
    fn reserve(plugins: &Path, purpose: &str) -> Self {
        Self {
            path: Self::name(plugins, purpose),
            armed: true,
        }
    }

    fn name(plugins: &Path, purpose: &str) -> PathBuf {
        plugins.join(format!(".{purpose}-{}", uuid::Uuid::new_v4()))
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

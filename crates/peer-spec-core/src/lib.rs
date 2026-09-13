//! Peer Spec's reusable workbench: catalog, exact files, persistence and document presentation.
//! Native clients own view state. Serialized commands own all durable/catalog state in this crate.
pub mod anchors;
mod cancellation;
mod catalog;
pub mod conversations;
mod creation;
pub mod discussions;
pub mod domain;
mod files;
mod reader;
mod storage;
pub use cancellation::Cancellation;
pub use domain::*;
use rusqlite::params;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// A local workbench owns one serialized SQLite writer and the in-memory catalog used for filtering.
pub struct Workbench {
    state: Mutex<State>,
}
/// State never leaves the command boundary; native clients receive independent value snapshots.
struct State {
    store: storage::Store,
    catalog: CatalogSnapshot,
    creation_previews: HashMap<String, creation::PreparedCreation>,
}
impl Workbench {
    /// Opens application-owned storage without starting a provider, network service or source scan.
    pub fn new(data_directory: &str) -> Result<Self, WorkbenchError> {
        let store = storage::Store::open(Path::new(data_directory))?;
        let initial = store.catalog()?;
        let mut warnings = Vec::new();
        for project in &initial.projects {
            if let Err(error) = creation::recover(&store, project) {
                warnings.push((project.id.clone(), error.to_string()));
            }
        }
        let mut catalog = store.catalog()?;
        for (id, warning) in warnings {
            if let Some(project) = catalog.projects.iter_mut().find(|p| p.id == id) {
                project.warnings.push(warning);
            }
        }
        Ok(Self {
            state: Mutex::new(State {
                store,
                catalog,
                creation_previews: HashMap::new(),
            }),
        })
    }
    fn state(&self) -> Result<MutexGuard<'_, State>, WorkbenchError> {
        self.state.lock().map_err(|_| {
            WorkbenchError::RecoveryRequired(
                "An interrupted core operation requires restarting the workbench.".into(),
            )
        })
    }
    pub fn list_catalog(&self) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok(self.state()?.catalog.clone())
    }
    pub fn filter_catalog(
        &self,
        query: &str,
        scope: SearchScope,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok(catalog::filter(&self.state()?.catalog, query, scope))
    }
    pub fn add_project(&self, path: &str, label: &str) -> Result<AddProjectResult, WorkbenchError> {
        self.add_project_with_cancellation(path, label, &Cancellation::new())
    }
    /// Registers a project before observing it; cancellation never claims to undo that durable registration.
    pub fn add_project_with_cancellation(
        &self,
        path: &str,
        label: &str,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        cancellation.check()?;
        let id = {
            let mut state = self.state()?;
            let id = catalog::add_project(&state.store, path, label)?;
            reload(&mut state)?;
            id
        };
        let catalog = self.refresh_project_with_cancellation(&id, cancellation)?;
        Ok(AddProjectResult {
            project_id: id,
            catalog,
        })
    }
    pub fn refresh_project(&self, project_id: &str) -> Result<CatalogSnapshot, WorkbenchError> {
        self.refresh_project_with_cancellation(project_id, &Cancellation::new())
    }
    /// Observes outside the SQLite mutex and publishes only the same uncancelled project configuration.
    pub fn refresh_project_with_cancellation(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        cancellation.check()?;
        let (observed_project, expected) = {
            let state = self.state()?;
            (
                project(&state, project_id)?,
                state.store.project_identity(project_id)?,
            )
        };
        let mut scan = catalog::observe_project(&observed_project, &expected, cancellation)?;
        cancellation.check()?;
        let mut state = self.state()?;
        let current = project(&state, project_id)?;
        if current.path != observed_project.path || current.roots != observed_project.roots {
            return Err(WorkbenchError::Conflict(
                "The project configuration changed during discovery. Refresh again.".into(),
            ));
        }
        catalog::publish_project_scan(&state.store, &current, &mut scan, cancellation)?;
        let warnings = scan.warnings().to_vec();
        reload(&mut state)?;
        let row = state
            .catalog
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| WorkbenchError::Unavailable("The project was removed.".into()))?;
        row.warnings = warnings;
        Ok(state.catalog.clone())
    }
    pub fn set_project_roots(
        &self,
        project_id: &str,
        roots: Vec<String>,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        self.set_project_roots_with_cancellation(project_id, roots, &Cancellation::new())
    }
    /// Saves validated roots before discovery; cancellation can stop only the later observation.
    pub fn set_project_roots_with_cancellation(
        &self,
        project_id: &str,
        roots: Vec<String>,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        cancellation.check()?;
        let roots = catalog::validate_roots(&roots)?;
        {
            let mut state = self.state()?;
            let project = project(&state, project_id)?;
            let identity = state.store.project_identity(project_id)?;
            let root = files::open_root(Path::new(&project.path), Some(&identity))?;
            let mut existing_identities = Vec::new();
            for relative in &roots {
                cancellation.check()?;
                // Existing roots must be reachable without following a link. Missing roots stay uncreated.
                let mut current = root.try_clone()?;
                for component in Path::new(relative).components() {
                    let name = component.as_os_str().to_str().ok_or_else(|| {
                        WorkbenchError::InvalidEncoding("Invalid folder name.".into())
                    })?;
                    match files::open_child(&current, name, true) {
                        Ok(child) => current = child,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                        Err(error) => return Err(error.into()),
                    }
                }
                if let Ok(directory) = files::open_relative(&root, Path::new(relative), true) {
                    let identity = files::identity(&directory.metadata()?);
                    if existing_identities.contains(&identity) {
                        return Err(WorkbenchError::InvalidInput(
                            "Two discovery paths identify the same folder.".into(),
                        ));
                    }
                    existing_identities.push(identity);
                }
            }
            let transaction = state.store.connection.unchecked_transaction()?;
            state.store.connection.execute(
                "UPDATE projects SET roots=?1 WHERE id=?2",
                params![serde_json::to_string(&roots)?, project_id],
            )?;
            for specification in &project.specifications {
                if !roots
                    .iter()
                    .any(|r| Path::new(&specification.relative_path).parent() == Some(Path::new(r)))
                {
                    state.store.connection.execute(
                        "UPDATE specifications SET project_id=NULL WHERE id=?",
                        [&specification.id],
                    )?;
                }
            }
            transaction.commit()?;
            reload(&mut state)?;
        }
        self.refresh_project_with_cancellation(project_id, cancellation)
    }
    pub fn open_specification(&self, path: &str) -> Result<SpecificationRow, WorkbenchError> {
        let (path, identity) = files::canonical_directory(Path::new(path))?;
        let mut state = self.state()?;
        let id = catalog::register_spec(&state.store, &path, &identity, None, "")?;
        reload(&mut state)?;
        specification(&state, &id)
    }
    /// Repairs a locator only when the selected folder retains the exact registered filesystem identity.
    pub fn repair_specification(
        &self,
        specification_id: &str,
        path: &str,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let (path, actual) = files::canonical_directory(Path::new(path))?;
        let mut state = self.state()?;
        let expected = state.store.spec_identity(specification_id)?;
        if actual != expected {
            return Err(WorkbenchError::Conflict(
                "This is a different folder. Open it separately to preserve the original history."
                    .into(),
            ));
        }
        let transaction = state.store.connection.unchecked_transaction()?;
        catalog::register_spec(&state.store, &path, &actual, None, "")?;
        state.store.connection.execute(
            "UPDATE specifications SET project_id=NULL,relative_path='' WHERE id=?",
            [specification_id],
        )?;
        transaction.commit()?;
        reload(&mut state)?;
        specification(&state, specification_id)
    }
    pub fn preview_creation(
        &self,
        project_id: &str,
        root: &str,
        folder: &str,
    ) -> Result<CreationPlan, WorkbenchError> {
        let mut state = self.state()?;
        let project = project(&state, project_id)?;
        let prepared = creation::preview(&state.store, &project, root, folder)?;
        if state.creation_previews.len() >= 64 {
            state.creation_previews.clear()
        }
        let plan = prepared.plan.clone();
        state
            .creation_previews
            .insert(plan.plan_id.clone(), prepared);
        Ok(plan)
    }
    pub fn create_specification(
        &self,
        project_id: &str,
        root: &str,
        title: &str,
        folder: &str,
        plan_id: &str,
    ) -> Result<SpecificationRow, WorkbenchError> {
        let mut state = self.state()?;
        let project = project(&state, project_id)?;
        let prepared = state
            .creation_previews
            .get(plan_id)
            .cloned()
            .ok_or_else(|| {
                WorkbenchError::Conflict(
                    "Review a current creation preview before creating this specification.".into(),
                )
            })?;
        if prepared.project_id != project_id || prepared.root != root || prepared.folder != folder {
            return Err(WorkbenchError::Conflict(
                "The creation draft changed after preview.".into(),
            ));
        }
        let id = creation::create(&state.store, &project, &prepared, title)?;
        state.creation_previews.remove(plan_id);
        reload(&mut state)?;
        specification(&state, &id)
    }
    pub fn list_documents(
        &self,
        specification_id: &str,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        self.list_documents_with_cancellation(specification_id, &Cancellation::new())
    }
    pub fn list_documents_with_cancellation(
        &self,
        specification_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Vec<DocumentEntry>, WorkbenchError> {
        cancellation.check()?;
        let (row, expected) = {
            let state = self.state()?;
            (
                specification(&state, specification_id)?,
                state.store.spec_identity(specification_id)?,
            )
        };
        let root = files::open_root(Path::new(&row.path), Some(&expected))?;
        Ok(files::inventory_with_cancellation(&root, cancellation)?
            .into_iter()
            .map(|file| DocumentEntry {
                title: Path::new(&file.relative)
                    .file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(&file.relative)
                    .into(),
                kind: files::kind(&file.relative),
                size: file.metadata.len(),
                relative_path: file.relative,
            })
            .collect())
    }
    pub fn read_document(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        self.read_document_with_cancellation(specification_id, relative_path, &Cancellation::new())
    }
    pub fn read_document_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<DocumentSnapshot, WorkbenchError> {
        cancellation.check()?;
        let state = self.state()?;
        let row = specification(&state, specification_id)?;
        let expected = state.store.spec_identity(specification_id)?;
        let root = files::open_root(Path::new(&row.path), Some(&expected))?;
        reader::render_with_cancellation(
            &state.store,
            &root,
            specification_id,
            relative_path,
            cancellation,
        )
    }
    /// Captures immutable evidence only if saved bytes still match the displayed revision.
    pub fn capture_source_anchor(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        range: anchors::Utf8Range,
        kind: anchors::AnchorKind,
    ) -> Result<anchors::SourceAnchor, WorkbenchError> {
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            relative_path,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(expected_revision)
            .map_err(anchor_error)?;
        anchors::SourceAnchor::capture(&snapshot, range, kind).map_err(anchor_error)
    }
    /// Converts UTF-16 coordinates in the exact displayed source after checking its saved revision.
    pub fn capture_source_anchor_utf16(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        range: anchors::Utf16Range,
        kind: anchors::AnchorKind,
    ) -> Result<anchors::SourceAnchor, WorkbenchError> {
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            relative_path,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(expected_revision)
            .map_err(anchor_error)?;
        anchors::SourceAnchor::capture_utf16(&snapshot, range, kind).map_err(anchor_error)
    }
    /// Resolves an anchor only against a current saved file with the original filesystem identity.
    pub fn resolve_source_anchor(
        &self,
        specification_id: &str,
        current_relative_path: &str,
        anchor: &anchors::SourceAnchor,
    ) -> Result<anchors::AnchorResolution, WorkbenchError> {
        let snapshot = self.source_snapshot_with_cancellation(
            specification_id,
            current_relative_path,
            &Cancellation::new(),
        )?;
        Ok(anchor.resolve(&snapshot))
    }
    fn source_snapshot_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<anchors::SourceSnapshot, WorkbenchError> {
        cancellation.check()?;
        if !matches!(files::kind(relative_path), DocumentKind::Markdown) {
            return Err(WorkbenchError::InvalidInput(
                "Discussion anchors require a supported Markdown source file.".into(),
            ));
        }
        let (row, expected) = {
            let state = self.state()?;
            (
                specification(&state, specification_id)?,
                state.store.spec_identity(specification_id)?,
            )
        };
        let root = files::open_root(Path::new(&row.path), Some(&expected))?;
        let path = files::relative_path(relative_path)?;
        if !files::inventory_with_cancellation(&root, cancellation)?
            .iter()
            .any(|entry| entry.relative == relative_path)
        {
            return Err(WorkbenchError::Unavailable(
                "The anchor source is outside this specification inventory.".into(),
            ));
        }
        let verified = files::read_verified_file_with_cancellation(
            &root,
            &path,
            files::TEXT_LIMIT,
            cancellation,
        )?;
        let revision = files::digest(&verified.bytes);
        anchors::SourceSnapshot::verified(
            relative_path,
            &revision,
            &verified.bytes,
            verified.identity,
        )
        .map_err(anchor_error)
    }
    pub fn read_asset(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<AssetData, WorkbenchError> {
        self.read_asset_with_cancellation(specification_id, relative_path, &Cancellation::new())
    }
    pub fn read_asset_with_cancellation(
        &self,
        specification_id: &str,
        relative_path: &str,
        cancellation: &Cancellation,
    ) -> Result<AssetData, WorkbenchError> {
        cancellation.check()?;
        let state = self.state()?;
        let row = specification(&state, specification_id)?;
        let expected = state.store.spec_identity(specification_id)?;
        let root = files::open_root(Path::new(&row.path), Some(&expected))?;
        let path = files::relative_path(relative_path)?;
        if !files::inventory_with_cancellation(&root, cancellation)?
            .iter()
            .any(|entry| entry.relative == relative_path)
        {
            return Err(WorkbenchError::Unavailable(
                "The asset is outside this specification inventory.".into(),
            ));
        }
        let mime = files::mime(relative_path).ok_or_else(|| {
            WorkbenchError::InvalidInput("This asset format is not supported.".into())
        })?;
        let bytes =
            files::read_verified_with_cancellation(&root, &path, files::ASSET_LIMIT, cancellation)?;
        cancellation.check()?;
        let resource = state.store.retain_asset(&bytes, mime)?;
        state.store.asset(&resource)
    }
    pub fn read_captured_asset(&self, resource_id: &str) -> Result<AssetData, WorkbenchError> {
        self.state()?.store.asset(resource_id)
    }
}
fn project(state: &State, id: &str) -> Result<ProjectRow, WorkbenchError> {
    state
        .catalog
        .projects
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| WorkbenchError::Unavailable("The project is no longer registered.".into()))
}
fn specification(state: &State, id: &str) -> Result<SpecificationRow, WorkbenchError> {
    state
        .catalog
        .projects
        .iter()
        .flat_map(|p| &p.specifications)
        .chain(&state.catalog.standalone_specs)
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The specification is no longer registered.".into())
        })
}

fn anchor_error(error: anchors::AnchorError) -> WorkbenchError {
    match error {
        anchors::AnchorError::RevisionDigestMismatch { .. } => {
            WorkbenchError::Conflict(error.to_string())
        }
        _ => WorkbenchError::InvalidInput(error.to_string()),
    }
}
fn reload(state: &mut State) -> Result<(), WorkbenchError> {
    let previous: HashMap<_, _> = state
        .catalog
        .projects
        .iter()
        .map(|p| (p.id.clone(), p.warnings.clone()))
        .collect();
    state.catalog = state.store.catalog()?;
    for row in &mut state.catalog.projects {
        if let Some(warnings) = previous.get(&row.id) {
            row.warnings = warnings.clone()
        }
    }
    Ok(())
}

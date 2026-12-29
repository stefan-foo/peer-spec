//! Project lifecycle and discovery commands own opened state and stale-observation rejection.
//! Catalog inspection uses files without any lock; publication and retained settings commit in
//! short writer sections that revalidate generations and identities (prepare → commit).
//! Every scan registers its supersession key (`operations::ScanKind`) for as long as it runs.
mod root_completion;
use crate::agent::companion;
use crate::operations::ScanKind;
use crate::spec_path::SpecPath;
use crate::{
    AddProjectResult, Cancellation, CatalogSnapshot, CoreState, ProjectTrust, Workbench,
    WorkbenchError, catalog, creation, files, project, storage, storage::Store,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::Arc;

/// The specification roots of a newly added project, relative to its folder.
pub(crate) const DEFAULT_ROOTS: [&str; 4] =
    [".specs", "specs", "openspec/changes", "openspec/specs"];

impl Workbench {
    /// Reconciles explicitly opened locators without enumerating their parents or granting writes.
    /// A recreated folder gets a new identity; unavailable histories remain retained.
    pub fn refresh_standalone_specifications(
        &self,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok((*self.core.refresh_standalone_specifications(cancellation)?).clone())
    }
}

impl CoreState {
    /// The standalone reconciliation behind [`Workbench::refresh_standalone_specifications`],
    /// shared with the core watch set, which runs it without an interface call.
    pub(crate) fn refresh_standalone_specifications(
        &self,
        cancellation: &Cancellation,
    ) -> Result<Arc<CatalogSnapshot>, WorkbenchError> {
        // Metadata walking stays outside the serialized writer, just like project discovery.
        let specifications = self.catalog().standalone_specs.clone();
        let mut observations = Vec::with_capacity(specifications.len());
        for specification in specifications {
            cancellation.check()?;
            let observed = match files::open_root(Path::new(&specification.path), None) {
                Ok(root) => Some((
                    files::identity(&root)?,
                    files::inspect_candidate_with_cancellation(&root, 0, &mut 0, cancellation)?
                        .modified_at,
                )),
                Err(WorkbenchError::NotFound(_)) => None,
                Err(error) => return Err(error),
            };
            observations.push((specification, observed));
        }
        let mut state = self.writer()?;
        let current = state.catalog();
        let transaction = state.store.connection.unchecked_transaction()?;
        for (specification, observed) in observations {
            cancellation.check()?;
            if !current
                .standalone_specs
                .iter()
                .any(|current| current.id == specification.id && current.path == specification.path)
            {
                continue;
            }
            let path = Path::new(&specification.path);
            match observed {
                Some((identity, modified_at)) => {
                    // A changed or vanished locator belongs to the next filesystem refresh.
                    let current = match files::open_root(path, None) {
                        Ok(current) => current,
                        Err(WorkbenchError::NotFound(_)) => continue,
                        Err(error) => return Err(error),
                    };
                    if files::identity(&current)? != identity {
                        continue;
                    }
                    let id = catalog::register_spec(&state.store, path, &identity, None, "")?;
                    transaction.execute(
                        "UPDATE specifications SET modified_at=?1 WHERE id=?2",
                        params![modified_at, id],
                    )?;
                }
                None => match files::open_root(path, None) {
                    Ok(_) => continue,
                    Err(WorkbenchError::NotFound(_)) => {
                        transaction.execute(
                            "UPDATE specifications SET available=0 WHERE id=?",
                            [&specification.id],
                        )?;
                    }
                    Err(error) => return Err(error),
                },
            }
        }
        cancellation.check()?;
        transaction.commit()?;
        state.publish_catalog()?;
        Ok(state.catalog())
    }
}

impl Workbench {
    pub fn add_project(
        &self,
        path: &str,
        label: &str,
        trust: ProjectTrust,
    ) -> Result<AddProjectResult, WorkbenchError> {
        self.add_project_with_cancellation(path, label, trust, &Cancellation::new())
    }
    /// Registers a project before observing it; cancellation never claims to undo that durable registration.
    /// A known verified identity reopens with its retained label, roots and history. `trust` is
    /// the user's answer in the add-project flow (D39) and also replaces a reopened project's
    /// trust. The scan is a user mutation: it supersedes the project's background scans.
    pub fn add_project_with_cancellation(
        &self,
        path: &str,
        label: &str,
        trust: ProjectTrust,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        cancellation.check()?;
        let (path, identity) = files::canonical_directory(Path::new(path))?;
        let id = {
            let mut state = self.writer()?;
            let transaction = state.store.connection.unchecked_transaction()?;
            let id = register_project(&state.store, &path, &identity, label, trust)?;
            transaction.commit()?;
            state.publish_catalog()?;
            id
        };
        let catalog = self.scan_project(ScanKind::UserMutation, &id, cancellation)?;
        Ok(AddProjectResult {
            project_id: id,
            catalog,
        })
    }
    pub fn refresh_project(&self, project_id: &str) -> Result<CatalogSnapshot, WorkbenchError> {
        self.refresh_project_with_cancellation(project_id, &Cancellation::new())
    }
    /// Observes without any lock and publishes only the same uncancelled project configuration.
    /// A scan that overlaps a running Git checkout is refused; the checkout refreshes afterwards.
    ///
    /// This is a background scan: a newer background scan of the project cancels it, and it
    /// never cancels a running root save or other user mutation of the project.
    pub fn refresh_project_with_cancellation(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        cancellation.check()?;
        self.scan_project(ScanKind::Background, project_id, cancellation)
    }

    /// Scans one project under the supersession key `kind`; see [`crate::operations`].
    pub(crate) fn scan_project(
        &self,
        kind: ScanKind,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        Ok((*self.core.scan_project(kind, project_id, cancellation)?).clone())
    }
}

impl CoreState {
    /// Scans one project under the supersession key `kind`; see [`crate::operations`]. Shared with
    /// the core watch set, which scans without an interface call.
    pub(crate) fn scan_project(
        &self,
        kind: ScanKind,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Arc<CatalogSnapshot>, WorkbenchError> {
        let path = project(&self.catalog(), project_id)?.path;
        let _scan = self
            .operations()
            .begin_scan(kind, project_id, Path::new(&path), cancellation);
        self.observe_and_publish(project_id, cancellation)
    }

    /// Observes the project's roots without a lock, then publishes the scan if the project's
    /// generation is unchanged and no checkout reserves its folder.
    fn observe_and_publish(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Arc<CatalogSnapshot>, WorkbenchError> {
        let observed_project = project(&self.catalog(), project_id)?;
        let expected = storage::project_identity(&*self.reads()?, project_id)?;
        let mut scan = catalog::observe_project(&observed_project, &expected, cancellation)?;
        cancellation.check()?;
        let mut state = self.writer()?;
        state
            .checkouts
            .require_unreserved(Path::new(&observed_project.path))?;
        catalog::publish_project_scan(&state.store, &observed_project, &mut scan, cancellation)?;
        state.publish_catalog_with_warnings(project_id, scan.warnings().to_vec())?;
        let catalog = state.catalog();
        if !catalog.projects.iter().any(|p| p.id == project_id) {
            return Err(WorkbenchError::Unavailable(
                "The project was removed.".into(),
            ));
        }
        Ok(catalog)
    }
}

impl Workbench {
    pub fn set_project_roots(
        &self,
        project_id: &str,
        roots: Vec<String>,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        self.set_project_roots_with_cancellation(project_id, roots, &Cancellation::new())
    }
    /// Saves validated roots before discovery. Cancellation before the save commits nothing; after
    /// it, cancellation stops only the observation and the saved roots remain.
    /// Root folders are inspected without the writer; the save revalidates the project generation.
    /// The save and its discovery are one user mutation: they cancel the project's background
    /// scans and an older root save, and no background scan cancels them.
    pub fn set_project_roots_with_cancellation(
        &self,
        project_id: &str,
        roots: Vec<String>,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        cancellation.check()?;
        let roots = catalog::validate_roots(&roots)?;
        let project = project(&self.core.catalog(), project_id)?;
        let _scan = self.core.operations().begin_scan(
            ScanKind::UserMutation,
            project_id,
            Path::new(&project.path),
            cancellation,
        );
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        let root = files::open_root(Path::new(&project.path), Some(&identity))?;
        let mut existing_identities = Vec::new();
        for relative in &roots {
            cancellation.check()?;
            let relative = SpecPath::parse(relative)?;
            // Existing roots must be reachable without following a link. Missing roots stay uncreated.
            let mut current = root.try_clone()?;
            for name in relative.names() {
                match files::open_child(&current, name, true) {
                    Ok(child) => current = child,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                    Err(error) => return Err(error.into()),
                }
            }
            if let Ok(directory) = files::open_relative(&root, &relative, true) {
                let identity = files::identity(&directory)?;
                if existing_identities.contains(&identity) {
                    return Err(WorkbenchError::InvalidInput(
                        "Two discovery paths identify the same folder.".into(),
                    ));
                }
                existing_identities.push(identity);
            }
        }
        {
            let mut state = self.writer()?;
            let transaction = state.store.connection.unchecked_transaction()?;
            // The generation fences both the inspected roots and the cached child rows below.
            require_generation(&state.store, project_id, project.catalog_generation)?;
            state.store.connection.execute(
                "UPDATE projects SET roots=?1,catalog_generation=?2 WHERE id=?3",
                params![
                    serde_json::to_string(&roots)?,
                    next_generation(project.catalog_generation)?,
                    project_id
                ],
            )?;
            let root_paths = roots
                .iter()
                .map(|root| SpecPath::parse(root))
                .collect::<Result<Vec<_>, _>>()?;
            for specification in &project.specifications {
                if !root_paths
                    .iter()
                    .any(|root| catalog::directly_under(&specification.relative_path, root))
                {
                    state.store.connection.execute(
                        "UPDATE specifications SET project_id=NULL WHERE id=?",
                        [&specification.id],
                    )?;
                }
            }
            cancellation.check()?;
            transaction.commit()?;
            state.publish_catalog()?;
        }
        Ok((*self.core.observe_and_publish(project_id, cancellation)?).clone())
    }

    /// Commits the trimmed display label only when the opened project's observed generation is current.
    /// Source paths, identities, discovery roots, ordering and retained history are unchanged.
    /// Running scans of the project are cancelled first, because the new generation would make
    /// their publication stale.
    pub fn rename_project(
        &self,
        project_id: &str,
        label: &str,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let label = project_label(label)?;
        self.core.operations().cancel_project_scans(project_id);
        let mut state = self.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        require_generation(&state.store, project_id, expected_generation)?;
        transaction.execute(
            "UPDATE projects SET label=?1,catalog_generation=?2 WHERE id=?3",
            params![label, next_generation(expected_generation)?, project_id],
        )?;
        transaction.commit()?;
        state.publish_catalog()?;
        Ok((*state.catalog()).clone())
    }

    /// Records whether the user trusts the project's files (D39). Trusting allows agents and
    /// network Git for its specifications from the next request on; withdrawing trust refuses new
    /// ones and does not stop work that already started. The lifecycle generation is unchanged,
    /// so running scans and displayed generations stay valid.
    pub fn set_project_trust(
        &self,
        project_id: &str,
        trust: ProjectTrust,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut state = self.writer()?;
        let changed = state.store.connection.execute(
            "UPDATE projects SET trust=?1 WHERE id=?2 AND opened=1",
            params![storage::stored_trust(trust), project_id],
        )?;
        if changed != 1 {
            return Err(WorkbenchError::Unavailable(
                "The project is no longer opened.".into(),
            ));
        }
        state.publish_catalog()?;
        Ok((*state.catalog()).clone())
    }

    /// Chooses the project's design system (SPEC-024 D56, "Use as design system"), or with
    /// `None` stops using one ("Stop using as design system"). The specification must be one of
    /// the project's own, available, and hold at least one design (D67). The setting is
    /// published with the catalog (`CatalogChanged`), so views showing the design system read it
    /// again; no file changes and the lifecycle generation is unchanged.
    ///
    /// Errors: `InvalidInput` for a specification of another project, a guest's replica or one
    /// without designs; `Unavailable` when the project is no longer opened, the specification
    /// left the project meanwhile, or it is not available; `Cancelled`.
    pub fn set_design_system(
        &self,
        project_id: &str,
        specification_id: Option<&str>,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        if let Some(specification_id) = specification_id {
            let project = crate::project(&self.core.catalog(), project_id)?;
            if !project
                .specifications
                .iter()
                .any(|specification| specification.id == specification_id)
            {
                return Err(WorkbenchError::InvalidInput(
                    "The design system must be a specification of this project.".into(),
                ));
            }
            crate::design::system::require_holds_designs(
                &self.core,
                specification_id,
                cancellation,
            )?;
        }
        cancellation.check()?;
        let mut state = self.writer()?;
        let opened: bool = state.store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND opened=1)",
            [project_id],
            |row| row.get(0),
        )?;
        if !opened {
            return Err(WorkbenchError::Unavailable(
                "The project is no longer opened.".into(),
            ));
        }
        // The specification is checked again under the writer: it still belongs to the project.
        if let Some(specification_id) = specification_id {
            let belongs: bool = state.store.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM specifications WHERE id=?1 AND project_id=?2)",
                params![specification_id, project_id],
                |row| row.get(0),
            )?;
            if !belongs {
                return Err(WorkbenchError::Unavailable(
                    "The specification is no longer in this project.".into(),
                ));
            }
        }
        state.store.connection.execute(
            "UPDATE projects SET design_system=?1 WHERE id=?2",
            params![specification_id, project_id],
        )?;
        state.publish_catalog()?;
        Ok((*state.catalog()).clone())
    }

    /// Hides the project and its children while preserving all records and files.
    /// A stale command, unfinished creation or running Git checkout refuses removal; native callers
    /// first settle their drafts. Running scans of the project are cancelled first.
    pub fn remove_project(
        &self,
        project_id: &str,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        self.core.operations().cancel_project_scans(project_id);
        self.before_automatic_runs(|| self.remove_project_once(project_id, expected_generation))
    }

    fn remove_project_once(
        &self,
        project_id: &str,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut state = self.writer()?;
        let specification_ids = {
            let mut query = state
                .store
                .connection
                .prepare("SELECT id FROM specifications WHERE project_id=?1")?;
            query
                .query_map([project_id], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        self.require_no_agent_for_specifications(&specification_ids, &state.store)?;
        // A run of one of the project's own discussions holds a reservation naming the project.
        // The discussions themselves are kept and hidden with the project; adding the same
        // folder again shows them (SPEC-014 REQ-079.6).
        let project_run_reserved: bool = transaction.query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM agent_reservations r WHERE project_id=?1 AND NOT {})",
                companion::automatic_run("r.run_id")
            ),
            [project_id],
            |row| row.get(0),
        )?;
        if project_run_reserved {
            return Err(WorkbenchError::Conflict(
                "Stop this project's active agent turns before closing it.".into(),
            ));
        }
        for specification_id in &specification_ids {
            crate::review::require_no_reservation(&state.store.connection, specification_id)?;
        }
        require_generation(&state.store, project_id, expected_generation)?;
        creation::require_no_creation_in_progress(&state.store, project_id)?;
        let path: String = transaction.query_row(
            "SELECT path FROM projects WHERE id=?1",
            [project_id],
            |row| row.get(0),
        )?;
        state.checkouts.require_unreserved(Path::new(&path))?;
        self.require_no_automatic_run(&transaction, |run| {
            run.works_for(&specification_ids, &[project_id])
        })?;
        transaction.execute(
            "UPDATE projects SET opened=0,catalog_generation=?1 WHERE id=?2",
            params![next_generation(expected_generation)?, project_id],
        )?;
        transaction.commit()?;
        state
            .creation_previews
            .retain(|_, preview| preview.project_id != project_id);
        state.publish_catalog()?;
        Ok((*state.catalog()).clone())
    }
}

/// Registers or reopens a project at a canonical directory whose identity the caller observed
/// without the writer. The caller owns the surrounding transaction.
pub(crate) fn register_project(
    store: &Store,
    path: &Path,
    identity: &str,
    label: &str,
    trust: ProjectTrust,
) -> Result<String, WorkbenchError> {
    let path_text = files::path_string(path)?;
    if let Some((id, generation)) = store
        .connection
        .query_row(
            "SELECT id,catalog_generation FROM projects WHERE identity=?",
            [identity],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    crate::storage::catalog_generation(r, 1)?,
                ))
            },
        )
        .optional()?
    {
        store.connection.execute(
            "UPDATE projects SET path=?1,opened=1,catalog_generation=?2,trust=?3 WHERE id=?4",
            params![
                path_text,
                next_generation(generation)?,
                storage::stored_trust(trust),
                id
            ],
        )?;
        return Ok(id);
    }
    let count: i64 = store
        .connection
        .query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
    if count >= 100 {
        return Err(WorkbenchError::Limit(
            "The catalog supports up to 100 projects.".into(),
        ));
    }
    let label = project_label(label)?;
    let id = uuid::Uuid::new_v4().to_string();
    store.connection.execute("INSERT INTO projects(id,identity,path,label,roots,ordinal,trust) VALUES(?1,?2,?3,?4,?5,COALESCE((SELECT MAX(ordinal)+1 FROM projects),0),?6)",params![id,identity,path_text,label,serde_json::to_string(&DEFAULT_ROOTS)?,storage::stored_trust(trust)])?;
    Ok(id)
}

/// Reopens a retained project's verified folder without changing its trust, roots or history.
/// The caller owns the transaction and publishes the catalog after it commits. Returns whether
/// the project was reopened; a missing or replaced folder is refused before changing visibility.
pub(crate) fn reopen_retained_project(
    store: &Store,
    project_id: &str,
) -> Result<bool, WorkbenchError> {
    let (path, identity, opened, generation): (String, String, bool, u64) =
        store.connection.query_row(
            "SELECT path,identity,opened,catalog_generation FROM projects WHERE id=?1",
            [project_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    storage::catalog_generation(row, 3)?,
                ))
            },
        )?;
    if opened {
        return Ok(false);
    }
    files::open_root(Path::new(&path), Some(&identity))?;
    store.connection.execute(
        "UPDATE projects SET opened=1,catalog_generation=?2 WHERE id=?1",
        params![project_id, next_generation(generation)?],
    )?;
    Ok(true)
}

/// Refuses agent and network Git work for a specification of an untrusted project (D39), read
/// through any connection; callers check before any provider or Git process starts. A standalone
/// specification belongs to no project and has no trust state, so it is not refused. A joined
/// shared specification whose agents read a linked checkout (SPEC-009 D16) also needs the
/// project that checkout is linked through to be trusted ([`require_trusted_checkout`]).
pub(crate) fn require_trusted_specification(
    connection: &Connection,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    let project: Option<String> = connection
        .query_row(
            "SELECT project_id FROM specifications WHERE id=?1",
            [specification_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The specification is no longer registered.".into())
        })?;
    if let Some(project_id) = project {
        require_trusted_project(connection, &project_id)?;
    }
    let checkout: Option<Option<String>> = connection
        .query_row(
            "SELECT project_id FROM replica_checkouts WHERE specification_id=?1",
            [specification_id],
            |r| r.get(0),
        )
        .optional()?;
    match checkout {
        Some(project_id) => require_trusted_checkout(connection, project_id.as_deref()),
        None => Ok(()),
    }
}

/// Refuses a guest's linked checkout (SPEC-009 D16) unless it goes through an opened, trusted
/// local project, the same answer (D39) a registered project needs before agents read its files.
/// `None` is a checkout linked before schema 26, which names no project and is refused until it
/// is linked again.
pub(crate) fn require_trusted_checkout(
    connection: &Connection,
    project_id: Option<&str>,
) -> Result<(), WorkbenchError> {
    let refused = || {
        WorkbenchError::ProjectNotTrusted(
            "Your checkout of the shared repository is not an open project you trust, so agents are turned off for it. Open your checkout as a project and trust it.".into(),
        )
    };
    let project_id = project_id.ok_or_else(refused)?;
    let opened: Option<bool> = connection
        .query_row(
            "SELECT opened=1 FROM projects WHERE id=?1",
            [project_id],
            |r| r.get(0),
        )
        .optional()?;
    if opened != Some(true) {
        return Err(refused());
    }
    require_trusted_project(connection, project_id)
}

/// Refuses agent work in a discussion of `owner` when its project is untrusted (D39): the
/// specification's ([`require_trusted_specification`]) or the project's own.
pub(crate) fn require_trusted_owner(
    connection: &Connection,
    owner: &crate::conversations::DiscussionOwner,
) -> Result<(), WorkbenchError> {
    match owner {
        crate::conversations::DiscussionOwner::Specification { specification_id } => {
            require_trusted_specification(connection, specification_id)
        }
        crate::conversations::DiscussionOwner::Project { project_id } => {
            require_trusted_project(connection, project_id)
        }
    }
}

/// Refuses agent and network Git work for an untrusted project (D39); see
/// [`require_trusted_specification`].
pub(crate) fn require_trusted_project(
    connection: &Connection,
    project_id: &str,
) -> Result<(), WorkbenchError> {
    let (label, trust) = connection
        .query_row(
            "SELECT label,trust FROM projects WHERE id=?1",
            [project_id],
            |r| Ok((r.get::<_, String>(0)?, storage::project_trust(r, 1)?)),
        )
        .optional()?
        .ok_or_else(|| {
            WorkbenchError::Unavailable("The project is no longer registered.".into())
        })?;
    match trust {
        ProjectTrust::Trusted => Ok(()),
        ProjectTrust::Untrusted => Err(WorkbenchError::ProjectNotTrusted(format!(
            "The project {label} is not trusted, so agents and network Git are turned off for it. Choose Trust project in its menu to allow them."
        ))),
    }
}

fn project_label(label: &str) -> Result<&str, WorkbenchError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "Give the project a name.".into(),
        ));
    }
    Ok(label)
}

pub(crate) fn next_generation(generation: u64) -> Result<i64, WorkbenchError> {
    i64::try_from(generation)
        .ok()
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| WorkbenchError::Limit("The project catalog generation is exhausted.".into()))
}

/// Rechecks durable lifecycle state inside a mutation/publication transaction, never only cached roots.
pub(crate) fn require_generation(
    store: &Store,
    project_id: &str,
    expected_generation: u64,
) -> Result<(), WorkbenchError> {
    let state = store
        .connection
        .query_row(
            "SELECT opened,catalog_generation FROM projects WHERE id=?",
            [project_id],
            |r| {
                Ok((
                    r.get::<_, bool>(0)?,
                    crate::storage::catalog_generation(r, 1)?,
                ))
            },
        )
        .optional()?;
    match state {
        Some((true, generation)) if generation == expected_generation => Ok(()),
        Some((true, _)) => Err(WorkbenchError::Conflict(
            "The project changed. Review its current state and try again.".into(),
        )),
        _ => Err(WorkbenchError::Unavailable(
            "The project is no longer opened.".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_scan_and_creation_preview_cannot_survive_remove_and_reopen_with_identical_roots() {
        let directory =
            std::env::temp_dir().join(format!("peer-spec-generation-{}", uuid::Uuid::new_v4()));
        let path = directory.join("project");
        std::fs::create_dir_all(path.join("specs/Retained")).unwrap();
        std::fs::write(path.join("specs/Retained/README.md"), "# Retained\n").unwrap();
        let app = Workbench::new(directory.join("state").to_str().unwrap()).unwrap();
        let added = app
            .add_project(path.to_str().unwrap(), "Project", ProjectTrust::Trusted)
            .unwrap();
        let observed = &added.catalog.projects[0];
        let cancellation = Cancellation::new();
        let mut scan = {
            let state = app.writer().unwrap();
            catalog::observe_project(
                observed,
                &state.store.project_identity(&observed.id).unwrap(),
                &cancellation,
            )
            .unwrap()
        };
        let preview = app.preview_creation(&observed.id, "specs", "New").unwrap();
        app.remove_project(&observed.id, observed.catalog_generation)
            .unwrap();
        {
            let state = app.writer().unwrap();
            assert!(matches!(
                catalog::publish_project_scan(&state.store, observed, &mut scan, &cancellation),
                Err(WorkbenchError::Unavailable(_))
            ));
        }
        let reopened = app
            .add_project(path.to_str().unwrap(), "Ignored", ProjectTrust::Trusted)
            .unwrap();
        assert_eq!(reopened.catalog.projects[0].roots, observed.roots);
        assert_eq!(reopened.catalog.projects[0].path, observed.path);
        assert_eq!(reopened.catalog.projects[0].id, observed.id);
        {
            let state = app.writer().unwrap();
            assert!(matches!(
                catalog::publish_project_scan(&state.store, observed, &mut scan, &cancellation),
                Err(WorkbenchError::Conflict(_))
            ));
            assert_eq!(
                state.store.catalog().unwrap().projects[0].specifications[0].id,
                observed.specifications[0].id
            );
        }
        assert!(matches!(
            app.create_specification(&observed.id, "specs", "New", "New", &preview.plan_id),
            Err(WorkbenchError::Conflict(_))
        ));
        assert!(!path.join("specs/New").exists());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

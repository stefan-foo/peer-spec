//! Project lifecycle and discovery commands own opened state and stale-observation rejection.
//! Catalog inspection uses files; all publication and retained settings use the serialized store.
mod root_completion;
use crate::{
    AddProjectResult, Cancellation, CatalogSnapshot, Workbench, WorkbenchError, catalog, creation,
    files, project, reload, storage::Store,
};
use rusqlite::{OptionalExtension, params};
use std::path::Path;

impl Workbench {
    /// Reconciles explicitly opened locators without enumerating their parents or granting writes.
    /// A recreated folder gets a new identity; unavailable histories remain retained.
    pub fn refresh_standalone_specifications(
        &self,
        cancellation: &Cancellation,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        // Metadata walking stays outside the serialized writer, just like project discovery.
        let specifications = self.state()?.catalog.standalone_specs.clone();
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
        let mut state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        for (specification, observed) in observations {
            cancellation.check()?;
            if !state
                .catalog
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
        reload(&mut state)?;
        Ok(state.catalog.clone())
    }

    pub fn add_project(&self, path: &str, label: &str) -> Result<AddProjectResult, WorkbenchError> {
        self.add_project_with_cancellation(path, label, &Cancellation::new())
    }
    /// Registers a project before observing it; cancellation never claims to undo that durable registration.
    /// A known verified identity reopens with its retained label, roots and history.
    pub fn add_project_with_cancellation(
        &self,
        path: &str,
        label: &str,
        cancellation: &Cancellation,
    ) -> Result<AddProjectResult, WorkbenchError> {
        cancellation.check()?;
        let id = {
            let mut state = self.state()?;
            let id = register_project(&state.store, path, label)?;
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
        catalog::publish_project_scan(&state.store, &observed_project, &mut scan, cancellation)?;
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
                    let identity = files::identity(&directory)?;
                    if existing_identities.contains(&identity) {
                        return Err(WorkbenchError::InvalidInput(
                            "Two discovery paths identify the same folder.".into(),
                        ));
                    }
                    existing_identities.push(identity);
                }
            }
            let transaction = state.store.connection.unchecked_transaction()?;
            require_generation(&state.store, project_id, project.catalog_generation)?;
            state.store.connection.execute(
                "UPDATE projects SET roots=?1,catalog_generation=?2 WHERE id=?3",
                params![
                    serde_json::to_string(&roots)?,
                    next_generation(project.catalog_generation)?,
                    project_id
                ],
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

    /// Commits the trimmed display label only when the opened project's observed generation is current.
    /// Source paths, identities, discovery roots, ordering and retained history are unchanged.
    pub fn rename_project(
        &self,
        project_id: &str,
        label: &str,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let label = project_label(label)?;
        let mut state = self.state()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        require_generation(&state.store, project_id, expected_generation)?;
        transaction.execute(
            "UPDATE projects SET label=?1,catalog_generation=?2 WHERE id=?3",
            params![label, next_generation(expected_generation)?, project_id],
        )?;
        transaction.commit()?;
        reload(&mut state)?;
        Ok(state.catalog.clone())
    }

    /// Hides the project and its children while preserving all records and files.
    /// A stale command or unfinished creation refuses removal; native callers first settle their drafts.
    pub fn remove_project(
        &self,
        project_id: &str,
        expected_generation: u64,
    ) -> Result<CatalogSnapshot, WorkbenchError> {
        let mut state = self.state()?;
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
        for specification_id in &specification_ids {
            crate::review::require_no_reservation(&state.store, specification_id)?;
        }
        require_generation(&state.store, project_id, expected_generation)?;
        creation::require_no_pending(&state.store, project_id)?;
        transaction.execute(
            "UPDATE projects SET opened=0,catalog_generation=?1 WHERE id=?2",
            params![next_generation(expected_generation)?, project_id],
        )?;
        transaction.commit()?;
        state
            .creation_previews
            .retain(|_, preview| preview.project_id != project_id);
        reload(&mut state)?;
        Ok(state.catalog.clone())
    }
}

pub(crate) fn register_project(
    store: &Store,
    path: &str,
    label: &str,
) -> Result<String, WorkbenchError> {
    let (path, identity) = files::canonical_directory(Path::new(path))?;
    let path_text = files::path_string(&path)?;
    if let Some((id, generation)) = store
        .connection
        .query_row(
            "SELECT id,catalog_generation FROM projects WHERE identity=?",
            [&identity],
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
            "UPDATE projects SET path=?1,opened=1,catalog_generation=?2 WHERE id=?3",
            params![path_text, next_generation(generation)?, id],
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
    store.connection.execute("INSERT INTO projects(id,identity,path,label,roots,ordinal) VALUES(?1,?2,?3,?4,?5,COALESCE((SELECT MAX(ordinal)+1 FROM projects),0))",params![id,identity,path_text,label,"[\".specs\",\"specs\"]"])?;
    Ok(id)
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
        let added = app.add_project(path.to_str().unwrap(), "Project").unwrap();
        let observed = &added.catalog.projects[0];
        let cancellation = Cancellation::new();
        let mut scan = {
            let state = app.state().unwrap();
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
            let state = app.state().unwrap();
            assert!(matches!(
                catalog::publish_project_scan(&state.store, observed, &mut scan, &cancellation),
                Err(WorkbenchError::Unavailable(_))
            ));
        }
        let reopened = app.add_project(path.to_str().unwrap(), "Ignored").unwrap();
        assert_eq!(reopened.catalog.projects[0].roots, observed.roots);
        assert_eq!(reopened.catalog.projects[0].path, observed.path);
        assert_eq!(reopened.catalog.projects[0].id, observed.id);
        {
            let state = app.state().unwrap();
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

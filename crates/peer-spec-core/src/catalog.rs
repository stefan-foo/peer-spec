//! Catalog discovery and filtering. Only configured roots are enumerated; queries use cached values.
use crate::{cancellation::Cancellation, domain::*, files, storage::Store};
use rusqlite::{OptionalExtension, params};
use std::path::Path;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub(crate) fn folded(value: &str) -> String {
    value
        .case_fold()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect()
}
pub(crate) fn sort_specs(specs: &mut [SpecificationRow]) {
    specs.sort_by(|a, b| {
        folded(&a.title)
            .cmp(&folded(&b.title))
            .then(a.relative_path.cmp(&b.relative_path))
            .then(a.id.cmp(&b.id))
    });
}
pub(crate) fn filter(
    catalog: &CatalogSnapshot,
    query: &str,
    scope: SearchScope,
) -> CatalogSnapshot {
    let tokens: Vec<String> = query.split_whitespace().map(folded).collect();
    if tokens.is_empty() {
        return catalog.clone();
    }
    let matches = |value: &str| {
        let key = folded(value);
        tokens.iter().all(|token| key.contains(token))
    };
    let spec_matches = |s: &SpecificationRow| matches(&format!("{} {}", s.title, s.relative_path));
    let mut result = CatalogSnapshot::default();
    for project in &catalog.projects {
        let project_match = matches(&project.label);
        let mut row = project.clone();
        match scope {
            SearchScope::Projects => {
                if !project_match {
                    continue;
                }
            }
            SearchScope::All if project_match => {}
            _ => {
                row.specifications.retain(&spec_matches);
                if row.specifications.is_empty() {
                    continue;
                }
            }
        }
        result.projects.push(row);
    }
    if !matches!(scope, SearchScope::Projects) {
        result.standalone_specs = catalog
            .standalone_specs
            .iter()
            .filter(|s| spec_matches(s))
            .cloned()
            .collect()
    }
    result
}
pub(crate) fn validate_roots(roots: &[String]) -> Result<Vec<String>, WorkbenchError> {
    let mut normalized = Vec::new();
    for root in roots {
        let path = files::relative_path(root)?;
        let value = files::path_string(&path)?;
        if normalized.iter().any(|other: &String| {
            Path::new(&folded(&value)).starts_with(folded(other))
                || Path::new(&folded(other)).starts_with(folded(&value))
        }) {
            return Err(WorkbenchError::InvalidInput(format!(
                "Discovery roots overlap at {root}. Keep only one of the overlapping roots."
            )));
        }
        normalized.push(value);
    }
    Ok(normalized)
}
pub(crate) fn register_spec(
    store: &Store,
    path: &Path,
    folder_identity: &str,
    project_id: Option<&str>,
    relative: &str,
) -> Result<String, WorkbenchError> {
    let existing_id = store.spec_by_identity(folder_identity)?;
    let path_text = files::path_string(path)?;
    for ancestor in path.ancestors().skip(1) {
        let exists: bool = store.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM specifications WHERE path=?1 AND identity!=?2)",
            params![files::path_string(ancestor)?, folder_identity],
            |r| r.get(0),
        )?;
        if exists {
            return Err(WorkbenchError::Conflict("This folder is inside another registered specification. Open its existing root instead.".into()));
        }
    }
    let prefix = format!("{path_text}/");
    let upper = format!("{path_text}0");
    let descendant: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM specifications WHERE path>=?1 AND path<?2 AND identity!=?3)",
        params![prefix, upper, folder_identity],
        |r| r.get(0),
    )?;
    if descendant {
        return Err(WorkbenchError::Conflict(
            "This folder encloses another registered specification.".into(),
        ));
    }
    if let Some(id) = existing_id {
        store.connection.execute("UPDATE specifications SET path=?1,available=1,project_id=COALESCE(?2,project_id),relative_path=CASE WHEN ?2 IS NULL THEN relative_path ELSE ?3 END WHERE id=?4",params![files::path_string(path)?,project_id,relative,id])?;
        return Ok(id);
    }
    store.connection.execute(
        "UPDATE specifications SET available=0 WHERE path=?",
        [&path_text],
    )?;
    let count: i64 =
        store
            .connection
            .query_row("SELECT count(*) FROM specifications", [], |r| r.get(0))?;
    if count >= 10_000 {
        return Err(WorkbenchError::Limit(
            "The catalog already contains 10,000 specifications.".into(),
        ));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let title = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| {
        WorkbenchError::InvalidInput("Choose a named specification folder.".into())
    })?;
    store.connection.execute("INSERT INTO specifications(id,identity,project_id,path,title,relative_path,available) VALUES(?1,?2,?3,?4,?5,?6,1)",params![id,folder_identity,project_id,files::path_string(path)?,title,relative])?;
    Ok(id)
}
pub(crate) fn add_project(
    store: &Store,
    path: &str,
    label: &str,
) -> Result<String, WorkbenchError> {
    let (path, identity) = files::canonical_directory(Path::new(path))?;
    let path_text = files::path_string(&path)?;
    if let Some((id, recorded_path)) = store
        .connection
        .query_row(
            "SELECT id,path FROM projects WHERE identity=?",
            [&identity],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        if recorded_path != path_text {
            store.connection.execute(
                "UPDATE projects SET path=?1 WHERE id=?2",
                params![path_text, id],
            )?;
        }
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
    let label = label.trim();
    if label.is_empty() {
        return Err(WorkbenchError::InvalidInput(
            "Give the project a name.".into(),
        ));
    }
    let id = uuid::Uuid::new_v4().to_string();
    store.connection.execute("INSERT INTO projects(id,identity,path,label,roots,ordinal) VALUES(?1,?2,?3,?4,?5,COALESCE((SELECT MAX(ordinal)+1 FROM projects),0))",params![id,identity,path_text,label,"[\".specs\",\"specs\"]"])?;
    Ok(id)
}
/// A completed discovery pass that has not changed durable catalog state yet.
pub(crate) struct ProjectScan {
    warnings: Vec<String>,
    project_available: bool,
    roots: Vec<RootScan>,
}
impl ProjectScan {
    pub(crate) fn warnings(&self) -> &[String] {
        &self.warnings
    }
}
/// One configured root and the candidates observed beneath it.
struct RootScan {
    relative: std::path::PathBuf,
    complete: bool,
    unavailable: bool,
    specifications: Vec<ObservedSpecification>,
}
/// A descriptor-verified specification candidate awaiting durable registration.
struct ObservedSpecification {
    path: String,
    identity: String,
    relative: String,
}

/// Observes a project through held descriptors without changing SQLite state.
pub(crate) fn observe_project(
    project: &ProjectRow,
    expected: &str,
    cancellation: &Cancellation,
) -> Result<ProjectScan, WorkbenchError> {
    cancellation.check()?;
    let root = match files::open_root(Path::new(&project.path), Some(expected)) {
        Ok(root) => root,
        Err(error) => {
            return Ok(ProjectScan {
                warnings: vec![error.to_string()],
                project_available: false,
                roots: Vec::new(),
            });
        }
    };
    let mut warnings = Vec::new();
    let mut roots = Vec::new();
    for relative_root in &project.roots {
        cancellation.check()?;
        let path = files::relative_path(relative_root)?;
        let directory = match files::open_relative(&root, &path, true) {
            Ok(directory) => directory,
            Err(error) => {
                cancellation.check()?;
                warnings.push(format!("{relative_root}: {error}"));
                roots.push(RootScan {
                    relative: path,
                    complete: false,
                    unavailable: true,
                    specifications: Vec::new(),
                });
                continue;
            }
        };
        let mut specifications = Vec::new();
        let mut examined = 0;
        let mut complete = true;
        let names = match files::names_with_cancellation(&directory, cancellation) {
            Ok(names) => names,
            Err(error) => {
                warnings.push(format!("{relative_root}: {error}"));
                roots.push(RootScan {
                    relative: path,
                    complete: false,
                    unavailable: false,
                    specifications,
                });
                continue;
            }
        };
        for name in names {
            cancellation.check()?;
            examined += 1;
            if examined > 10_000 {
                warnings.push(format!(
                    "{relative_root}: discovery reached 10,000 entries."
                ));
                complete = false;
                break;
            }
            if files::skipped(&name) {
                continue;
            }
            let child = match files::open_child(&directory, &name, true) {
                Ok(child) => child,
                Err(error)
                    if matches!(
                        error.raw_os_error(),
                        Some(libc::ENOTDIR) | Some(libc::ELOOP)
                    ) =>
                {
                    continue;
                }
                Err(error) => {
                    warnings.push(format!("{relative_root}/{name}: {error}"));
                    complete = false;
                    continue;
                }
            };
            match files::contains_markdown_with_cancellation(&child, 0, &mut examined, cancellation)
            {
                Ok(false) => continue,
                Err(error) => {
                    cancellation.check()?;
                    warnings.push(format!("{relative_root}/{name}: {error}"));
                    complete = false;
                    continue;
                }
                Ok(true) => {}
            }
            let relative = path.join(&name);
            let identity = files::identity(&child.metadata()?);
            // Reopen from the held project descriptor before publishing an observed identity.
            let current = files::open_relative(&root, &relative, true)?;
            if files::identity(&current.metadata()?) != identity {
                warnings.push(format!("{relative_root}/{name}: changed during discovery."));
                complete = false;
                continue;
            }
            specifications.push(ObservedSpecification {
                path: files::path_string(&Path::new(&project.path).join(&relative))?,
                identity,
                relative: files::path_string(&relative)?,
            });
        }
        roots.push(RootScan {
            relative: path,
            complete,
            unavailable: false,
            specifications,
        });
    }
    Ok(ProjectScan {
        warnings,
        project_available: true,
        roots,
    })
}

/// Publishes one still-current observation after the caller has reacquired the serialized writer.
pub(crate) fn publish_project_scan(
    store: &Store,
    project: &ProjectRow,
    scan: &mut ProjectScan,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    cancellation.check()?;
    let transaction = store.connection.unchecked_transaction()?;
    if !scan.project_available {
        let expected = store.project_identity(&project.id)?;
        if files::open_root(Path::new(&project.path), Some(&expected)).is_ok() {
            return Err(WorkbenchError::Conflict(
                "The project became available during discovery. Refresh again.".into(),
            ));
        }
        store.connection.execute(
            "UPDATE specifications SET available=0 WHERE project_id=?",
            [&project.id],
        )?;
        cancellation.check()?;
        transaction.commit()?;
        return Ok(());
    }
    let expected = store.project_identity(&project.id)?;
    let project_root = files::open_root(Path::new(&project.path), Some(&expected))?;
    let (warnings, roots) = (&mut scan.warnings, &mut scan.roots);
    for root in roots {
        cancellation.check()?;
        if root.unavailable {
            for prior in &project.specifications {
                cancellation.check()?;
                if Path::new(&prior.relative_path).parent() == Some(root.relative.as_path()) {
                    store.connection.execute(
                        "UPDATE specifications SET available=0 WHERE id=?",
                        [&prior.id],
                    )?;
                }
            }
            continue;
        }
        let mut observed = Vec::new();
        for candidate in &root.specifications {
            cancellation.check()?;
            let current =
                match files::open_relative(&project_root, Path::new(&candidate.relative), true) {
                    Ok(current) => current,
                    Err(error) => {
                        warnings.push(format!(
                            "{}: changed during discovery ({error}).",
                            candidate.relative
                        ));
                        root.complete = false;
                        continue;
                    }
                };
            if files::identity(&current.metadata()?) != candidate.identity {
                warnings.push(format!("{}: changed during discovery.", candidate.relative));
                root.complete = false;
                continue;
            }
            match register_spec(
                store,
                Path::new(&candidate.path),
                &candidate.identity,
                Some(&project.id),
                &candidate.relative,
            ) {
                Ok(id) => observed.push(id),
                Err(error) => {
                    warnings.push(error.to_string());
                    root.complete = false;
                }
            }
        }
        if root.complete {
            for prior in &project.specifications {
                cancellation.check()?;
                if Path::new(&prior.relative_path).parent() == Some(root.relative.as_path())
                    && !observed.contains(&prior.id)
                {
                    store.connection.execute(
                        "UPDATE specifications SET available=0 WHERE id=?",
                        [&prior.id],
                    )?;
                }
            }
        }
    }
    cancellation.check()?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reappearing_project_cannot_publish_an_obsolete_unavailable_scan() {
        let directory =
            std::env::temp_dir().join(format!("peer-spec-scan-race-{}", uuid::Uuid::new_v4()));
        let project_path = directory.join("project");
        std::fs::create_dir_all(project_path.join("specs/Retained")).unwrap();
        std::fs::write(
            project_path.join("specs/Retained/README.md"),
            "# Retained\n",
        )
        .unwrap();
        let store = Store::open(&directory.join("data")).unwrap();
        let id = add_project(&store, project_path.to_str().unwrap(), "Project").unwrap();
        let expected = store.project_identity(&id).unwrap();
        let project = store.catalog().unwrap().projects.remove(0);
        let cancellation = Cancellation::new();
        let mut initial = observe_project(&project, &expected, &cancellation).unwrap();
        publish_project_scan(&store, &project, &mut initial, &cancellation).unwrap();
        let project = store.catalog().unwrap().projects.remove(0);
        std::fs::rename(&project_path, directory.join("moved")).unwrap();
        let mut unavailable = observe_project(&project, &expected, &cancellation).unwrap();
        std::fs::rename(directory.join("moved"), &project_path).unwrap();
        assert!(matches!(
            publish_project_scan(&store, &project, &mut unavailable, &cancellation),
            Err(WorkbenchError::Conflict(_))
        ));
        let retained = &store.catalog().unwrap().projects[0].specifications[0];
        assert_eq!(retained.id, project.specifications[0].id);
        assert!(retained.available);
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

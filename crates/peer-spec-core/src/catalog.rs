//! Catalog discovery and filtering. Only configured roots are enumerated; queries use cached values.
use crate::platform::OpenRefusal;
use crate::{cancellation::Cancellation, domain::*, files, storage::Store};
use rusqlite::params;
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
pub(crate) fn filter(catalog: &CatalogSnapshot, query: &str) -> CatalogSnapshot {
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
        let mut row = project.clone();
        if !matches(&project.label) {
            row.specifications.retain(&spec_matches);
            if row.specifications.is_empty() {
                continue;
            }
        }
        result.projects.push(row);
    }
    result.standalone_specs = catalog
        .standalone_specs
        .iter()
        .filter(|s| spec_matches(s))
        .cloned()
        .collect();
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
    let title = path.file_name().and_then(|v| v.to_str()).ok_or_else(|| {
        WorkbenchError::InvalidInput("Choose a named specification folder.".into())
    })?;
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
        store.connection.execute("UPDATE specifications SET path=?1,title=CASE WHEN title_is_manual=1 THEN title ELSE ?5 END,available=1,project_id=COALESCE(?2,project_id),relative_path=CASE WHEN ?2 IS NULL THEN relative_path ELSE ?3 END WHERE id=?4",params![files::path_string(path)?,project_id,relative,id,title])?;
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
    store.connection.execute("INSERT INTO specifications(id,identity,project_id,path,title,relative_path,available) VALUES(?1,?2,?3,?4,?5,?6,1)",params![id,folder_identity,project_id,files::path_string(path)?,title,relative])?;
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
    modified_at: i64,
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
                warnings: if matches!(error, WorkbenchError::NotFound(_)) {
                    Vec::new()
                } else {
                    vec![error.to_string()]
                },
                project_available: false,
                roots: Vec::new(),
            });
        }
    };
    #[cfg(test)]
    DURING_OBSERVATION.with(|hook| {
        if let Some(hook) = hook.borrow_mut().take() {
            hook();
        }
    });
    let mut warnings = Vec::new();
    let mut roots = Vec::new();
    for relative_root in &project.roots {
        cancellation.check()?;
        let path = files::relative_path(relative_root)?;
        let directory = match files::open_relative(&root, &path, true) {
            Ok(directory) => directory,
            Err(error) => {
                cancellation.check()?;
                if !matches!(error, WorkbenchError::NotFound(_)) {
                    warnings.push(format!("{relative_root}: {error}"));
                }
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
                        crate::platform::open_refusal(&error),
                        Some(
                            OpenRefusal::Link | OpenRefusal::NotFound | OpenRefusal::NotADirectory
                        )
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
            let metadata = match files::inspect_candidate_with_cancellation(
                &child,
                0,
                &mut examined,
                cancellation,
            ) {
                Ok(metadata) if !metadata.has_markdown => continue,
                Err(error) => {
                    cancellation.check()?;
                    warnings.push(format!("{relative_root}/{name}: {error}"));
                    complete = false;
                    continue;
                }
                Ok(metadata) => metadata,
            };
            let relative = path.join(&name);
            let identity = files::identity(&child)?;
            // Reopen from the held project descriptor before publishing an observed identity.
            let current = match files::open_relative(&root, &relative, true) {
                Ok(current) => current,
                Err(WorkbenchError::NotFound(_)) => continue,
                Err(error) => {
                    warnings.push(format!("{relative_root}/{name}: {error}"));
                    complete = false;
                    continue;
                }
            };
            if files::identity(&current)? != identity {
                complete = false;
                continue;
            }
            specifications.push(ObservedSpecification {
                path: files::path_string(&Path::new(&project.path).join(&relative))?,
                identity,
                relative: files::path_string(&relative)?,
                modified_at: metadata.modified_at,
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

// Runs once on the observing thread while a project walk is in progress (tests only).
#[cfg(test)]
thread_local! {
    pub(crate) static DURING_OBSERVATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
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
    crate::projects::require_generation(store, &project.id, project.catalog_generation)?;
    if !scan.project_available {
        let expected = store.project_identity(&project.id)?;
        if files::open_root(Path::new(&project.path), Some(&expected)).is_ok() {
            scan.warnings.clear();
            return Ok(());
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
    let project_root = match files::open_root(Path::new(&project.path), Some(&expected)) {
        Ok(root) => root,
        Err(WorkbenchError::NotFound(_)) => {
            transaction.execute(
                "UPDATE specifications SET available=0 WHERE project_id=?",
                [&project.id],
            )?;
            cancellation.check()?;
            transaction.commit()?;
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    let (warnings, roots) = (&mut scan.warnings, &mut scan.roots);
    for root in roots {
        cancellation.check()?;
        if root.unavailable {
            // An absent root may have returned while discovery was outside the writer.
            // Keep the last published rows until the next event refresh observes its contents.
            if files::open_relative(&project_root, &root.relative, true).is_ok() {
                continue;
            }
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
                    Err(WorkbenchError::NotFound(_)) => continue,
                    Err(error) => {
                        warnings.push(format!(
                            "{}: changed during discovery ({error}).",
                            candidate.relative
                        ));
                        root.complete = false;
                        continue;
                    }
                };
            if files::identity(&current)? != candidate.identity {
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
                Ok(id) => {
                    store.connection.execute(
                        "UPDATE specifications SET modified_at=?1 WHERE id=?2",
                        params![candidate.modified_at, id],
                    )?;
                    observed.push(id);
                }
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
        let store = Store::open(
            crate::storage::DataDirectory::acquire(&directory.join("data"), "test").unwrap(),
        )
        .unwrap();
        let (canonical, identity) = files::canonical_directory(&project_path).unwrap();
        let id =
            crate::projects::register_project(&store, &canonical, &identity, "Project").unwrap();
        let expected = store.project_identity(&id).unwrap();
        let project = store.catalog().unwrap().projects.remove(0);
        let cancellation = Cancellation::new();
        let mut initial = observe_project(&project, &expected, &cancellation).unwrap();
        publish_project_scan(&store, &project, &mut initial, &cancellation).unwrap();
        let project = store.catalog().unwrap().projects.remove(0);
        std::fs::rename(&project_path, directory.join("moved")).unwrap();
        let mut unavailable = observe_project(&project, &expected, &cancellation).unwrap();
        std::fs::rename(directory.join("moved"), &project_path).unwrap();
        publish_project_scan(&store, &project, &mut unavailable, &cancellation).unwrap();
        let retained = &store.catalog().unwrap().projects[0].specifications[0];
        assert_eq!(retained.id, project.specifications[0].id);
        assert!(retained.available);

        // A candidate can vanish after observation but before the publication transaction.
        let mut disappearing = observe_project(&project, &expected, &cancellation).unwrap();
        std::fs::remove_dir_all(project_path.join("specs/Retained")).unwrap();
        publish_project_scan(&store, &project, &mut disappearing, &cancellation).unwrap();
        assert!(disappearing.warnings().is_empty());
        assert!(!store.catalog().unwrap().projects[0].specifications[0].available);

        // A configured path that is a file is an actual configuration error, not an absent root.
        std::fs::remove_dir(project_path.join("specs")).unwrap();
        std::fs::write(project_path.join("specs"), "not a directory").unwrap();
        let invalid = observe_project(&project, &expected, &cancellation).unwrap();
        assert!(!invalid.warnings().is_empty());
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }
}

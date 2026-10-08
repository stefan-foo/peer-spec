//! Catalog discovery and filtering. Only configured roots are enumerated; queries use cached values.
use crate::platform::OpenRefusal;
use crate::spec_path::SpecPath;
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
/// Sets `cloud_synced` on every project and standalone specification of a catalog about to be
/// published (SPEC-008 D26, DR-24), by the data directory's cloud-location rule. A row whose
/// folder is unchanged since `previous` keeps its earlier value, so a publish checks only new or
/// moved folders; specifications inside a project take the project's value. Reads attributes of
/// the folder and its ancestors only. A failed check leaves `None` and is logged without the path.
pub(crate) fn attach_cloud_sync(catalog: &mut CatalogSnapshot, previous: Option<&CatalogSnapshot>) {
    attach_cloud_sync_with(
        catalog,
        previous,
        crate::storage::data_directory::is_cloud_synced_folder,
    );
}

fn attach_cloud_sync_with(
    catalog: &mut CatalogSnapshot,
    previous: Option<&CatalogSnapshot>,
    mut check: impl FnMut(&Path) -> std::io::Result<bool>,
) {
    let mut synced = |path: &str, earlier: Option<bool>| {
        if earlier.is_some() {
            return earlier;
        }
        match check(Path::new(path)) {
            Ok(synced) => Some(synced),
            Err(error) => {
                crate::diagnostics_log::warning(
                    "catalog.cloud_sync",
                    format_args!("a folder's cloud-sync check failed ({:?}).", error.kind()),
                );
                None
            }
        }
    };
    for project in &mut catalog.projects {
        let earlier = earlier_cloud_sync(
            previous.iter().flat_map(|previous| {
                previous
                    .projects
                    .iter()
                    .map(|row| (row.id.as_str(), row.path.as_str(), row.cloud_synced))
            }),
            &project.id,
            &project.path,
        );
        project.cloud_synced = synced(&project.path, earlier);
        for specification in &mut project.specifications {
            specification.cloud_synced = project.cloud_synced;
        }
    }
    for specification in &mut catalog.standalone_specs {
        let earlier = earlier_cloud_sync(
            previous.iter().flat_map(|previous| {
                previous
                    .standalone_specs
                    .iter()
                    .map(|row| (row.id.as_str(), row.path.as_str(), row.cloud_synced))
            }),
            &specification.id,
            &specification.path,
        );
        specification.cloud_synced = synced(&specification.path, earlier);
    }
}

/// The earlier `cloud_synced` of the row with `id` among `prior` rows (`id`, `path`,
/// `cloud_synced`), provided its folder is still `path`. `None` means "check again": the row is
/// new, moved, or its earlier check failed.
fn earlier_cloud_sync<'a>(
    mut prior: impl Iterator<Item = (&'a str, &'a str, Option<bool>)>,
    id: &str,
    path: &str,
) -> Option<bool> {
    prior
        .find(|(prior_id, _, _)| *prior_id == id)
        .filter(|(_, prior_path, _)| *prior_path == path)
        .and_then(|(_, _, synced)| synced)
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
/// Parses configured discovery roots into canonical specification paths. Overlap is decided
/// name by name on case- and accent-folded names, stricter than any volume's own comparison, so a
/// root can never enclose another on any filesystem.
pub(crate) fn validate_roots(roots: &[String]) -> Result<Vec<String>, WorkbenchError> {
    let mut normalized: Vec<(SpecPath, SpecPath)> = Vec::new();
    for root in roots {
        let path = SpecPath::parse(root)?;
        // Folding never introduces a separator, so the folded text is a specification path too.
        let key = SpecPath::parse(&folded(path.as_str()))?;
        if normalized
            .iter()
            .any(|(_, other)| key.starts_with(other) || other.starts_with(&key))
        {
            return Err(WorkbenchError::InvalidInput(format!(
                "Discovery roots overlap at {root}. Keep only one of the overlapping roots."
            )));
        }
        normalized.push((path, key));
    }
    Ok(normalized
        .into_iter()
        .map(|(path, _)| path.into_string())
        .collect())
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
    // Descendants are decided by path components, so the platform's separator never matters;
    // the text prefix only narrows the candidates.
    let mut candidates = store.connection.prepare(
        "SELECT path FROM specifications WHERE path>?1 AND substr(path,1,length(?1))=?1 AND identity!=?2",
    )?;
    let mut descendant = false;
    for other in candidates.query_map(params![path_text, folder_identity], |r| {
        r.get::<_, String>(0)
    })? {
        if Path::new(&other?).starts_with(path) {
            descendant = true;
            break;
        }
    }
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
    relative: SpecPath,
    complete: bool,
    unavailable: bool,
    specifications: Vec<ObservedSpecification>,
}
/// A descriptor-verified specification candidate awaiting durable registration.
struct ObservedSpecification {
    path: String,
    identity: String,
    relative: SpecPath,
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
        let path = SpecPath::parse(relative_root)?;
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
        let names = match files::listing_with_cancellation(&directory, cancellation) {
            Ok(listing) => {
                complete &= !listing
                    .warnings
                    .iter()
                    .any(|warning| matches!(warning, files::EntryWarning::CaseCollision(_)));
                examined += listing.warnings.len();
                for warning in &listing.warnings {
                    warnings.push(warning.message(Some(relative_root)));
                }
                listing.names
            }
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
            warnings.extend(
                metadata
                    .warnings
                    .iter()
                    .map(|warning| format!("{relative_root}/{name}/{warning}")),
            );
            let relative = match path.join(&name) {
                Ok(relative) => relative,
                Err(error) => {
                    warnings.push(format!("{relative_root}/{name}: {error}"));
                    complete = false;
                    continue;
                }
            };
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
                path: files::path_string(&files::os_path(Path::new(&project.path), &relative))?,
                identity,
                relative,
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

/// Whether a registered specification's stored project-relative path names a folder directly in
/// `root`, compared name by name. A stored value that is not a specification path (a standalone
/// specification's empty path) is in no root.
pub(crate) fn directly_under(relative_path: &str, root: &SpecPath) -> bool {
    SpecPath::parse(relative_path).is_ok_and(|path| path.parent().as_ref() == Some(root))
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
                if directly_under(&prior.relative_path, &root.relative) {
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
            let current = match files::open_relative(&project_root, &candidate.relative, true) {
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
                candidate.relative.as_str(),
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
                if directly_under(&prior.relative_path, &root.relative)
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

    fn specification(id: &str, path: &str, project_id: Option<&str>) -> SpecificationRow {
        SpecificationRow {
            id: id.into(),
            project_id: project_id.map(Into::into),
            title: id.into(),
            path: path.into(),
            relative_path: String::new(),
            available: true,
            modified_at: None,
            last_activity_at: None,
            cloud_synced: None,
        }
    }

    fn cloud_catalog(project_path: &str) -> CatalogSnapshot {
        CatalogSnapshot {
            projects: vec![ProjectRow {
                id: "project".into(),
                label: "Project".into(),
                path: project_path.into(),
                roots: Vec::new(),
                specifications: vec![specification(
                    "inner",
                    &format!("{project_path}/inner"),
                    Some("project"),
                )],
                warnings: Vec::new(),
                catalog_generation: 1,
                trust: ProjectTrust::Trusted,
                cloud_synced: None,
            }],
            standalone_specs: vec![specification("alone", "/local/alone", None)],
        }
    }

    /// DR-24: each published folder is checked once by the cloud-location rule; unchanged
    /// folders keep their value, a moved folder and a failed check are checked again.
    #[test]
    fn cloud_sync_is_checked_for_new_or_moved_folders_and_inherited_by_project_specifications() {
        let mut checked = Vec::new();
        let mut first = cloud_catalog("/cloud/project");
        attach_cloud_sync_with(&mut first, None, |path| {
            checked.push(path.to_owned());
            Ok(path.starts_with("/cloud"))
        });
        assert_eq!(checked.len(), 2);
        assert_eq!(first.projects[0].cloud_synced, Some(true));
        assert_eq!(first.projects[0].specifications[0].cloud_synced, Some(true));
        assert_eq!(first.standalone_specs[0].cloud_synced, Some(false));

        let mut unchanged = cloud_catalog("/cloud/project");
        attach_cloud_sync_with(&mut unchanged, Some(&first), |_| {
            panic!("unchanged folders are not checked again")
        });
        assert_eq!(unchanged.projects[0].cloud_synced, Some(true));
        assert_eq!(unchanged.standalone_specs[0].cloud_synced, Some(false));

        let mut moved = cloud_catalog("/local/project");
        let mut failed = Vec::new();
        attach_cloud_sync_with(&mut moved, Some(&unchanged), |path| {
            failed.push(path.to_owned());
            Err(std::io::Error::other("attributes unreadable"))
        });
        assert_eq!(failed, [std::path::PathBuf::from("/local/project")]);
        assert_eq!(moved.projects[0].cloud_synced, None);
        assert_eq!(moved.projects[0].specifications[0].cloud_synced, None);
        let mut retried = cloud_catalog("/local/project");
        attach_cloud_sync_with(&mut retried, Some(&moved), |path| {
            Ok(path.starts_with("/cloud"))
        });
        assert_eq!(retried.projects[0].cloud_synced, Some(false));
    }

    #[test]
    fn discovery_root_name_warnings_leave_other_candidates_available_and_collisions_incomplete() {
        let directory =
            std::env::temp_dir().join(format!("peer-spec-names-{}", uuid::Uuid::new_v4()));
        let project_path = directory.join("project");
        let specs = project_path.join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        if let Err(error) = crate::platform::fixtures::make_case_sensitive(&specs) {
            if crate::platform::HOST_OS != crate::platform::HostOs::Windows
                && error.kind() == std::io::ErrorKind::Unsupported
            {
                std::fs::remove_dir_all(&directory).unwrap();
                eprintln!("case-collision fixture unavailable: {error}");
                return;
            }
            panic!("enable directory case sensitivity: {error}");
        }
        for name in ["COLLISION", "Collision", "Readable"] {
            std::fs::create_dir(specs.join(name)).unwrap();
            std::fs::write(specs.join(name).join("README.md"), "# Specification\n").unwrap();
        }
        let non_unicode = crate::platform::fixtures::create_non_unicode_file(&specs, "metadata");
        let store = Store::open(
            crate::storage::DataDirectory::acquire(&directory.join("data"), "test").unwrap(),
        )
        .unwrap();
        let (canonical, identity) = files::canonical_directory(&project_path).unwrap();
        let id = crate::projects::register_project(
            &store,
            &canonical,
            &identity,
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
        let project = store.catalog().unwrap().projects.remove(0);
        let mut scan = observe_project(&project, &identity, &Cancellation::new()).unwrap();
        let root = scan
            .roots
            .iter()
            .find(|root| root.relative.as_str() == "specs")
            .unwrap();
        assert!(!root.complete);
        assert!(!root.unavailable);
        assert_eq!(root.specifications.len(), 1);
        assert_eq!(scan.warnings().len(), 2 + usize::from(non_unicode));
        for name in ["COLLISION", "Collision"] {
            assert!(
                scan.warnings()
                    .iter()
                    .any(|warning| warning.starts_with(&format!("specs/{name}: ")))
            );
        }
        publish_project_scan(&store, &project, &mut scan, &Cancellation::new()).unwrap();
        let specifications = store.catalog().unwrap().projects.remove(0).specifications;
        assert_eq!(specifications.len(), 1);
        assert!(specifications[0].path.ends_with("Readable"));
        assert!(specifications[0].available);
        assert_eq!(store.project_identity(&id).unwrap(), identity);
        drop(store);
        std::fs::remove_dir_all(directory).unwrap();
    }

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
        let id = crate::projects::register_project(
            &store,
            &canonical,
            &identity,
            "Project",
            crate::ProjectTrust::Trusted,
        )
        .unwrap();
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

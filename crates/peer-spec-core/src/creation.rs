//! Explicit exclusive creation, guarded by the displayed parent-state plan and a durable journal.
//! Folder inspection, staging and publication run without the writer; each journal step is one
//! short writer section, and the pending journal row fences the project in between.
use crate::{CoreState, catalog, domain::*, files, storage::Store};
use rusqlite::params;
use std::ffi::CString;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

/// Immutable preview inputs. An existing parent must retain identity; an absent one must stay absent.
#[derive(Clone)]
pub(crate) struct PreparedCreation {
    pub plan: CreationPlan,
    pub project_id: String,
    pub root: String,
    pub folder: String,
    pub parents: Vec<(String, Option<String>)>,
}

/// Inspects the destination's parents through the project root with identity `expected`.
/// File-system work only; the caller holds no lock.
pub(crate) fn preview(
    project: &ProjectRow,
    expected: &str,
    root: &str,
    folder: &str,
) -> Result<PreparedCreation, WorkbenchError> {
    if !project.roots.iter().any(|r| r == root) {
        return Err(WorkbenchError::InvalidInput(
            "Choose a configured discovery folder.".into(),
        ));
    }
    let folder_path = files::relative_path(folder)?;
    if folder_path.components().count() != 1 || files::skipped(folder) {
        return Err(WorkbenchError::InvalidInput(
            "Use one new folder name, without path separators or reserved names.".into(),
        ));
    }
    let root_path = files::relative_path(root)?;
    let mut current = files::open_root(Path::new(&project.path), Some(expected))?;
    let mut parents = Vec::new();
    let mut relative = PathBuf::new();
    let mut missing = false;
    for component in root_path.components() {
        let name = component.as_os_str().to_str().ok_or_else(|| {
            WorkbenchError::InvalidEncoding("A folder name is not Unicode.".into())
        })?;
        relative.push(name);
        if missing {
            parents.push((files::path_string(&relative)?, None));
            continue;
        }
        match files::open_child(&current, name, true) {
            Ok(child) => {
                parents.push((
                    files::path_string(&relative)?,
                    Some(files::identity(&child)?),
                ));
                current = child
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing = true;
                parents.push((files::path_string(&relative)?, None))
            }
            Err(error) => return Err(error.into()),
        }
    }
    if !missing {
        match files::open_child(&current, folder, false) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(WorkbenchError::Conflict(
                    "The destination already exists or is a link. Choose a new folder name.".into(),
                ));
            }
        }
    }
    let destination = Path::new(&project.path).join(&root_path).join(folder);
    let parents_to_create = parents
        .iter()
        .filter(|(_, identity)| identity.is_none())
        .map(|(path, _)| files::path_string(&Path::new(&project.path).join(path)))
        .collect::<Result<_, _>>()?;
    Ok(PreparedCreation {
        plan: CreationPlan {
            plan_id: uuid::Uuid::new_v4().to_string(),
            destination: files::path_string(&destination)?,
            parents_to_create,
        },
        project_id: project.id.clone(),
        root: root.into(),
        folder: folder.into(),
        parents,
    })
}
fn mkdir(parent: &File, name: &str) -> Result<(), WorkbenchError> {
    let name = CString::new(name)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid folder name.".into()))?;
    // SAFETY: the held parent descriptor anchors this single child; mkdirat fails on any collision.
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o755) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    parent.sync_all()?;
    Ok(())
}
/// Creates the previewed folder. The journal row is inserted in a short writer section that
/// rechecks pending creations and running checkouts; folders and files are then created without
/// the writer, each journal update is its own short section, and the final registration commits
/// with the catalog publication. The step order is unchanged from the single-lock version.
pub(crate) fn create(
    core: &CoreState,
    project: &ProjectRow,
    prepared: &PreparedCreation,
    title: &str,
) -> Result<String, WorkbenchError> {
    let title = title.trim();
    if title.is_empty() || title.contains(['\n', '\r']) || title.len() > 1024 {
        return Err(WorkbenchError::InvalidInput(
            "Enter a single-line title of at most 1,024 bytes.".into(),
        ));
    }
    require_no_pending(&core.writer()?.store, &project.id)?;
    let expected = crate::storage::project_identity(&*core.reads()?, &project.id)?;
    let fresh = preview(project, &expected, &prepared.root, &prepared.folder)?;
    if fresh.parents != prepared.parents || fresh.plan.destination != prepared.plan.destination {
        return Err(WorkbenchError::Conflict("The destination or its parent folders changed after preview. Review a fresh creation plan.".into()));
    }
    let mut parent = files::open_root(Path::new(&project.path), Some(&expected))?;
    let operation = uuid::Uuid::new_v4().to_string();
    let stage_name = format!(".peer-spec-create-{operation}");
    let root_path = Path::new(&project.path).join(&prepared.root);
    let stage_path = root_path.join(&stage_name);
    let readme_bytes = initial_readme(title);
    {
        let state = core.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        // The project must still be open with the configuration this command started from.
        crate::projects::require_generation(&state.store, &project.id, project.catalog_generation)?;
        require_no_pending(&state.store, &project.id)?;
        if state.store.project_identity(&project.id)? != expected {
            return Err(WorkbenchError::Conflict(
                "The project folder changed after preview. Review a fresh creation plan.".into(),
            ));
        }
        state
            .checkouts
            .require_unreserved(Path::new(&project.path))?;
        transaction.execute("INSERT INTO creation_operations(id,project_id,target,stage,state,parents,title,readme_digest) VALUES(?1,?2,?3,?4,'preparing',?5,?6,?7)",params![operation,project.id,prepared.plan.destination,files::path_string(&stage_path)?,serde_json::to_string(&prepared.parents)?,title,files::digest(&readme_bytes)])?;
        transaction.commit()?;
    }
    let mut recorded = Vec::new();
    for (relative, expected_identity) in &prepared.parents {
        let name = Path::new(relative)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| WorkbenchError::InvalidInput("Invalid parent path.".into()))?;
        if expected_identity.is_none() {
            mkdir(&parent, name)?
        }
        let child = files::open_child(&parent, name, true)?;
        let actual = files::identity(&child)?;
        if expected_identity
            .as_ref()
            .is_some_and(|expected| expected != &actual)
        {
            return Err(WorkbenchError::RecoveryRequired(
                "A parent changed during creation; the journal is retained.".into(),
            ));
        }
        recorded.push((relative.clone(), actual, expected_identity.is_none()));
        core.writer()?.store.connection.execute(
            "UPDATE creation_operations SET parents=? WHERE id=?",
            params![serde_json::to_string(&recorded)?, operation],
        )?;
        parent = child;
    }
    verify_parents(project, &expected, &recorded)?;
    mkdir(&parent, &stage_name)?;
    let stage = files::open_child(&parent, &stage_name, true)?;
    let stage_identity = files::identity(&stage)?;
    let readme = CString::new("README.md")
        .map_err(|_| WorkbenchError::InvalidInput("Invalid initial document name.".into()))?;
    // SAFETY: openat exclusively creates a fixed ordinary filename in the owned staging directory.
    let fd = unsafe {
        libc::openat(
            stage.as_raw_fd(),
            readme.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o644,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    use std::os::fd::FromRawFd;
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(&readme_bytes)?;
    file.sync_all()?;
    stage.sync_all()?;
    core.writer()?.store.connection.execute(
        "UPDATE creation_operations SET stage_identity=?,state='ready' WHERE id=?",
        params![stage_identity, operation],
    )?;
    let from = CString::new(stage_name)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid stage name.".into()))?;
    let to = CString::new(prepared.folder.as_str())
        .map_err(|_| WorkbenchError::InvalidInput("Invalid destination.".into()))?;
    verify_parents(project, &expected, &recorded)?;
    #[cfg(target_os = "macos")]
    // SAFETY: both single-component names use the verified parent; publication refuses replacement.
    let result = unsafe {
        libc::renameatx_np(
            parent.as_raw_fd(),
            from.as_ptr(),
            parent.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(not(target_os = "macos"))]
    let result = {
        let _ = (&from, &to);
        return Err(WorkbenchError::InvalidInput(
            "Exclusive directory publication needs this platform's verified implementation.".into(),
        ));
    };
    if result != 0 {
        return Err(WorkbenchError::RecoveryRequired(format!(
            "The exclusive destination move failed: {}. The staged files and journal are retained.",
            std::io::Error::last_os_error()
        )));
    }
    parent.sync_all()?;
    let destination = files::open_child(&parent, &prepared.folder, true)?;
    if files::identity(&destination)? != stage_identity {
        return Err(WorkbenchError::RecoveryRequired(
            "The new folder changed before registration.".into(),
        ));
    }
    verify_parents(project, &expected, &recorded)?;
    let mut state = core.writer()?;
    let id = register_created(
        &state.store,
        project,
        &operation,
        Path::new(&prepared.plan.destination),
        &stage_identity,
        title,
    )?;
    state.publish_catalog()?;
    Ok(id)
}

fn initial_readme(title: &str) -> Vec<u8> {
    let escaped: String = title
        .chars()
        .flat_map(|c| {
            if "\\`*_{}[]<>()#+-.!|".contains(c) {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect();
    format!("# {escaped}\n").into_bytes()
}

/// Reopens every recorded parent through the project root with identity `expected`.
fn verify_parents(
    project: &ProjectRow,
    expected: &str,
    parents: &[(String, String, bool)],
) -> Result<(), WorkbenchError> {
    let root = files::open_root(Path::new(&project.path), Some(expected))?;
    for (relative, expected, _) in parents {
        let current = files::open_relative(&root, Path::new(relative), true)?;
        let expected = files::identity::RecordedIdentity::require_stable(expected)?.to_string();
        if files::identity(&current)? != expected {
            return Err(WorkbenchError::RecoveryRequired("A creation parent moved or changed; the recorded files are retained for inspection.".into()));
        }
    }
    Ok(())
}

fn register_created(
    store: &Store,
    project: &ProjectRow,
    operation: &str,
    path: &Path,
    identity: &str,
    title: &str,
) -> Result<String, WorkbenchError> {
    let relative = path.strip_prefix(&project.path).map_err(|_| {
        WorkbenchError::RecoveryRequired("The recorded creation is outside its project.".into())
    })?;
    // No filesystem work occurs here: catalog registration and journal completion commit together.
    let transaction = store.connection.unchecked_transaction()?;
    let id = catalog::register_spec(
        store,
        path,
        identity,
        Some(&project.id),
        &files::path_string(relative)?,
    )?;
    store.connection.execute(
        "UPDATE specifications SET title=?1,title_is_manual=1 WHERE id=?2",
        params![title, id],
    )?;
    store.connection.execute(
        "UPDATE creation_operations SET state='complete' WHERE id=?",
        [operation],
    )?;
    transaction.commit()?;
    Ok(id)
}

/// Unfinished creation journals retain source ownership until inspected or recovered.
pub(crate) fn require_no_pending(store: &Store, project_id: &str) -> Result<(), WorkbenchError> {
    let pending: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM creation_operations WHERE project_id=? AND state!='complete')",
        [project_id],
        |r| r.get(0),
    )?;
    if pending {
        return Err(WorkbenchError::RecoveryRequired("A previous creation in this project needs inspection. Its journal and files are retained. Reopen Peer Spec to retry recovery.".into()));
    }
    Ok(())
}

/// Every stage ancestor must retain its own recorded owner; absent journal entries grant no authority.
pub(crate) fn require_parent_chain(
    parents: &[(String, String, bool)],
    stage_parent: &Path,
) -> Result<(), WorkbenchError> {
    files::relative_path(&files::path_string(stage_parent)?)?;
    let mut expected: Vec<_> = stage_parent
        .ancestors()
        .take_while(|path| !path.as_os_str().is_empty())
        .collect();
    expected.reverse();
    if !parents
        .iter()
        .map(|parent| Path::new(&parent.0))
        .eq(expected)
    {
        return Err(WorkbenchError::RecoveryRequired(
            "The creation journal does not identify every parent of its destination. Its recorded evidence and current files are retained.".into(),
        ));
    }
    Ok(())
}

/// Only finish database registration for an unchanged, already published creation on restart.
/// Unfinished stages and any third state retain their journals without automatic source writes.
pub(crate) fn recover(store: &Store, project: &ProjectRow) -> Result<(), WorkbenchError> {
    let mut query = store.connection.prepare("SELECT id,target,stage,stage_identity,state,parents,title,readme_digest FROM creation_operations WHERE project_id=? AND state!='complete'")?;
    let rows = query
        .query_map([&project.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(query);
    for (operation, target, stage_path, identity, state, parents, title, digest) in rows {
        let (Some(identity), Some(title), Some(digest)) = (identity, title, digest) else {
            return Err(WorkbenchError::RecoveryRequired("The interrupted creation lacks complete byte/identity evidence. Its files and journal are retained.".into()));
        };
        if state != "ready" {
            return Err(WorkbenchError::RecoveryRequired("An interrupted creation has unfinished staging. Its files and journal are retained.".into()));
        }
        let parents: Vec<(String, String, bool)> = serde_json::from_str(&parents)?;
        let expected = store.project_identity(&project.id)?;
        verify_parents(project, &expected, &parents)?;
        let root = files::open_root(
            Path::new(&project.path),
            Some(&store.project_identity(&project.id)?),
        )?;
        let relative = Path::new(&target)
            .strip_prefix(&project.path)
            .map_err(|_| {
                WorkbenchError::RecoveryRequired("The creation target escaped its project.".into())
            })?;
        let stage_relative = Path::new(&stage_path)
            .strip_prefix(&project.path)
            .map_err(|_| {
                WorkbenchError::RecoveryRequired("The creation stage escaped its project.".into())
            })?;
        let stage_parent = stage_relative.parent().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("The creation stage has no parent.".into())
        })?;
        require_parent_chain(&parents, stage_parent)?;
        if relative.parent() != Some(stage_parent) {
            return Err(WorkbenchError::RecoveryRequired("The creation target and stage have different parents. Their journal and files are retained.".into()));
        }
        let stage_name = stage_relative
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("The creation stage name is invalid.".into())
            })?;
        let parent = files::open_relative(&root, stage_parent, true)?;
        match files::open_child(&parent, stage_name, true) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            _ => return Err(WorkbenchError::RecoveryRequired("An interrupted creation still has staging or cannot verify its absence. Inspect its retained journal.".into())),
        }
        let identity = files::identity::RecordedIdentity::require_stable(&identity)?.to_string();
        let target_directory = files::open_relative(&root, relative, true)?;
        if files::identity(&target_directory)? != identity
            || files::names_with_cancellation(&target_directory, &crate::Cancellation::new())?
                != ["README.md"]
        {
            return Err(WorkbenchError::RecoveryRequired("The published creation changed after interruption. Its current files are preserved.".into()));
        }
        let bytes = files::read_verified_with_cancellation(
            &target_directory,
            Path::new("README.md"),
            files::TEXT_LIMIT,
            &crate::Cancellation::new(),
        )?;
        if files::digest(&bytes) != digest || bytes != initial_readme(&title) {
            return Err(WorkbenchError::RecoveryRequired(
                "The new README changed after interruption. Its current bytes are preserved."
                    .into(),
            ));
        }
        verify_parents(project, &expected, &parents)?;
        register_created(
            store,
            project,
            &operation,
            Path::new(&target),
            &identity,
            &title,
        )?;
    }
    Ok(())
}

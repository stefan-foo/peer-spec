//! Owns private source-operation staging and retryable reclamation after durable completion.
//! Cleanup follows journalled identities, never a filename-prefix scan or an active reservation.
use super::{persistence, source_changes, source_changes::Journal, types::*};
use crate::{WorkbenchError, files, storage::Store};
use std::ffi::CString;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// Creates a private operation directory and journals its identity before staging any source bytes.
pub(super) fn create(
    journal: Journal<'_>,
    root: &File,
    operation: &mut SourceOperation,
) -> Result<File, WorkbenchError> {
    let container_name = c".peer-spec";
    // SAFETY: the fixed single-component name is relative to the held source-root descriptor.
    if unsafe { libc::mkdirat(root.as_raw_fd(), container_name.as_ptr(), 0o700) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(error.into());
        }
    }
    let container = files::open_child(root, ".peer-spec", true)?;
    root.sync_all()?;
    let name = operation_name(operation)?;
    // SAFETY: a validated UUID is one component below the no-follow container descriptor.
    if unsafe { libc::mkdirat(container.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let directory = files::open_child(&container, &operation.id, true)?;
    directory.sync_all()?;
    container.sync_all()?;
    operation.staging_directory_identity = Some(files::identity(&directory)?);
    journal.save(operation)?;
    Ok(directory)
}

pub(super) fn directory(root: &File, operation: &SourceOperation) -> Result<File, WorkbenchError> {
    find_directory(root, operation)?.ok_or_else(|| {
        WorkbenchError::RecoveryRequired("The private source staging directory is missing.".into())
    })
}

fn find_directory(
    root: &File,
    operation: &SourceOperation,
) -> Result<Option<File>, WorkbenchError> {
    operation_name(operation)?;
    let mut directory = root.try_clone()?;
    for name in [".peer-spec", &operation.id] {
        directory = match files::open_child(&directory, name, true) {
            Ok(directory) => directory,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
    }
    if operation.staging_directory_identity.as_deref() != Some(&files::identity(&directory)?) {
        return Err(WorkbenchError::Conflict(
            "The private source staging directory changed; its contents are retained.".into(),
        ));
    }
    Ok(Some(directory))
}

fn operation_name(operation: &SourceOperation) -> Result<CString, WorkbenchError> {
    uuid::Uuid::parse_str(&operation.id).map_err(|_| {
        WorkbenchError::RecoveryRequired("Invalid source operation identity.".into())
    })?;
    CString::new(operation.id.as_str())
        .map_err(|_| WorkbenchError::RecoveryRequired("Invalid source operation identity.".into()))
}

/// Filesystem failure retains a retryable diagnostic without reversing a committed source result.
pub(super) fn cleanup(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    if operation.staging_directory_identity.is_none()
        || operation.cleanup_complete
        || !matches!(
            operation.status,
            SourceOperationStatus::Applied | SourceOperationStatus::Failed
        )
    {
        return Ok(());
    }
    #[cfg(test)]
    BEFORE_CLEANUP.with(|hook| {
        if let Some(hook) = hook.borrow_mut().take() {
            hook();
        }
    });
    match reclaim(journal, proposal, operation) {
        Ok(()) => {
            operation.cleanup_complete = true;
            operation.cleanup_diagnostic = None;
        }
        Err(error) => {
            operation.cleanup_diagnostic = Some(format!(
                "Temporary source-file cleanup is pending: {error}. Retained files will be checked again on restart."
            ));
        }
    }
    journal.save(operation)
}

pub(super) fn resume_cleanup(
    store: &Store,
    specification_id: Option<&str>,
) -> Result<(), WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT journal FROM source_operations WHERE (?1 IS NULL OR specification_id=?1)
         AND json_extract(journal,'$.staging_directory_identity') IS NOT NULL
         AND COALESCE(json_extract(journal,'$.cleanup_complete'),0)=0
         AND json_extract(journal,'$.status') IN ('Applied','Failed')",
    )?;
    let journals = query
        .query_map([specification_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for journal in journals {
        let mut operation: SourceOperation = serde_json::from_str(&journal)?;
        let proposal = persistence::load(&store.connection, &operation.proposal_id)?;
        let proposal = operation.application_proposal(&proposal);
        cleanup(Journal::Held(store), &proposal, &mut operation)?;
    }
    Ok(())
}

fn reclaim(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let (reserved, path): (bool, String) = journal.with_store(|store| {
        Ok((
            store.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
                [&operation.specification_id],
                |row| row.get(0),
            )?,
            store.connection.query_row(
                "SELECT path FROM specifications WHERE id=?1",
                [&operation.specification_id],
                |row| row.get(0),
            )?,
        ))
    })?;
    if reserved {
        return Err(WorkbenchError::RecoveryRequired(
            "Source recovery is still pending.".into(),
        ));
    }
    let root = files::open_root(Path::new(&path), Some(&proposal.root_identity))?;
    operation.root_path = path;
    if operation.exchanges.len() != proposal.replacements.len() {
        return Err(WorkbenchError::RecoveryRequired(
            "Incomplete source cleanup journal.".into(),
        ));
    }
    let staging = match find_directory(&root, operation)? {
        Some(directory) => directory,
        None if operation.exchanges.iter().all(|exchange| exchange.cleaned) => {
            // An interruption can occur after the empty directory is removed but before the
            // final cleanup receipt commits. File receipts were committed before removal.
            match files::open_child(&root, ".peer-spec", true) {
                Ok(container) => container.sync_all()?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => root.sync_all()?,
                Err(error) => return Err(error.into()),
            }
            return Ok(());
        }
        None => {
            return Err(WorkbenchError::RecoveryRequired(
                "The private source staging directory is missing.".into(),
            ));
        }
    };
    for index in 0..operation.exchanges.len() {
        let exchange = &operation.exchanges[index];
        if exchange.cleaned {
            continue;
        }
        let replacement = &proposal.replacements[index];
        if replacement.relative_path != exchange.relative_path
            || exchange.stage_name != format!(".peer-spec-apply-{}-{index}", operation.id)
        {
            return Err(WorkbenchError::RecoveryRequired(
                "Source cleanup paths differ from the journal.".into(),
            ));
        }
        let (expected_identity, digest) = match operation.status {
            SourceOperationStatus::Applied => {
                let before = proposal
                    .inventory
                    .iter()
                    .find(|entry| entry.relative_path == exchange.relative_path)
                    .ok_or_else(|| {
                        WorkbenchError::RecoveryRequired(
                            "Missing displaced source evidence.".into(),
                        )
                    })?;
                (Some(before.identity.as_str()), &replacement.before_digest)
            }
            SourceOperationStatus::Failed => (
                exchange.stage_identity.as_deref(),
                &replacement.after_digest,
            ),
            _ => {
                return Err(WorkbenchError::RecoveryRequired(
                    "Source operation is unresolved.".into(),
                ));
            }
        };
        persistence::object(journal.directory(), digest)?;
        if exists(&staging, &exchange.stage_name)? {
            let identity = expected_identity.ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "Staging identity was not recorded; the file is retained.".into(),
                )
            })?;
            source_changes::require_file(&staging, &exchange.stage_name, identity, digest)?;
            let file = files::open_child(&staging, &exchange.stage_name, false)?;
            if file.metadata()?.nlink() != 1 {
                return Err(WorkbenchError::Conflict(
                    "Hard-linked staging is retained.".into(),
                ));
            }
            // Recheck the private directory's binding before removing its verified redundant entry.
            directory(&root, operation)?;
            remove(&staging, &exchange.stage_name, false)?;
        }
        staging.sync_all()?;
        operation.exchanges[index].cleaned = true;
        journal.save(operation)?;
    }
    directory(&root, operation)?;
    let container = files::open_child(&root, ".peer-spec", true)?;
    remove(&container, &operation.id, true)?;
    container.sync_all()?;
    Ok(())
}

fn exists(parent: &File, name: &str) -> Result<bool, WorkbenchError> {
    match files::open_child(parent, name, false) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn remove(parent: &File, name: &str, directory: bool) -> Result<(), WorkbenchError> {
    let name = CString::new(name)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid staging name.".into()))?;
    // SAFETY: only a validated journal name relative to a held descriptor is unlinked. Directories
    // must be empty; unknown contents are never recursively removed.
    if unsafe {
        libc::unlinkat(
            parent.as_raw_fd(),
            name.as_ptr(),
            if directory { libc::AT_REMOVEDIR } else { 0 },
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_CLEANUP: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

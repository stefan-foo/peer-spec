//! Owns private source-operation staging (`.peer-spec/<operation ID>/`) and its reclamation after
//! settlement. Creation and removal follow the operation's journal steps: the directory is created
//! only after its `StagingIntent` row, and cleanup removes only journaled stage names whose
//! identity and bytes are the operation's own, never by filename-prefix scan or while reserved.
use super::{source_changes::Journal, types::*};
use crate::journal::{Observation, StepKind, Steps};
use crate::platform::{self, AccessMode};
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files};
use std::fs::File;

/// The specification-level folder holding every operation's private staging folder.
pub(super) const CONTAINER: &str = ".peer-spec";

/// The staging directory's specification-relative path, as journaled.
pub(super) fn relative_path(operation_id: &str) -> String {
    format!("{CONTAINER}/{operation_id}")
}

/// The original slot of the `index`-th exchange inside the staging directory, where the
/// move-aside path keeps the target it moved away (SPEC-008 design §4.5).
pub(super) fn original_name(index: usize) -> String {
    format!("original-{index}")
}

/// Creates the private operation directory after journaling `StagingIntent`, then journals its
/// identity as `StagingCreated`. Returns the open directory.
pub(super) fn create(
    journal: Journal<'_>,
    root: &File,
    operation_id: &str,
) -> Result<File, WorkbenchError> {
    let name = operation_name(operation_id)?;
    let path = relative_path(operation_id);
    journal.record(
        operation_id,
        StepKind::StagingIntent,
        Some(&path),
        &Observation::default(),
    )?;
    // The fixed single-component name is relative to the held source-root descriptor.
    if let Err(error) =
        platform::create_child_directory(root, CONTAINER.as_ref(), AccessMode::OWNER_ONLY_DIRECTORY)
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(error.into());
    }
    let container = files::open_child(root, CONTAINER, true)?;
    platform::sync_directory(root)?;
    // A validated UUID is one component below the no-follow container descriptor.
    platform::create_child_directory(&container, name.as_ref(), AccessMode::OWNER_ONLY_DIRECTORY)?;
    let directory = files::open_child(&container, operation_id, true)?;
    platform::sync_directory(&directory)?;
    platform::sync_directory(&container)?;
    journal.record(
        operation_id,
        StepKind::StagingCreated,
        Some(&path),
        &Observation::identity(files::identity(&directory)?),
    )?;
    Ok(directory)
}

/// Opens the journaled staging directory, requiring the identity its `StagingCreated` row
/// recorded. A missing directory or one whose identity was not recorded is an error.
pub(super) fn directory(
    root: &File,
    operation_id: &str,
    steps: &Steps,
) -> Result<File, WorkbenchError> {
    find_directory(root, operation_id, steps)?.ok_or_else(|| {
        WorkbenchError::RecoveryRequired(format!(
            "The private staging directory {} is missing.",
            relative_path(operation_id)
        ))
    })
}

/// Opens the staging directory if it exists. Its identity must match the `StagingCreated` row;
/// without that row the directory cannot be attributed and is refused.
pub(super) fn find_directory(
    root: &File,
    operation_id: &str,
    steps: &Steps,
) -> Result<Option<File>, WorkbenchError> {
    let Some(directory) = open_existing(root, operation_id)? else {
        return Ok(None);
    };
    let recorded = steps
        .last(StepKind::StagingCreated, None)
        .and_then(|step| step.observed.identity.as_deref())
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "The staging directory identity was not journaled.".into(),
            )
        })?;
    if recorded != files::identity(&directory)? {
        return Err(WorkbenchError::Conflict(format!(
            "The private staging directory {} changed; its contents are retained.",
            relative_path(operation_id)
        )));
    }
    Ok(Some(directory))
}

fn open_existing(root: &File, operation_id: &str) -> Result<Option<File>, WorkbenchError> {
    operation_name(operation_id)?;
    let mut directory = root.try_clone()?;
    for name in [CONTAINER, operation_id] {
        directory = match files::open_child(&directory, name, true) {
            Ok(directory) => directory,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
    }
    Ok(Some(directory))
}

/// The operation's staging directory name: its ID, which must be a UUID.
fn operation_name(operation_id: &str) -> Result<&str, WorkbenchError> {
    uuid::Uuid::parse_str(operation_id).map_err(|_| {
        WorkbenchError::RecoveryRequired("Invalid source operation identity.".into())
    })?;
    Ok(operation_id)
}

/// Whether a settled operation still has to remove its staging: it settled `Applied`, `Failed` or
/// `Reverted` (its `SettleIntent` is durable) and no `Settled` row exists yet. `Abandoned`
/// operations keep their staging as evidence and are settled when released.
pub(super) fn cleanup_pending(operation: &SourceOperation, steps: &Steps) -> bool {
    matches!(
        operation.status,
        SourceOperationStatus::Applied
            | SourceOperationStatus::Failed
            | SourceOperationStatus::Reverted
    ) && steps.has(StepKind::SettleIntent, None)
        && !steps.has(StepKind::Settled, None)
}

/// Removes the operation's app-owned staging after settlement, then journals `Settled`. A
/// failure keeps every unverified entry, records a retryable `cleanup_diagnostic` and never
/// reverses the committed outcome. `root` is the specification root, opened by its identity.
pub(super) fn cleanup(
    journal: Journal<'_>,
    operation: &mut SourceOperation,
    root: Result<File, WorkbenchError>,
) -> Result<(), WorkbenchError> {
    let steps = journal.with_store(|store| Steps::read(&store.connection, &operation.id))?;
    if !cleanup_pending(operation, &steps) {
        return Ok(());
    }
    match root.and_then(|root| reclaim(operation, &steps, &root)) {
        Ok(()) => {
            operation.cleanup_diagnostic = None;
            let outcome = outcome_name(operation.status);
            journal.with_store(|store| {
                let transaction = rusqlite::Transaction::new_unchecked(
                    &store.connection,
                    rusqlite::TransactionBehavior::Immediate,
                )?;
                super::persistence::save_operation(store, operation)?;
                crate::journal::record(
                    &transaction,
                    &store.directory,
                    &operation.id,
                    StepKind::Settled,
                    Some(&relative_path(&operation.id)),
                    &Observation::outcome(outcome),
                )?;
                transaction.commit()?;
                crate::journal::committed(&store.directory, &[StepKind::Settled]);
                Ok(())
            })
        }
        Err(error) => {
            operation.cleanup_diagnostic = Some(format!(
                "Temporary source-file cleanup is pending: {error}. Retained files will be checked again on restart."
            ));
            journal.save(operation)
        }
    }
}

/// The journaled outcome name of a settled status.
pub(super) fn outcome_name(status: SourceOperationStatus) -> &'static str {
    match status {
        SourceOperationStatus::Preparing => "Preparing",
        SourceOperationStatus::Applied => "Applied",
        SourceOperationStatus::Failed => "Failed",
        SourceOperationStatus::RecoveryRequired => "RecoveryRequired",
        SourceOperationStatus::Reverted => "Reverted",
        SourceOperationStatus::Abandoned => "Abandoned",
    }
}

/// Removes every journaled stage entry whose identity and bytes belong to the operation, then the
/// empty staging directory. Intent rows without completion are resolved by observation: an
/// existing directory at the journaled name with only journaled stage names is app-owned
/// (F-08). Unknown entries, links, hard links and changed bytes are retained.
fn reclaim(operation: &SourceOperation, steps: &Steps, root: &File) -> Result<(), WorkbenchError> {
    let container = match files::open_child(root, CONTAINER, true) {
        Ok(container) => container,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let directory = match files::open_child(&container, &operation.id, true) {
        Ok(directory) => directory,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            platform::sync_directory(&container)?;
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    if !steps.has(StepKind::StagingIntent, None) {
        return Err(WorkbenchError::RecoveryRequired(
            "A staging directory exists without its journaled intent; it is retained.".into(),
        ));
    }
    let recorded = steps
        .last(StepKind::StagingCreated, None)
        .and_then(|step| step.observed.identity.clone());
    let identity = files::identity(&directory)?;
    if recorded
        .as_ref()
        .is_some_and(|recorded| recorded != &identity)
    {
        return Err(WorkbenchError::Conflict(
            "The private staging directory changed; its contents are retained.".into(),
        ));
    }
    let names = files::names_with_cancellation(&directory, &Cancellation::new())?;
    for name in &names {
        let (exchange, entry) = journaled_entry(operation, steps, name).ok_or_else(|| {
            WorkbenchError::Conflict(format!(
                "The private staging directory contains an unexpected entry \"{name}\"; it is retained."
            ))
        })?;
        let replacement = operation
            .application
            .entries
            .iter()
            .find(|replacement| replacement.relative_path == exchange.relative_path)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired(
                    "Source cleanup paths differ from the plan.".into(),
                )
            })?;
        let file = files::open_child(&directory, name, false)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || platform::link_count(&file)? != 1 {
            return Err(WorkbenchError::Conflict(format!(
                "Staging entry \"{name}\" is not a private ordinary file; it is retained."
            )));
        }
        let owned = match entry {
            StagingEntry::Stage => {
                owned_stage(&directory, name, exchange, replacement, operation, steps)?
            }
            StagingEntry::Original => owned_original(&directory, name, exchange, operation, steps)?,
        };
        if !owned {
            return Err(WorkbenchError::Conflict(format!(
                "Staging entry \"{name}\" holds bytes this operation did not write or displace; it is retained."
            )));
        }
        // Recheck the private directory's binding before removing its verified redundant entry.
        if files::identity(&files::open_child(&container, &operation.id, true)?)? != identity {
            return Err(WorkbenchError::Conflict(
                "The private staging directory changed; its contents are retained.".into(),
            ));
        }
        files::remove_entry(&directory, name, false)?;
    }
    platform::sync_directory(&directory)?;
    if files::identity(&files::open_child(&container, &operation.id, true)?)? != identity {
        return Err(WorkbenchError::Conflict(
            "The private staging directory changed; its contents are retained.".into(),
        ));
    }
    files::remove_entry(&container, &operation.id, true)?;
    platform::sync_directory(&container)?;
    Ok(())
}

/// Which journaled name of an exchange a staging entry is.
#[derive(Clone, Copy)]
enum StagingEntry {
    /// The stage name its `StageIntent` row recorded (`Modified` and `Added` files).
    Stage,
    /// The original slot its `OriginalMoveIntent` row recorded (a `Modified` file on the
    /// move-aside path, or a `Deleted` file).
    Original,
}

/// The exchange and kind of entry that the journal attributes `name` to, if any.
fn journaled_entry<'a>(
    operation: &'a SourceOperation,
    steps: &Steps,
    name: &str,
) -> Option<(&'a Exchange, StagingEntry)> {
    operation.exchanges.iter().find_map(|exchange| {
        let path = Some(exchange.relative_path.as_str());
        let stage = steps
            .last(StepKind::StageIntent, path)
            .and_then(|step| step.observed.stage_name.as_deref());
        // A `Deleted` file has no stage, only its original slot.
        if exchange.stage_name.as_deref() == Some(name) && stage == Some(name) {
            return Some((exchange, StagingEntry::Stage));
        }
        let original = steps
            .last(StepKind::OriginalMoveIntent, path)
            .and_then(|step| step.observed.original_name.as_deref());
        (original == Some(name)).then_some((exchange, StagingEntry::Original))
    })
}

/// An original slot entry is the operation's own when it holds the reviewed before bytes under
/// the reviewed identity or the identity its `OriginalMoved` row observed.
fn owned_original(
    directory: &File,
    name: &str,
    exchange: &Exchange,
    operation: &SourceOperation,
    steps: &Steps,
) -> Result<bool, WorkbenchError> {
    let current = files::read_verified_file_with_cancellation(
        directory,
        &SpecPath::name(name)?,
        files::ASSET_LIMIT,
        &Cancellation::new(),
    )?;
    let moved = steps
        .last(StepKind::OriginalMoved, Some(&exchange.relative_path))
        .and_then(|step| step.observed.identity.as_deref());
    let before = operation
        .application
        .inventory
        .iter()
        .find(|entry| entry.relative_path == exchange.relative_path);
    Ok(before.is_some_and(|before| {
        before.digest == files::digest(&current.bytes)
            && (before.identity == current.identity || moved == Some(current.identity.as_str()))
    }))
}

/// A stage entry is the operation's own when it is the staged file (its `Staged` identity and
/// the after bytes), the file an exchange displaced (the `Swapped` displaced identity and the
/// before bytes), or a stage whose write was interrupted before `Staged` was journaled.
fn owned_stage(
    directory: &File,
    name: &str,
    exchange: &Exchange,
    replacement: &Entry,
    operation: &SourceOperation,
    steps: &Steps,
) -> Result<bool, WorkbenchError> {
    let Some(staged) = steps
        .last(StepKind::Staged, Some(&exchange.relative_path))
        .and_then(|step| step.observed.identity.as_deref())
    else {
        // Created after its intent row inside the private directory; the write did not finish.
        return Ok(!steps.has(StepKind::SwapIntent, Some(&exchange.relative_path)));
    };
    let current = files::read_verified_file_with_cancellation(
        directory,
        &SpecPath::name(name)?,
        files::ASSET_LIMIT,
        &Cancellation::new(),
    )?;
    let digest = files::digest(&current.bytes);
    if current.identity == staged && replacement.after_digest.as_deref() == Some(digest.as_str()) {
        return Ok(true);
    }
    // The displaced original: the reviewed before bytes under the reviewed identity, or under the
    // identity a `Swapped` row observed. A crash before `Swapped` leaves only the former.
    let displaced = steps
        .latest_of(
            &[StepKind::Swapped, StepKind::Reverted],
            &exchange.relative_path,
        )
        .filter(|step| step.kind == StepKind::Swapped)
        .and_then(|step| step.observed.displaced_identity.as_deref());
    let before = operation
        .application
        .inventory
        .iter()
        .find(|entry| entry.relative_path == exchange.relative_path);
    Ok(before.is_some_and(|before| {
        before.digest == digest
            && (before.identity == current.identity || displaced == Some(current.identity.as_str()))
    }))
}

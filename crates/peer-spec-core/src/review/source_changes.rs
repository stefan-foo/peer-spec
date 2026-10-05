//! Checked source replacement with descriptor-relative atomic exchange and journaled steps
//! (design §4.1–4.2, REQ-049).
//!
//! Every filesystem step of an application is preceded by a durable `operation_steps` intent row
//! and followed by a completion row with the identity it observed (see `crate::journal`):
//! `Reserved` (with the reservation), `StagingIntent`/`StagingCreated`, per file
//! `StageIntent`/`Staged`, per file `SwapIntent`/`Swapped`, `Verified`, then
//! `SettleIntent`/`Settled` around staging removal. The user's Revert action adds
//! `RevertIntent`/`Reverted`.
//!
//! Classification (recovery, a failed live application and a failed resolve action share it):
//!
//! | Observation | Outcome |
//! |---|---|
//! | no file was exchanged (no `SwapIntent`, or every stage still holds its staged file) | settle `Failed`, remove staging, release the reservation — whatever later edits did to the targets |
//! | every file exchanged and verified | settle `Applied`, remove staging, release |
//! | some files exchanged, or an exchanged file no longer verifies | `RecoveryRequired` (partially applied): Complete, Revert, Abandon |
//! | staging or the specification cannot be observed, or a record is unreadable | `RecoveryRequired` (unobservable): Abandon only |
//!
//! Evidence is the before bytes already retained as objects and the stage files; nothing copies
//! the whole specification (REQ-049.6). Displaced files remain private until verified cleanup.
use super::{persistence, preview, staging, types::*};
use crate::journal::{Observation, StepKind, Steps};
use crate::{
    Cancellation, ChangeKind, CoreState, WorkbenchError, WriterSection, files, storage::Store,
};
use rusqlite::params;
use std::ffi::CString;
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

/// Where source-operation steps record their journal; see [`crate::journal::Writer`].
pub(super) use crate::journal::Writer as Journal;

/// Source-operation access through the journal writer.
impl Journal<'_> {
    pub(super) fn save(self, operation: &SourceOperation) -> Result<(), WorkbenchError> {
        self.with_store(|store| persistence::save_operation(store, operation))
    }
    pub(super) fn objects(&self) -> &crate::storage::ObjectStore {
        match self {
            Self::Held(store) => store.objects(),
            Self::Shared(core) => core.objects(),
        }
    }
    pub(super) fn directory(&self) -> &Path {
        self.objects().directory()
    }
    /// Opens the specification root by its registered path and identity.
    fn root(self, specification_id: &str) -> Result<File, WorkbenchError> {
        let (path, identity) = self.with_store(|store| {
            Ok(store.connection.query_row(
                "SELECT path,identity FROM specifications WHERE id=?1",
                [specification_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )?)
        })?;
        files::open_root(Path::new(&path), Some(&identity))
    }
}

/// The result of a live application that did not need recovery.
pub(super) enum Application {
    /// Every file was installed and verified; the operation settled `Applied`.
    Applied,
    /// No file changed; the operation settled `Failed`, its staging is removed and the
    /// reservation released. Carries the primary error with any secondary diagnostic appended.
    Failed(WorkbenchError),
}

fn parent(root: &File, relative: &str) -> Result<(File, String), WorkbenchError> {
    let path = files::relative_path(relative)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| WorkbenchError::InvalidInput("Invalid source name.".into()))?
        .to_owned();
    let parent = match path.parent() {
        Some(path) if !path.as_os_str().is_empty() => files::open_relative(root, path, true)?,
        _ => root.try_clone()?,
    };
    Ok((parent, name))
}

/// Applies a reviewed preview. File checks and writes run without the writer; the admission
/// transaction, each journal step and the final decision are short writer sections.
///
/// Returns `Ok(Application::Failed)` when the application stopped before any file changed, and
/// `Err(RecoveryRequired)` when some file changed and the specification now shows a blocker.
pub(super) fn apply(
    core: &CoreState,
    preview: &preview::PreparedPreview,
    root_path: &str,
) -> Result<Application, WorkbenchError> {
    let journal = Journal::Shared(core);
    let proposal = &preview.proposal;
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    if preview::target_inventory(&root, proposal)? != proposal.inventory {
        return Err(WorkbenchError::Conflict(
            "An affected file changed after review. Refresh the suggestion.".into(),
        ));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let mut operation = SourceOperation {
        id: id.clone(),
        proposal_id: proposal.summary.proposal_id.clone(),
        specification_id: proposal.summary.specification_id.clone(),
        exchanges: Vec::new(),
        status: SourceOperationStatus::Preparing,
        diagnostic: None,
        recovery: None,
        cleanup_diagnostic: None,
        remaining: Some(preview.remaining.clone()),
        accepted_block_count: preview.accepted_block_count,
        application: SourceApplication {
            inventory: proposal.inventory.clone(),
            replacements: proposal.replacements.clone(),
        },
    };
    for (index, replacement) in proposal.replacements.iter().enumerate() {
        let (parent, _) = parent(&root, &replacement.relative_path)?;
        let source = files::open_relative(
            &root,
            &files::relative_path(&replacement.relative_path)?,
            false,
        )?;
        if source.metadata()?.nlink() != 1 {
            return Err(WorkbenchError::Conflict(
                "Hard-linked source cannot be replaced by this proposal workflow.".into(),
            ));
        }
        persistence::object(journal.directory(), &replacement.before_digest)?;
        persistence::object(journal.directory(), &replacement.after_digest)?;
        operation.exchanges.push(Exchange {
            relative_path: replacement.relative_path.clone(),
            parent_identity: files::identity(&parent)?,
            stage_name: format!(".peer-spec-apply-{id}-{index}"),
        });
    }
    admit(core, preview, root_path, &operation)?;
    let applied = apply_prepared(journal, proposal, &root, root_path, &operation)
        .and_then(|()| journal.with_store(|store| finalize(store, proposal, &mut operation, None)));
    match applied {
        Ok(()) => {
            let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity));
            staging::cleanup(journal, &mut operation, root)?;
            publish_outcome(core, proposal, &operation)?;
            Ok(Application::Applied)
        }
        Err(error) => settle_failure(
            core,
            proposal,
            &mut operation,
            error,
            BlockedError::Recovery,
        ),
    }
}

/// The admission transaction: revalidates the discussion, checkout, run authority, reservation
/// and proposal eligibility, then inserts the operation, its reservation and its `Reserved` rows.
fn admit(
    core: &CoreState,
    preview: &preview::PreparedPreview,
    root_path: &str,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    let proposal = &preview.proposal;
    let state = core.writer()?;
    let store = &state.store;
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    crate::conversations::deletion::require_live(&transaction, &proposal.summary.conversation_id)?;
    state.checkouts.require_unreserved(Path::new(root_path))?;
    if let Some(run_id) = &preview.automatic_run_id {
        crate::agent::scheduling::require_source_authority(&store.connection, run_id)?;
        let cancelled: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1 AND cancel_requested=1)", [run_id], |row|row.get(0))?;
        if cancelled {
            return Err(WorkbenchError::Conflict(
                "Stopped before automatic source admission.".into(),
            ));
        }
    }
    super::require_no_reservation(&store.connection, &operation.specification_id)?;
    // Another workbench may have posted a continuation while this preview was prepared.
    // Decide eligibility under the same writer transaction that acquires source authority.
    let current = persistence::load(&store.connection, &proposal.summary.proposal_id)?;
    if !matches!(
        current.summary.status,
        ProposalStatus::Pending | ProposalStatus::Conflicted
    ) || current.summary.operation_status.is_some()
    {
        return Err(WorkbenchError::Conflict(
            "This suggestion is no longer available for acceptance.".into(),
        ));
    }
    if persistence::operation(&store.connection, &proposal.summary.proposal_id)?.map(|op| op.id)
        != preview.previous_operation_id
    {
        return Err(WorkbenchError::Conflict(
            "Another block decision completed. Review the remaining changes.".into(),
        ));
    }
    transaction.execute("INSERT INTO source_operations(id,proposal_id,specification_id,journal) VALUES(?1,?2,?3,?4)",params![operation.id,operation.proposal_id,operation.specification_id,serde_json::to_string(operation)?])?;
    transaction.execute(
        "INSERT INTO source_reservations(specification_id,operation_id) VALUES(?1,?2)",
        params![operation.specification_id, operation.id],
    )?;
    for entry in &proposal.inventory {
        crate::journal::record(
            &transaction,
            &store.directory,
            &operation.id,
            StepKind::Reserved,
            Some(&entry.relative_path),
            &Observation {
                identity: Some(entry.identity.clone()),
                digest: Some(entry.digest.clone()),
                ..Observation::default()
            },
        )?;
    }
    transaction.commit()?;
    crate::journal::committed(&store.directory, &[StepKind::Reserved]);
    Ok(())
}

/// Stages every file, then exchanges each one, journaling each step.
fn apply_prepared(
    journal: Journal<'_>,
    proposal: &Proposal,
    root: &File,
    root_path: &str,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    let staging = staging::create(journal, root, operation)?;
    for (exchange, replacement) in operation.exchanges.iter().zip(&proposal.replacements) {
        let (parent, name) = parent(root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent directory changed.".into(),
            ));
        }
        let source = files::open_child(&parent, &name, false)?;
        let mode = source.metadata()?.permissions().mode() & 0o777;
        let bytes = persistence::object(journal.directory(), &replacement.after_digest)?;
        journal.record(
            &operation.id,
            StepKind::StageIntent,
            Some(&exchange.relative_path),
            &Observation {
                stage_name: Some(exchange.stage_name.clone()),
                ..Observation::default()
            },
        )?;
        let stage_name = CString::new(exchange.stage_name.as_str())
            .map_err(|_| WorkbenchError::InvalidInput("Invalid staging name.".into()))?;
        // SAFETY: the held staging descriptor and NUL-terminated private name remain live. O_EXCL
        // refuses collisions; a successful descriptor has exactly one File owner.
        let fd = unsafe {
            libc::openat(
                staging.as_raw_fd(),
                stage_name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                mode,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut stage = unsafe { File::from_raw_fd(fd) };
        stage.write_all(&bytes)?;
        stage.set_permissions(std::fs::Permissions::from_mode(mode))?;
        stage.sync_all()?;
        staging.sync_all()?;
        journal.record(
            &operation.id,
            StepKind::Staged,
            Some(&exchange.relative_path),
            &Observation {
                identity: Some(files::identity(&stage)?),
                digest: Some(replacement.after_digest.clone()),
                ..Observation::default()
            },
        )?;
    }
    if preview::target_inventory(root, proposal)? != proposal.inventory {
        return Err(WorkbenchError::Conflict(
            "Source changed during proposal preparation.".into(),
        ));
    }
    let steps = journal.steps(&operation.id)?;
    for (exchange, replacement) in operation.exchanges.iter().zip(&proposal.replacements) {
        let staging = staging::directory(root, operation, &steps)?;
        files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
        let (parent, name) = parent(root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent directory was replaced.".into(),
            ));
        }
        let before = before_entry(proposal, &exchange.relative_path)?;
        require_file(&parent, &name, &before.identity, &replacement.before_digest)?;
        let staged = staged_identity(&steps, exchange)?;
        require_file(
            &staging,
            &exchange.stage_name,
            &staged,
            &replacement.after_digest,
        )?;
        swap(
            journal,
            operation,
            exchange,
            &parent,
            &name,
            &staging,
            StepKind::SwapIntent,
        )?;
        // Exchange retains a racing editor's displaced file. Never unlink or blindly swap it back.
        require_file(
            &staging,
            &exchange.stage_name,
            &before.identity,
            &replacement.before_digest,
        )?;
        require_file(&parent, &name, &staged, &replacement.after_digest)?;
    }
    let steps = journal.steps(&operation.id)?;
    match observe(operation, &steps, || Ok(root.try_clone()?)) {
        Observed::Installed => Ok(()),
        Observed::NothingInstalled => Err(WorkbenchError::RecoveryRequired(
            "No exchange was observed after application.".into(),
        )),
        Observed::Partial(diagnostic) | Observed::Unobservable(diagnostic) => {
            Err(WorkbenchError::Conflict(diagnostic))
        }
    }
}

/// Journals `intent` (`SwapIntent` or `RevertIntent`), exchanges the target with its stage entry,
/// makes both directories durable and journals the matching completion with both identities.
fn swap(
    journal: Journal<'_>,
    operation: &SourceOperation,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    intent: StepKind,
) -> Result<(), WorkbenchError> {
    journal.record(
        &operation.id,
        intent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    exchange_names(parent, name, staging, &exchange.stage_name)?;
    parent.sync_all()?;
    staging.sync_all()?;
    let target = files::identity(&files::open_child(parent, name, false)?)?;
    let displaced = files::identity(&files::open_child(staging, &exchange.stage_name, false)?)?;
    journal.record(
        &operation.id,
        if intent == StepKind::SwapIntent {
            StepKind::Swapped
        } else {
            StepKind::Reverted
        },
        Some(&exchange.relative_path),
        &Observation {
            identity: Some(target),
            displaced_identity: Some(displaced),
            ..Observation::default()
        },
    )
}

pub(super) fn require_file(
    parent: &File,
    name: &str,
    identity: &str,
    digest: &str,
) -> Result<(), WorkbenchError> {
    let current = files::read_verified_file_with_cancellation(
        parent,
        &files::relative_path(name)?,
        files::ASSET_LIMIT,
        &Cancellation::new(),
    )?;
    if current.identity != identity || files::digest(&current.bytes) != digest {
        return Err(WorkbenchError::Conflict("Source or staging bytes changed during checked application; all observed files are retained.".into()));
    }
    Ok(())
}

fn before_entry<'a>(proposal: &'a Proposal, path: &str) -> Result<&'a SourceEntry, WorkbenchError> {
    proposal
        .inventory
        .iter()
        .find(|entry| entry.relative_path == path)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Source journal has no before evidence.".into())
        })
}

fn replacement<'a>(
    operation: &'a SourceOperation,
    path: &str,
) -> Result<&'a Replacement, WorkbenchError> {
    operation
        .application
        .replacements
        .iter()
        .find(|replacement| replacement.relative_path == path)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Source journal paths differ from the plan.".into())
        })
}

fn staged_identity(steps: &Steps, exchange: &Exchange) -> Result<String, WorkbenchError> {
    steps
        .last(StepKind::Staged, Some(&exchange.relative_path))
        .and_then(|step| step.observed.identity.clone())
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(format!(
                "The staged file of {} was not journaled.",
                exchange.relative_path
            ))
        })
}

/// macOS atomic exchange preserves both names and their bytes, including an external race.
fn exchange_names(
    parent: &File,
    source: &str,
    staging: &File,
    stage: &str,
) -> Result<(), WorkbenchError> {
    let source = CString::new(source)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid source name.".into()))?;
    let stage = CString::new(stage)
        .map_err(|_| WorkbenchError::InvalidInput("Invalid stage name.".into()))?;
    #[cfg(target_os = "macos")]
    // SAFETY: both single-component names are relative to held, verified directory descriptors.
    let result = unsafe {
        libc::renameatx_np(
            parent.as_raw_fd(),
            source.as_ptr(),
            staging.as_raw_fd(),
            stage.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    #[cfg(target_os = "linux")]
    // SAFETY: same descriptor/name ownership as the macOS exchange operation.
    let result = unsafe {
        libc::renameat2(
            parent.as_raw_fd(),
            source.as_ptr(),
            staging.as_raw_fd(),
            stage.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// What an observation of one operation's files found.
enum Observed {
    NothingInstalled,
    Installed,
    Partial(String),
    Unobservable(String),
}

/// Whether one exchange's stage entry still holds the staged file.
enum ExchangeState {
    NotExchanged,
    Exchanged,
}

/// Classifies an operation from its steps and, when any exchange was attempted, from the stage
/// and target entries. An operation with no `SwapIntent` row changed no file and is classified
/// without opening the specification (REQ-049.1).
fn observe(
    operation: &SourceOperation,
    steps: &Steps,
    root: impl FnOnce() -> Result<File, WorkbenchError>,
) -> Observed {
    let attempted = operation
        .exchanges
        .iter()
        .any(|exchange| steps.has(StepKind::SwapIntent, Some(&exchange.relative_path)));
    if !attempted {
        return Observed::NothingInstalled;
    }
    let root = match root() {
        Ok(root) => root,
        Err(error) => {
            return Observed::Unobservable(format!(
                "The specification folder cannot be observed: {error}"
            ));
        }
    };
    let staging = match staging::find_directory(&root, operation, steps) {
        Ok(Some(staging)) => staging,
        Ok(None) => {
            return Observed::Unobservable(format!(
                "The private staging directory {} was removed.",
                staging::relative_path(operation)
            ));
        }
        Err(error) => {
            return Observed::Unobservable(format!(
                "The private staging directory cannot be observed: {error}"
            ));
        }
    };
    let mut exchanged = Vec::new();
    let mut pending = Vec::new();
    let mut unverified = Vec::new();
    for exchange in &operation.exchanges {
        let state = if steps.has(StepKind::SwapIntent, Some(&exchange.relative_path)) {
            match exchange_state(&staging, exchange, steps) {
                Ok(state) => state,
                Err(error) => {
                    return Observed::Unobservable(format!(
                        "{} cannot be classified: {error}",
                        exchange.relative_path
                    ));
                }
            }
        } else {
            ExchangeState::NotExchanged
        };
        match state {
            ExchangeState::NotExchanged => pending.push(exchange.relative_path.clone()),
            ExchangeState::Exchanged => {
                if let Err(error) = verify_installed(&root, &staging, operation, exchange, steps) {
                    unverified.push(format!("{} ({error})", exchange.relative_path));
                }
                exchanged.push(exchange.relative_path.clone());
            }
        }
    }
    if exchanged.is_empty() {
        return Observed::NothingInstalled;
    }
    if pending.is_empty() && unverified.is_empty() {
        return Observed::Installed;
    }
    let mut diagnostic = format!(
        "The application stopped part way. Installed: {}.",
        exchanged.join(", ")
    );
    if !pending.is_empty() {
        diagnostic.push_str(&format!(" Not installed: {}.", pending.join(", ")));
    }
    if !unverified.is_empty() {
        diagnostic.push_str(&format!(
            " Changed since installation: {}.",
            unverified.join("; ")
        ));
    }
    Observed::Partial(diagnostic)
}

/// An exchange moved the staged file to the target, so the stage name holds the staged file
/// exactly until the exchange happens (or after it is reverted). The private directory is
/// app-owned, so any other ordinary file there is the displaced original.
fn exchange_state(
    staging: &File,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<ExchangeState, WorkbenchError> {
    let staged = staged_identity(steps, exchange)?;
    let entry = files::open_child(staging, &exchange.stage_name, false)?;
    if !entry.metadata()?.is_file() {
        return Err(WorkbenchError::Conflict(
            "The stage entry is not an ordinary file.".into(),
        ));
    }
    Ok(if files::identity(&entry)? == staged {
        ExchangeState::NotExchanged
    } else {
        ExchangeState::Exchanged
    })
}

/// An installed file verifies when its parent is unchanged, the target holds the staged file with
/// the after bytes, and the stage name holds the displaced original with the before bytes.
fn verify_installed(
    root: &File,
    staging: &File,
    operation: &SourceOperation,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<(), WorkbenchError> {
    let replacement = replacement(operation, &exchange.relative_path)?;
    let before = operation
        .application
        .inventory
        .iter()
        .find(|entry| entry.relative_path == exchange.relative_path)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Missing displaced source evidence.".into())
        })?;
    let (parent, name) = parent(root, &exchange.relative_path)?;
    if files::identity(&parent)? != exchange.parent_identity {
        return Err(WorkbenchError::Conflict(
            "Its parent folder was replaced.".into(),
        ));
    }
    let staged = staged_identity(steps, exchange)?;
    require_file(&parent, &name, &staged, &replacement.after_digest)?;
    require_file(
        staging,
        &exchange.stage_name,
        &before.identity,
        &replacement.before_digest,
    )
}

/// Settles `Applied` in one immediate transaction: `Verified` rows, `SettleIntent`, the
/// operation, the proposal decision and the reservation release commit together. `note` is kept
/// as the operation's diagnostic (for example files that changed after installation).
fn finalize(
    store: &Store,
    proposal: &Proposal,
    operation: &mut SourceOperation,
    note: Option<String>,
) -> Result<(), WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    if note.is_none() {
        for (exchange, replacement) in operation
            .exchanges
            .iter()
            .zip(&operation.application.replacements)
        {
            crate::journal::record(
                &transaction,
                &store.directory,
                &operation.id,
                StepKind::Verified,
                Some(&exchange.relative_path),
                &Observation {
                    digest: Some(replacement.after_digest.clone()),
                    ..Observation::default()
                },
            )?;
        }
    }
    crate::journal::record(
        &transaction,
        &store.directory,
        &operation.id,
        StepKind::SettleIntent,
        Some(&staging::relative_path(operation)),
        &Observation::outcome("Applied"),
    )?;
    operation.status = SourceOperationStatus::Applied;
    operation.diagnostic = note;
    operation.recovery = None;
    persistence::save_operation(store, operation)?;
    persistence::set_status(
        store,
        &proposal.summary.proposal_id,
        if operation.remaining.as_ref().is_some_and(|r| !r.is_empty()) {
            ProposalStatus::Pending
        } else {
            ProposalStatus::Accepted
        },
    )?;
    transaction.execute(
        "DELETE FROM source_reservations WHERE specification_id=?1 AND operation_id=?2",
        params![operation.specification_id, operation.id],
    )?;
    transaction.commit()?;
    crate::journal::committed(
        &store.directory,
        &[StepKind::Verified, StepKind::SettleIntent],
    );
    Ok(())
}

/// Settles `Failed`, `Reverted` or `Abandoned` in one immediate transaction: `SettleIntent`, the
/// operation, a `Conflicted` proposal decision (this version applied nothing that remains) and
/// the reservation release. `Abandoned` touches no file, so its `Settled` row commits too.
fn settle(
    store: &Store,
    operation: &mut SourceOperation,
    status: SourceOperationStatus,
    diagnostic: String,
) -> Result<(), WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let outcome = staging::outcome_name(status);
    let path = staging::relative_path(operation);
    crate::journal::record(
        &transaction,
        &store.directory,
        &operation.id,
        StepKind::SettleIntent,
        Some(&path),
        &Observation::outcome(outcome),
    )?;
    let mut kinds = vec![StepKind::SettleIntent];
    if status == SourceOperationStatus::Abandoned {
        crate::journal::record(
            &transaction,
            &store.directory,
            &operation.id,
            StepKind::Settled,
            Some(&path),
            &Observation::outcome(outcome),
        )?;
        kinds.push(StepKind::Settled);
    }
    operation.status = status;
    operation.diagnostic = Some(diagnostic);
    operation.recovery = None;
    persistence::save_operation(store, operation)?;
    persistence::set_status(store, &operation.proposal_id, ProposalStatus::Conflicted)?;
    transaction.execute(
        "DELETE FROM source_reservations WHERE operation_id=?1",
        [&operation.id],
    )?;
    transaction.commit()?;
    crate::journal::committed(&store.directory, &kinds);
    Ok(())
}

/// Keeps the reservation and records why the operation needs a decision.
fn block(
    store: &Store,
    operation: &mut SourceOperation,
    kind: SourceRecoveryKind,
    diagnostic: String,
) -> Result<(), WorkbenchError> {
    operation.status = SourceOperationStatus::RecoveryRequired;
    operation.recovery = Some(kind);
    operation.diagnostic = Some(diagnostic);
    persistence::save_operation(store, operation)
}

/// How a classification settled.
enum Settlement {
    Applied,
    Failed,
    Blocked(String),
}

/// Applies a classification: settles `Failed` or `Applied` (then removes staging) or records the
/// blocker. `cause` prefixes the diagnostic of a failed or blocked outcome.
fn settle_observed(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
    observed: Observed,
    cause: &str,
) -> Result<Settlement, WorkbenchError> {
    let settlement = match observed {
        Observed::NothingInstalled => {
            let diagnostic = format!(
                "{cause}No file was changed. Request a new proposal version before retrying."
            );
            journal.with_store(|store| {
                settle(store, operation, SourceOperationStatus::Failed, diagnostic)
            })?;
            Settlement::Failed
        }
        Observed::Installed => {
            journal.with_store(|store| finalize(store, proposal, operation, None))?;
            Settlement::Applied
        }
        Observed::Partial(detail) => {
            let diagnostic =
                format!("{cause}{detail} Choose Complete, Revert or Abandon (keep files).");
            journal.with_store(|store| {
                block(
                    store,
                    operation,
                    SourceRecoveryKind::PartiallyApplied,
                    diagnostic.clone(),
                )
            })?;
            Settlement::Blocked(diagnostic)
        }
        Observed::Unobservable(detail) => {
            let diagnostic = format!(
                "{cause}{detail} Abandon (keep files) releases the specification without changing any file."
            );
            journal.with_store(|store| {
                block(
                    store,
                    operation,
                    SourceRecoveryKind::Unobservable,
                    diagnostic.clone(),
                )
            })?;
            Settlement::Blocked(diagnostic)
        }
    };
    if !matches!(settlement, Settlement::Blocked(_)) {
        let root = journal.root(&operation.specification_id);
        staging::cleanup(journal, operation, root)?;
    }
    Ok(settlement)
}

/// Which error a failure that left a blocker returns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockedError {
    /// `RecoveryRequired` with the blocker's diagnostic: a live application now shows a blocker.
    Recovery,
    /// The primary error with the blocker's diagnostic appended: a refused resolve action.
    Primary,
}

/// Classifies an operation whose live step failed with `error` and settles it. The primary
/// error is kept; the classification and any secondary failure are appended (REQ-049.6).
fn settle_failure(
    core: &CoreState,
    proposal: &Proposal,
    operation: &mut SourceOperation,
    error: WorkbenchError,
    blocked: BlockedError,
) -> Result<Application, WorkbenchError> {
    let journal = Journal::Shared(core);
    let observed = match journal.steps(&operation.id) {
        Ok(steps) => observe(operation, &steps, || {
            journal.root(&operation.specification_id)
        }),
        Err(read) => Observed::Unobservable(format!("Its journal cannot be read: {read}")),
    };
    let cause = format!("Source application stopped: {error}. ");
    let settled = settle_observed(journal, proposal, operation, observed, &cause);
    let published = publish_outcome(core, proposal, operation);
    match settled {
        Ok(Settlement::Applied) => published.map(|()| Application::Applied),
        Ok(Settlement::Failed) => {
            let mut error = error;
            let retention = crate::specification(&core.catalog(), &operation.specification_id)
                .and_then(|row| record_conflict_evidence(core, proposal, &row.path));
            if let Err(retention) = retention {
                error = error
                    .with_diagnostic(&format!("Conflict evidence was not retained: {retention}."));
            }
            if let Err(publication) = published {
                error = error.with_diagnostic(&format!("{publication}."));
            }
            Ok(Application::Failed(error.with_diagnostic(
                "No file was changed and the specification is available again.",
            )))
        }
        Ok(Settlement::Blocked(diagnostic)) => Err(match blocked {
            BlockedError::Recovery => WorkbenchError::RecoveryRequired(diagnostic),
            BlockedError::Primary => error.with_diagnostic("The operation still needs a decision."),
        }),
        Err(settlement) => {
            let diagnostic = format!(
                "Its outcome could not be recorded ({settlement}); the specification stays reserved and is classified again on restart. Abandon (keep files) releases it now."
            );
            // The reservation keeps a reachable action for the rest of this session.
            core.recovery().operation_unrecorded(
                &operation.specification_id,
                &operation.id,
                &format!("Source application stopped: {error}. {diagnostic}"),
            );
            Err(error.with_diagnostic(&diagnostic))
        }
    }
}

/// After a commit that settled or blocked an operation: announces each affected document whose
/// saved bytes now differ from the reviewed before bytes (read with nothing held), the
/// specification's recovery state, its editing revision and its queue wake-up.
fn publish_outcome(
    core: &CoreState,
    proposal: &Proposal,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    let root = Journal::Shared(core).root(&operation.specification_id);
    let mut documents = Vec::new();
    let mut unreadable = false;
    for entry in &operation.application.inventory {
        let revision = root.as_ref().map_err(|_| ()).and_then(|root| {
            files::relative_path(&entry.relative_path)
                .and_then(|path| {
                    files::read_verified_file_with_cancellation(
                        root,
                        &path,
                        files::TEXT_LIMIT,
                        &Cancellation::new(),
                    )
                })
                .map(|file| files::digest(&file.bytes))
                .map_err(|_| ())
        });
        match revision {
            Ok(revision) if revision != entry.digest => {
                documents.push((entry.relative_path.clone(), revision))
            }
            Ok(_) => {}
            Err(()) => unreadable = true,
        }
    }
    let state = core.writer()?;
    for (relative_path, revision) in documents {
        state.publish(ChangeKind::DocumentChanged {
            specification_id: proposal.summary.specification_id.clone(),
            relative_path,
            revision,
        })?;
    }
    if unreadable {
        // A document whose new revision cannot be read is announced as a resynchronization.
        state.publish(ChangeKind::Resync)?;
    }
    publish_recovery(&state, &operation.specification_id)
}

/// Publishes `RecoveryChanged`, the editing revision and the queue wake-up of a specification.
pub(super) fn publish_recovery(
    state: &WriterSection<'_>,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    state.publish(ChangeKind::RecoveryChanged {
        specification_id: specification_id.to_owned(),
    })?;
    crate::agent::scheduling::publish_editing(state, specification_id)?;
    state.queue_wakeups().raise(specification_id);
    Ok(())
}

/// A reservation that startup recovery could not even record a blocker for.
pub(crate) struct UnrecordedOperation {
    pub specification_id: String,
    pub operation_id: String,
    pub diagnostic: String,
}

/// Startup recovery (design §4.3): classifies every reserved operation independently, then
/// resumes staging removal of settled operations. A failure of one operation becomes its
/// `Unobservable` blocker; only a failure to record even that is returned, per operation.
pub(super) fn recover_at_startup(
    store: &Store,
) -> Result<Vec<UnrecordedOperation>, WorkbenchError> {
    let reserved = reservations(store, None)?;
    let mut unrecorded = Vec::new();
    for (specification_id, operation_id) in reserved {
        let Err(error) = recover_reserved(store, &operation_id, true) else {
            continue;
        };
        let cause = format!("Recovery could not classify this operation: {error}. ");
        if let Err(record) = block_by_id(store, &operation_id, &cause) {
            unrecorded.push(UnrecordedOperation {
                specification_id,
                operation_id,
                diagnostic: format!("{error} The blocker could not be recorded: {record}."),
            });
        }
    }
    for operation_id in cleanup_candidates(store, None)? {
        if let Err(error) = resume_cleanup(store, &operation_id) {
            // The settled outcome stands; the cleanup diagnostic could not be saved either.
            eprintln!(
                "Peer Spec: staging cleanup of source operation {operation_id} could not record its state: {error}"
            );
        }
    }
    Ok(unrecorded)
}

/// `recover_source_review`: re-observes this specification's blocked operations (never one in
/// flight) and retries staging removal that previously failed.
pub(super) fn recover_specification(
    store: &Store,
    specification_id: &str,
) -> Result<(), WorkbenchError> {
    for (_, operation_id) in reservations(store, Some(specification_id))? {
        recover_reserved(store, &operation_id, false)?;
    }
    for operation_id in cleanup_candidates(store, Some(specification_id))? {
        resume_cleanup(store, &operation_id)?;
    }
    Ok(())
}

fn reservations(
    store: &Store,
    specification_id: Option<&str>,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT specification_id,operation_id FROM source_reservations WHERE (?1 IS NULL OR specification_id=?1) ORDER BY rowid",
    )?;
    let rows = query
        .query_map([specification_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Settled operations whose `Settled` row is missing. At runtime only those whose earlier attempt
/// recorded a diagnostic are retried, so a live application's own cleanup is never raced.
fn cleanup_candidates(
    store: &Store,
    specification_id: Option<&str>,
) -> Result<Vec<String>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT o.id FROM source_operations o WHERE (?1 IS NULL OR o.specification_id=?1)
         AND json_valid(o.journal)
         AND json_extract(o.journal,'$.status') IN ('Applied','Failed','Reverted')
         AND (?1 IS NULL OR json_extract(o.journal,'$.cleanup_diagnostic') IS NOT NULL)
         AND EXISTS(SELECT 1 FROM operation_steps s WHERE s.operation_id=o.id AND s.kind='SettleIntent')
         AND NOT EXISTS(SELECT 1 FROM operation_steps s WHERE s.operation_id=o.id AND s.kind='Settled')
         ORDER BY o.rowid",
    )?;
    let rows = query
        .query_map([specification_id], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn resume_cleanup(store: &Store, operation_id: &str) -> Result<(), WorkbenchError> {
    let mut operation = persistence::operation_by_id(&store.connection, operation_id)?;
    let journal = Journal::Held(store);
    let root = journal.root(&operation.specification_id);
    staging::cleanup(journal, &mut operation, root)
}

/// Classifies one reserved operation. At startup (`interrupted`) an operation still `Preparing`
/// was interrupted; at runtime it is in flight and left alone.
fn recover_reserved(
    store: &Store,
    operation_id: &str,
    interrupted: bool,
) -> Result<(), WorkbenchError> {
    let mut operation = persistence::operation_by_id(&store.connection, operation_id)?;
    match operation.status {
        SourceOperationStatus::Preparing if !interrupted => return Ok(()),
        SourceOperationStatus::Preparing | SourceOperationStatus::RecoveryRequired => {}
        _ => {
            return Err(WorkbenchError::RecoveryRequired(
                "A settled source operation still holds its reservation.".into(),
            ));
        }
    }
    let journal = Journal::Held(store);
    let proposal = match persistence::load(&store.connection, &operation.proposal_id) {
        Ok(proposal) => operation.application_proposal(&proposal),
        Err(error) => {
            return block(
                store,
                &mut operation,
                SourceRecoveryKind::Unobservable,
                format!(
                    "The proposal record is unreadable: {error}. Abandon (keep files) releases the specification without changing any file."
                ),
            );
        }
    };
    let steps = Steps::read(&store.connection, operation_id)?;
    let observed = observe(&operation, &steps, || {
        journal.root(&operation.specification_id)
    });
    let cause = if interrupted && operation.status == SourceOperationStatus::Preparing {
        "Source application was interrupted. "
    } else {
        ""
    };
    settle_observed(journal, &proposal, &mut operation, observed, cause)?;
    Ok(())
}

/// Records an `Unobservable` blocker for an operation whose classification failed.
fn block_by_id(store: &Store, operation_id: &str, cause: &str) -> Result<(), WorkbenchError> {
    let mut operation = persistence::operation_by_id(&store.connection, operation_id)?;
    block(
        store,
        &mut operation,
        SourceRecoveryKind::Unobservable,
        format!(
            "{cause}Abandon (keep files) releases the specification without changing any file."
        ),
    )
}

/// Resolves a blocked operation with a confirmed action (REQ-049.2). Returns its specification.
///
/// Abandon releases the reservation and keeps every file. Complete and Revert first mark the
/// operation in flight, then journal each exchange before performing it; a failure is classified
/// again, so the specification always ends settled or blocked with an action.
///
/// `interrupted` is true when this session could not record the operation's outcome (it stays
/// `Preparing` but is known not to be in flight); it then offers Abandon only.
pub(super) fn resolve(
    core: &CoreState,
    operation_id: &str,
    action: SourceRecoveryAction,
    interrupted: bool,
) -> Result<String, WorkbenchError> {
    let (mut operation, proposal) = {
        let state = core.writer()?;
        let store = &state.store;
        let specification_id: String = store
            .connection
            .query_row(
                "SELECT specification_id FROM source_reservations WHERE operation_id=?1",
                [operation_id],
                |row| row.get(0),
            )
            .map_err(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => WorkbenchError::Conflict(
                    "This source operation no longer needs a decision.".into(),
                ),
                error => error.into(),
            })?;
        let operation = match persistence::operation_by_id(&store.connection, operation_id) {
            Ok(operation) => operation,
            Err(error) if action == SourceRecoveryAction::Abandon => {
                abandon_unreadable(store, operation_id, &error)?;
                publish_recovery(&state, &specification_id)?;
                return Ok(specification_id);
            }
            Err(error) => return Err(error),
        };
        let kind = match (operation.status, operation.recovery) {
            (SourceOperationStatus::RecoveryRequired, Some(kind)) => kind,
            (SourceOperationStatus::Preparing, _) if interrupted => {
                SourceRecoveryKind::Unobservable
            }
            _ => {
                return Err(WorkbenchError::Conflict(
                    "This source operation is in progress or no longer needs a decision.".into(),
                ));
            }
        };
        if !kind.actions().contains(&action) {
            return Err(WorkbenchError::InvalidInput(
                "This recovery action is not available for this operation.".into(),
            ));
        }
        let mut operation = operation;
        if action == SourceRecoveryAction::Abandon {
            settle(
                store,
                &mut operation,
                SourceOperationStatus::Abandoned,
                "Abandoned by the user. Every file, including the private staging directory, was kept as found.".into(),
            )?;
            publish_recovery(&state, &specification_id)?;
            return Ok(specification_id);
        }
        let proposal = persistence::load(&store.connection, &operation.proposal_id)?;
        // In flight: concurrent resolve attempts and runtime recovery leave it alone.
        operation.status = SourceOperationStatus::Preparing;
        persistence::save_operation(store, &operation)?;
        operation.status = SourceOperationStatus::RecoveryRequired;
        let proposal = operation.application_proposal(&proposal);
        (operation, proposal)
    };
    let journal = Journal::Shared(core);
    // Abandon settled above.
    let result = if action == SourceRecoveryAction::Complete {
        complete(journal, &proposal, &mut operation)
    } else {
        revert(journal, &mut operation)
    };
    let specification_id = operation.specification_id.clone();
    match result {
        Ok(()) => {
            publish_outcome(core, &proposal, &operation)?;
            Ok(specification_id)
        }
        Err(error) => match settle_failure(
            core,
            &proposal,
            &mut operation,
            error,
            BlockedError::Primary,
        )? {
            Application::Applied => Ok(specification_id),
            Application::Failed(error) => Err(error),
        },
    }
}

/// Installs every file that is not yet exchanged, then settles `Applied`. A file that changed
/// since review refuses Complete before anything else is exchanged.
fn complete(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, operation, &steps)?;
    let mut pending = Vec::new();
    for exchange in &operation.exchanges {
        let attempted = steps.has(StepKind::SwapIntent, Some(&exchange.relative_path));
        if attempted
            && matches!(
                exchange_state(&staging, exchange, &steps)?,
                ExchangeState::Exchanged
            )
        {
            continue;
        }
        let replacement = replacement(operation, &exchange.relative_path)?;
        let before = before_entry(proposal, &exchange.relative_path)?;
        let (parent, name) = parent(&root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(format!(
                "The parent folder of {} was replaced. Choose Revert or Abandon.",
                exchange.relative_path
            )));
        }
        require_file(&parent, &name, &before.identity, &replacement.before_digest).map_err(
            |_| {
                WorkbenchError::Conflict(format!(
                    "{} changed since it was reviewed. Choose Revert or Abandon.",
                    exchange.relative_path
                ))
            },
        )?;
        require_file(
            &staging,
            &exchange.stage_name,
            &staged_identity(&steps, exchange)?,
            &replacement.after_digest,
        )?;
        pending.push((exchange.clone(), parent, name));
    }
    for (exchange, parent, name) in &pending {
        swap(
            journal,
            operation,
            exchange,
            parent,
            name,
            &staging,
            StepKind::SwapIntent,
        )?;
    }
    let steps = journal.steps(&operation.id)?;
    let note = match observe(operation, &steps, || Ok(root.try_clone()?)) {
        Observed::Installed => None,
        Observed::Partial(detail) => Some(format!("Completed by the user. {detail}")),
        Observed::NothingInstalled | Observed::Unobservable(_) => {
            return Err(WorkbenchError::RecoveryRequired(
                "The completed files could not be observed.".into(),
            ));
        }
    };
    journal.with_store(|store| finalize(store, proposal, operation, note))?;
    staging::cleanup(journal, operation, Ok(root))
}

/// Swaps every exchanged file back with its displaced original, then settles `Reverted`. A file
/// edited after installation refuses Revert before anything is swapped back.
fn revert(journal: Journal<'_>, operation: &mut SourceOperation) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, operation, &steps)?;
    let mut installed = Vec::new();
    for exchange in &operation.exchanges {
        if !steps.has(StepKind::SwapIntent, Some(&exchange.relative_path))
            || matches!(
                exchange_state(&staging, exchange, &steps)?,
                ExchangeState::NotExchanged
            )
        {
            continue;
        }
        let replacement = replacement(operation, &exchange.relative_path)?;
        let (parent, name) = parent(&root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(format!(
                "The parent folder of {} was replaced. Choose Complete or Abandon.",
                exchange.relative_path
            )));
        }
        require_file(
            &parent,
            &name,
            &staged_identity(&steps, exchange)?,
            &replacement.after_digest,
        )
        .map_err(|_| {
            WorkbenchError::Conflict(format!(
                "{} was edited after it was installed. Choose Complete or Abandon.",
                exchange.relative_path
            ))
        })?;
        installed.push((exchange.clone(), parent, name));
    }
    for (exchange, parent, name) in &installed {
        swap(
            journal,
            operation,
            exchange,
            parent,
            name,
            &staging,
            StepKind::RevertIntent,
        )?;
    }
    journal.with_store(|store| {
        settle(
            store,
            operation,
            SourceOperationStatus::Reverted,
            "Reverted by the user: every installed file was swapped back to the file it displaced. Request a new proposal version before retrying.".into(),
        )
    })?;
    staging::cleanup(journal, operation, Ok(root))
}

/// Abandons an operation whose record cannot be read: the settle rows and the reservation
/// release commit together; the proposal is marked conflicted by its identity column.
fn abandon_unreadable(
    store: &Store,
    operation_id: &str,
    error: &WorkbenchError,
) -> Result<(), WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    for kind in [StepKind::SettleIntent, StepKind::Settled] {
        crate::journal::record(
            &transaction,
            &store.directory,
            operation_id,
            kind,
            None,
            &Observation::outcome("Abandoned"),
        )?;
    }
    transaction.execute(
        "UPDATE proposals SET status=?2 WHERE id=(SELECT proposal_id FROM source_operations WHERE id=?1)",
        params![operation_id, serde_json::to_string(&ProposalStatus::Conflicted)?],
    )?;
    transaction.execute(
        "DELETE FROM source_reservations WHERE operation_id=?1",
        [operation_id],
    )?;
    transaction.commit()?;
    eprintln!(
        "Peer Spec: abandoned source operation {operation_id} whose record is unreadable: {error}"
    );
    Ok(())
}

/// Retains the current bytes of the affected files only (absent files are recorded as absent)
/// as the first stable conflict comparison. Files are read and objects installed before the one
/// database step.
fn record_conflict_evidence(
    core: &CoreState,
    proposal: &Proposal,
    root_path: &str,
) -> Result<(), WorkbenchError> {
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    let mut current = Vec::new();
    for replacement in &proposal.replacements {
        let relative = files::relative_path(&replacement.relative_path)?;
        let file = match files::read_verified_file_with_cancellation(
            &root,
            &relative,
            files::ASSET_LIMIT,
            &Cancellation::new(),
        ) {
            Ok(file) => file,
            Err(WorkbenchError::NotFound(_)) => continue,
            Err(error) => return Err(error),
        };
        let digest = files::digest(&file.bytes);
        core.objects().install(&digest, &file.bytes)?;
        current.push(SourceEntry {
            relative_path: replacement.relative_path.clone(),
            digest,
            identity: file.identity,
            size: file.bytes.len(),
        });
    }
    let inventory = serde_json::to_string(&current)?;
    core.writer()?.store.connection.execute(
        "INSERT OR IGNORE INTO proposal_conflicts(proposal_id,inventory) VALUES(?1,?2)",
        params![proposal.summary.proposal_id, inventory],
    )?;
    Ok(())
}

/// Marks the proposal conflicted, then retains the affected files' current bytes. The decision
/// commits even when retention fails; that failure is returned for the caller to append to its
/// primary error.
pub(super) fn record_conflict(
    core: &CoreState,
    proposal: &Proposal,
    root_path: &str,
) -> Result<(), WorkbenchError> {
    persistence::set_status(
        &core.writer()?.store,
        &proposal.summary.proposal_id,
        ProposalStatus::Conflicted,
    )?;
    record_conflict_evidence(core, proposal, root_path)
}

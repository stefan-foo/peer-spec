//! Checked source replacement uses descriptor-relative atomic exchange and a durable journal.
//! Displaced files remain private until durable completion permits verified staging cleanup.
use super::{persistence, preview, staging, types::*};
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

/// Where source-operation steps record their journal.
///
/// Recovery runs while its caller already holds the writer (`Held`). Live application never holds
/// the writer across file writes: each journal step enters the shared writer for one short
/// section (`Shared`), and the durable source reservation fences the specification in between.
#[derive(Clone, Copy)]
pub(super) enum Journal<'a> {
    Held(&'a Store),
    Shared(&'a CoreState),
}

impl Journal<'_> {
    /// Runs one short database step with the store.
    pub(super) fn with_store<T>(
        self,
        step: impl FnOnce(&Store) -> Result<T, WorkbenchError>,
    ) -> Result<T, WorkbenchError> {
        match self {
            Self::Held(store) => step(store),
            Self::Shared(core) => step(&core.writer()?.store),
        }
    }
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
}

/// Complete inventory reads are repeated before publication, rejecting partial or changing captures.
fn inventory(root: &File) -> Result<Vec<SourceEntry>, WorkbenchError> {
    let cancellation = Cancellation::new();
    let mut result = Vec::new();
    let mut total = 0usize;
    for entry in files::inventory_with_cancellation(root, &cancellation)? {
        let bytes = files::read_verified_file_with_cancellation(
            root,
            &files::relative_path(&entry.relative)?,
            files::ASSET_LIMIT,
            &cancellation,
        )?;
        total = total
            .checked_add(bytes.bytes.len())
            .ok_or_else(|| WorkbenchError::Limit("Source inventory overflow.".into()))?;
        if total as u64 > files::INVENTORY_BYTES {
            return Err(WorkbenchError::Limit(
                "The source inventory exceeds 200 MiB.".into(),
            ));
        }
        result.push(SourceEntry {
            relative_path: entry.relative,
            digest: files::digest(&bytes.bytes),
            identity: bytes.identity,
            size: bytes.bytes.len(),
        });
    }
    Ok(result)
}
fn stable_inventory(root: &File) -> Result<Vec<SourceEntry>, WorkbenchError> {
    let first = inventory(root)?;
    if first != inventory(root)? {
        return Err(WorkbenchError::Conflict(
            "Source changed while verifying the complete inventory.".into(),
        ));
    }
    Ok(first)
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
pub(super) fn apply(
    core: &CoreState,
    preview: &preview::PreparedPreview,
    root_path: &str,
) -> Result<(), WorkbenchError> {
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
        root_path: root_path.into(),
        exchanges: Vec::new(),
        status: SourceOperationStatus::Preparing,
        diagnostic: None,
        staging_directory_identity: None,
        cleanup_complete: false,
        cleanup_diagnostic: None,
        remaining: Some(preview.remaining.clone()),
        accepted_block_count: preview.accepted_block_count,
        application: Some(SourceApplication {
            inventory: proposal.inventory.clone(),
            replacements: proposal.replacements.clone(),
        }),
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
            stage_identity: None,
            cleaned: false,
        });
    }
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
    transaction.execute("INSERT INTO source_operations(id,proposal_id,specification_id,journal) VALUES(?1,?2,?3,?4)",params![operation.id,operation.proposal_id,operation.specification_id,serde_json::to_string(&operation)?])?;
    transaction.execute(
        "INSERT INTO source_reservations(specification_id,operation_id) VALUES(?1,?2)",
        params![operation.specification_id, operation.id],
    )?;
    transaction.commit()?;
    drop(state);
    if let Err(error) = apply_prepared(journal, proposal, &root, &mut operation) {
        operation.status = SourceOperationStatus::RecoveryRequired;
        operation.diagnostic = Some(format!(
            "Source application stopped: {error}. Retained journal and displaced files require recovery."
        ));
        {
            let state = core.writer()?;
            persistence::save_operation(&state.store, &operation)?;
            state.publish(ChangeKind::RecoveryChanged {
                specification_id: operation.specification_id.clone(),
            })?;
        }
        retain_conflict(journal, proposal, &root, &stable_inventory(&root)?)?;
        return Err(WorkbenchError::RecoveryRequired(
            operation.diagnostic.clone().ok_or_else(|| {
                WorkbenchError::RecoveryRequired("Missing recovery diagnostic.".into())
            })?,
        ));
    }
    {
        let state = core.writer()?;
        finalize(&state.store, proposal, &mut operation)?;
        publish_applied(&state, proposal)?;
    }
    staging::cleanup(journal, proposal, &mut operation)
}

/// After the commit that finalized an application: announces each document whose saved bytes
/// changed, with the digest of its new bytes as the revision, and wakes the specification's
/// queue dispatcher, since the released source reservation and the proposal decision can make a
/// waiting job settle.
fn publish_applied(state: &WriterSection<'_>, proposal: &Proposal) -> Result<(), WorkbenchError> {
    let specification_id = &proposal.summary.specification_id;
    for replacement in proposal
        .replacements
        .iter()
        .filter(|replacement| replacement.before_digest != replacement.after_digest)
    {
        state.publish(ChangeKind::DocumentChanged {
            specification_id: specification_id.clone(),
            relative_path: replacement.relative_path.clone(),
            revision: replacement.after_digest.clone(),
        })?;
    }
    crate::agent::scheduling::publish_editing(state, specification_id)?;
    state.queue_wakeups().raise(specification_id);
    Ok(())
}

fn apply_prepared(
    journal: Journal<'_>,
    proposal: &Proposal,
    root: &File,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let staging = staging::create(journal, root, operation)?;
    for index in 0..operation.exchanges.len() {
        let exchange = &operation.exchanges[index];
        let (parent, name) = parent(root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent directory changed.".into(),
            ));
        }
        let source = files::open_child(&parent, &name, false)?;
        let mode = source.metadata()?.permissions().mode() & 0o777;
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
        stage.write_all(&persistence::object(
            journal.directory(),
            &proposal.replacements[index].after_digest,
        )?)?;
        stage.set_permissions(std::fs::Permissions::from_mode(mode))?;
        stage.sync_all()?;
        staging.sync_all()?;
        operation.exchanges[index].stage_identity = Some(files::identity(&stage)?);
        journal.save(operation)?;
    }
    if operation_inventory(root, proposal, operation)? != proposal.inventory {
        return Err(WorkbenchError::Conflict(
            "Source changed during proposal preparation.".into(),
        ));
    }
    for index in 0..operation.exchanges.len() {
        let exchange = &operation.exchanges[index];
        let replacement = &proposal.replacements[index];
        let staging = staging::directory(root, operation)?;
        files::open_root(
            Path::new(&operation.root_path),
            Some(&proposal.root_identity),
        )?;
        let (parent, name) = parent(root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent directory was replaced.".into(),
            ));
        }
        let before = proposal
            .inventory
            .iter()
            .find(|entry| entry.relative_path == exchange.relative_path)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("Source journal has no before evidence.".into())
            })?;
        require_file(&parent, &name, &before.identity, &replacement.before_digest)?;
        let stage_identity = exchange.stage_identity.as_deref().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Source staging identity was not journalled.".into())
        })?;
        require_file(
            &staging,
            &exchange.stage_name,
            stage_identity,
            &replacement.after_digest,
        )?;
        #[cfg(test)]
        BEFORE_EXCHANGE.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        exchange_names(&parent, &name, &staging, &exchange.stage_name)?;
        #[cfg(test)]
        AFTER_EXCHANGE.with(|hook| {
            if let Some(hook) = hook.borrow_mut().take() {
                hook();
            }
        });
        parent.sync_all()?;
        staging.sync_all()?;
        // Exchange retains a racing editor's displaced file. Never unlink or blindly swap it back.
        require_file(
            &staging,
            &exchange.stage_name,
            &before.identity,
            &replacement.before_digest,
        )?;
        require_file(&parent, &name, stage_identity, &replacement.after_digest)?;
    }
    require_after(proposal, root, operation)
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
fn require_after(
    proposal: &Proposal,
    root: &File,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    files::open_root(
        Path::new(&operation.root_path),
        Some(&proposal.root_identity),
    )?;
    if operation.exchanges.len() != proposal.replacements.len() {
        return Err(WorkbenchError::RecoveryRequired(
            "Source journal has an incomplete exchange group.".into(),
        ));
    }
    let mut expected = proposal.inventory.clone();
    for (replacement, exchange) in proposal.replacements.iter().zip(&operation.exchanges) {
        if replacement.relative_path != exchange.relative_path {
            return Err(WorkbenchError::RecoveryRequired(
                "Source journal paths differ from the reviewed group.".into(),
            ));
        }
        let entry = expected
            .iter_mut()
            .find(|entry| entry.relative_path == replacement.relative_path)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("Source journal has no expected entry.".into())
            })?;
        entry.digest = replacement.after_digest.clone();
        entry.identity = exchange.stage_identity.clone().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Missing journalled after identity.".into())
        })?;
        entry.size = files::read_verified_with_cancellation(
            root,
            &files::relative_path(&replacement.relative_path)?,
            files::TEXT_LIMIT,
            &Cancellation::new(),
        )?
        .len();
        let (parent, _) = parent(root, &exchange.relative_path)?;
        if files::identity(&parent)? != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent changed during application.".into(),
            ));
        }
        let before = proposal
            .inventory
            .iter()
            .find(|entry| entry.relative_path == replacement.relative_path)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("Missing displaced source evidence.".into())
            })?;
        let staging = staging::directory(root, operation)?;
        require_file(
            &staging,
            &exchange.stage_name,
            &before.identity,
            &replacement.before_digest,
        )?;
    }
    if operation_inventory(root, proposal, operation)? != expected {
        return Err(WorkbenchError::Conflict(
            "An affected file differs from the journalled after state.".into(),
        ));
    }
    Ok(())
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

fn finalize(
    store: &Store,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let transaction = store.connection.unchecked_transaction()?;
    operation.status = SourceOperationStatus::Applied;
    operation.diagnostic = None;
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
    Ok(())
}

/// Observation distinguishes verified terminal source states from evidence that must remain reserved.
/// It never writes the journal, proposal status, reservation, or retained conflict objects.
enum RecoveryOutcome {
    Applied,
    Failed,
    Conflict(Vec<SourceEntry>),
}

pub(super) fn recover(store: &Store, specification_id: Option<&str>) -> Result<(), WorkbenchError> {
    let mut query = store.connection.prepare("SELECT o.proposal_id FROM source_reservations r JOIN source_operations o ON o.id=r.operation_id WHERE (?1 IS NULL OR o.specification_id=?1)")?;
    let ids = query
        .query_map([specification_id], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for id in ids {
        let proposal = persistence::load(&store.connection, &id)?;
        let mut operation = persistence::operation(&store.connection, &id)?.ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A source reservation lost its journal.".into())
        })?;
        let proposal = operation.application_proposal(&proposal);
        if let Err(error) = recover_operation(store, &proposal, &mut operation) {
            record_recovery_required(store, &mut operation, error)?;
        }
    }
    staging::resume_cleanup(store, specification_id)
}

/// Observes and settles one operation while retaining the verified root descriptor for conflict capture.
fn recover_operation(
    store: &Store,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    // Source locators may be repaired independently; identity is always the retained capability.
    let path: String = store.connection.query_row(
        "SELECT path FROM specifications WHERE id=?1",
        [&proposal.summary.specification_id],
        |r| r.get(0),
    )?;
    let root = files::open_root(Path::new(&path), Some(&proposal.root_identity))?;
    operation.root_path = path;
    let outcome = observe_recovery(store, proposal, operation, &root)?;
    settle_recovery(store, proposal, operation, &root, outcome)
}

fn observe_recovery(
    store: &Store,
    proposal: &Proposal,
    operation: &SourceOperation,
    root: &File,
) -> Result<RecoveryOutcome, WorkbenchError> {
    for replacement in &proposal.replacements {
        persistence::object(&store.directory, &replacement.before_digest)?;
        persistence::object(&store.directory, &replacement.after_digest)?;
    }
    if require_after(proposal, root, operation).is_ok() {
        return Ok(RecoveryOutcome::Applied);
    }
    let current = operation_inventory(root, proposal, operation)?;
    if current == proposal.inventory {
        return Ok(RecoveryOutcome::Failed);
    }
    Ok(RecoveryOutcome::Conflict(stable_inventory(root)?))
}

/// Commits one observed outcome, keeping the operation journal, proposal decision, and reservation aligned.
fn settle_recovery(
    store: &Store,
    proposal: &Proposal,
    operation: &mut SourceOperation,
    root: &File,
    outcome: RecoveryOutcome,
) -> Result<(), WorkbenchError> {
    match outcome {
        RecoveryOutcome::Applied => finalize(store, proposal, operation),
        RecoveryOutcome::Failed => {
            let transaction = store.connection.unchecked_transaction()?;
            operation.status = SourceOperationStatus::Failed;
            operation.diagnostic = Some("The journalled original files remain unchanged. This attempt applied no source result; request a new proposal version before retrying.".into());
            persistence::save_operation(store, operation)?;
            persistence::set_status(
                store,
                &proposal.summary.proposal_id,
                ProposalStatus::Conflicted,
            )?;
            transaction.execute(
                "DELETE FROM source_reservations WHERE operation_id=?1",
                [&operation.id],
            )?;
            transaction.commit().map_err(Into::into)
        }
        RecoveryOutcome::Conflict(current_inventory) => {
            retain_conflict(Journal::Held(store), proposal, root, &current_inventory)?;
            Err(WorkbenchError::RecoveryRequired(
                "The source is mixed or differs from both retained inventories.".into(),
            ))
        }
    }
}

/// Records every failed observation or settlement without releasing the source reservation.
fn record_recovery_required(
    store: &Store,
    operation: &mut SourceOperation,
    error: WorkbenchError,
) -> Result<(), WorkbenchError> {
    operation.status = SourceOperationStatus::RecoveryRequired;
    operation.diagnostic = Some(format!(
        "Recovery requires review: {error}. No file was overwritten."
    ));
    persistence::save_operation(store, operation)
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_EXCHANGE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    pub(super) static AFTER_EXCHANGE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// Installs the first stable current comparison before marking source evidence conflicted.
/// Files are read and objects installed before the one database step.
fn retain_conflict(
    journal: Journal<'_>,
    proposal: &Proposal,
    root: &File,
    current: &[SourceEntry],
) -> Result<(), WorkbenchError> {
    for entry in current {
        let bytes = files::read_verified_file_with_cancellation(
            root,
            &files::relative_path(&entry.relative_path)?,
            files::ASSET_LIMIT,
            &Cancellation::new(),
        )?;
        if bytes.identity != entry.identity || files::digest(&bytes.bytes) != entry.digest {
            return Err(WorkbenchError::Conflict(
                "Source changed while retaining conflict evidence.".into(),
            ));
        }
        journal.objects().install(&entry.digest, &bytes.bytes)?;
    }
    if stable_inventory(root)? != current {
        return Err(WorkbenchError::Conflict(
            "Source changed while retaining the complete conflict inventory.".into(),
        ));
    }
    let inventory = serde_json::to_string(current)?;
    journal.with_store(|store| {
        store.connection.execute(
            "INSERT OR IGNORE INTO proposal_conflicts(proposal_id,inventory) VALUES(?1,?2)",
            params![proposal.summary.proposal_id, inventory],
        )?;
        Ok(())
    })
}

/// Legacy operations retain their full-inventory checks; new operations own only affected files.
fn operation_inventory(
    root: &File,
    proposal: &Proposal,
    operation: &SourceOperation,
) -> Result<Vec<SourceEntry>, WorkbenchError> {
    if operation.application.is_some() {
        preview::target_inventory(root, proposal)
    } else {
        stable_inventory(root)
    }
}

/// Retains the current inventory as conflict evidence and marks the proposal conflicted. Source
/// files are read without the writer; the two database steps are short sections.
pub(super) fn record_conflict(
    core: &CoreState,
    proposal: &Proposal,
    root_path: &str,
) -> Result<(), WorkbenchError> {
    let journal = Journal::Shared(core);
    let root = files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
    retain_conflict(journal, proposal, &root, &stable_inventory(&root)?)?;
    journal.with_store(|store| {
        persistence::set_status(
            store,
            &proposal.summary.proposal_id,
            ProposalStatus::Conflicted,
        )
    })
}

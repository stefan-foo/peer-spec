//! Checked source replacement with descriptor-relative atomic exchange (or, without one, a
//! move-aside then install) and journaled steps (design §4.1–4.2, REQ-049).
//!
//! Every filesystem step of an application is preceded by a durable `operation_steps` intent row
//! and followed by a completion row with the identity it observed (see `crate::journal`):
//! `Reserved` (with the reservation), `StagingIntent`/`StagingCreated`, per file
//! `StageIntent`/`Staged`, per file `SwapIntent`/`Swapped`, `Verified`, then
//! `SettleIntent`/`Settled` around staging removal. The user's Revert action adds
//! `RevertIntent`/`Reverted`.
//!
//! Where the platform has no atomic exchange ([`SourceReplacement::MoveAsideThenInstall`],
//! Windows; ADR-003, SPEC-008 design §4.5), each file's swap pair is replaced by two no-replace
//! renames: `OriginalMoveIntent`/`OriginalMoved` moves the target to its original slot
//! `.peer-spec/<operation>/original-<index>` (step 4a), then `InstallIntent`/`Installed` moves the
//! stage to the target name (step 4b). Revert journals `RevertIntent`, moves an installed file
//! back to its stage name and the original back to the target name, then `Reverted`. A crash
//! between two renames leaves an observable state that the same classification covers.
//!
//! Classification (recovery, a failed live application and a failed resolve action share it):
//!
//! | Observation | Outcome |
//! |---|---|
//! | no file was changed (no replacement started, or every stage still holds its staged file and no original was moved aside) | settle `Failed`, remove staging, release the reservation — whatever later edits did to the targets |
//! | every file installed and verified | settle `Applied`, remove staging, release |
//! | some files installed or moved aside, or an installed file no longer verifies | `RecoveryRequired` (partially applied): Complete, Revert, Abandon |
//! | staging or the specification cannot be observed, or a record is unreadable | `RecoveryRequired` (unobservable): Abandon only |
//!
//! Evidence is the before bytes already retained as objects and the stage files; nothing copies
//! the whole specification (REQ-049.6). Displaced files remain private until verified cleanup.
use super::{persistence, preview, staging, types::*};
use crate::journal::{Observation, StepKind, Steps};
use crate::platform::{self, SourceReplacement};
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, ChangeKind, CoreState, WorkbenchError, WriterSection, files, storage::Store,
};
use rusqlite::params;
use std::fs::File;
use std::io::Write;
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
    let path = SpecPath::parse(relative)?;
    let parent = match path.parent() {
        Some(folder) => files::open_relative(root, &folder, true)?,
        None => root.try_clone()?,
    };
    Ok((parent, path.file_name().to_owned()))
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
        let source =
            files::open_relative(&root, &SpecPath::parse(&replacement.relative_path)?, false)?;
        if platform::link_count(&source)? != 1 {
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
        let mode = platform::access_mode(&source.metadata()?);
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

        // The exclusive create refuses collisions with the private name.
        let mut stage =
            platform::create_new_child_file(&staging, exchange.stage_name.as_ref(), mode)?;
        stage.write_all(&bytes)?;
        platform::set_file_access_mode(&stage, mode)?;
        stage.sync_all()?;
        platform::sync_directory(&staging)?;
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
    for (index, (exchange, replacement)) in operation
        .exchanges
        .iter()
        .zip(&proposal.replacements)
        .enumerate()
    {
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
        match platform::SOURCE_REPLACEMENT {
            SourceReplacement::Exchange => {
                swap(
                    journal,
                    operation,
                    exchange,
                    &parent,
                    &name,
                    &staging,
                    StepKind::SwapIntent,
                )?;
                // Exchange retains a racing editor's displaced file. Never unlink or blindly swap
                // it back.
                require_file(
                    &staging,
                    &exchange.stage_name,
                    &before.identity,
                    &replacement.before_digest,
                )?;
            }
            SourceReplacement::MoveAsideThenInstall => {
                let original = staging::original_name(index);
                move_original(
                    journal, operation, exchange, &parent, &name, &staging, &original,
                )?;
                install(journal, operation, exchange, &parent, &name, &staging)?;
                // The moved original is retained; never unlink or blindly move it back.
                require_file(
                    &staging,
                    &original,
                    &before.identity,
                    &replacement.before_digest,
                )?;
            }
        }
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
    platform::sync_directory(parent)?;
    platform::sync_directory(staging)?;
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

/// Step 4a of the move-aside path (SPEC-008 design §4.5): journals `OriginalMoveIntent` with the
/// original slot, moves the target into that slot without replacing, and journals `OriginalMoved`
/// with the moved file's identity. A sharing violation that outlasts the platform's retries means
/// nothing moved and is a typed conflict.
fn move_original(
    journal: Journal<'_>,
    operation: &SourceOperation,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    original: &str,
) -> Result<(), WorkbenchError> {
    journal.record(
        &operation.id,
        StepKind::OriginalMoveIntent,
        Some(&exchange.relative_path),
        &Observation {
            original_name: Some(original.to_owned()),
            ..Observation::default()
        },
    )?;
    // Both single-component names are relative to held, verified directory handles.
    platform::rename_no_replace(parent, name.as_ref(), staging, original.as_ref()).map_err(
        |error| {
            if platform::is_sharing_violation(&error) {
                WorkbenchError::Conflict(format!(
                    "{} is open in another program that prevents moving it. Close it there and accept again.",
                    exchange.relative_path
                ))
            } else {
                error.into()
            }
        },
    )?;
    platform::sync_directory(parent)?;
    platform::sync_directory(staging)?;
    let moved = files::identity(&files::open_child(staging, original, false)?)?;
    journal.record(
        &operation.id,
        StepKind::OriginalMoved,
        Some(&exchange.relative_path),
        &Observation::identity(moved),
    )
}

/// Step 4b of the move-aside path: journals `InstallIntent`, moves the stage to the target name
/// without replacing, and journals `Installed` with the installed identity. An entry that
/// appeared at the target name in between is kept, and the install fails as a conflict.
fn install(
    journal: Journal<'_>,
    operation: &SourceOperation,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
) -> Result<(), WorkbenchError> {
    journal.record(
        &operation.id,
        StepKind::InstallIntent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    platform::rename_no_replace(staging, exchange.stage_name.as_ref(), parent, name.as_ref())
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                WorkbenchError::Conflict(format!(
                    "{} was created again by another program while it was being replaced; both files are kept.",
                    exchange.relative_path
                ))
            } else {
                error.into()
            }
        })?;
    platform::sync_directory(staging)?;
    platform::sync_directory(parent)?;
    // The stage was created in the owner-only staging directory; once installed it takes the
    // access of the folder it now belongs to.
    platform::inherit_access(parent, name.as_ref())?;
    let installed = files::identity(&files::open_child(parent, name, false)?)?;
    journal.record(
        &operation.id,
        StepKind::Installed,
        Some(&exchange.relative_path),
        &Observation::identity(installed),
    )
}

/// Reverts one file on the move-aside path under `RevertIntent`/`Reverted`: an installed file
/// moves back to its stage name, then the original moves back from its slot to the target name.
/// Both renames refuse to replace; a crash between them leaves the moved-aside state, which
/// recovery classifies like any other.
#[expect(
    clippy::too_many_arguments,
    reason = "one explicit step over the held directories"
)]
fn restore_original(
    journal: Journal<'_>,
    operation: &SourceOperation,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    original: &str,
    installed: bool,
) -> Result<(), WorkbenchError> {
    journal.record(
        &operation.id,
        StepKind::RevertIntent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    if installed {
        platform::rename_no_replace(parent, name.as_ref(), staging, exchange.stage_name.as_ref())?;
        platform::sync_directory(parent)?;
        platform::sync_directory(staging)?;
    }
    platform::rename_no_replace(staging, original.as_ref(), parent, name.as_ref())?;
    platform::sync_directory(staging)?;
    platform::sync_directory(parent)?;
    let target = files::identity(&files::open_child(parent, name, false)?)?;
    let displaced = files::identity(&files::open_child(staging, &exchange.stage_name, false)?)?;
    journal.record(
        &operation.id,
        StepKind::Reverted,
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
        &SpecPath::name(name)?,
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

/// The atomic exchange preserves both names and their bytes, including an external race.
fn exchange_names(
    parent: &File,
    source: &str,
    staging: &File,
    stage: &str,
) -> Result<(), WorkbenchError> {
    // Both single-component names are relative to held, verified directory descriptors; the
    // platform refuses a name with a NUL byte as invalid input.
    platform::exchange(parent, source.as_ref(), staging, stage.as_ref())?;
    Ok(())
}

/// What an observation of one operation's files found.
enum Observed {
    NothingInstalled,
    Installed,
    Partial(String),
    Unobservable(String),
}

/// Where one file's replacement stands, observed from the private staging directory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExchangeState {
    /// The target was not changed: the stage name still holds the staged file.
    NotExchanged,
    /// The staged file was installed at the target name.
    Exchanged,
    /// Move-aside path only: the original is in its slot and the stage is not installed, so the
    /// target name holds nothing the operation put there.
    MovedAside,
}

/// Whether the replacement of `exchange` was started: its first journaled filesystem step
/// (`SwapIntent`, or `OriginalMoveIntent` on the move-aside path) exists.
fn replacement_attempted(steps: &Steps, exchange: &Exchange) -> bool {
    let intent = match platform::SOURCE_REPLACEMENT {
        SourceReplacement::Exchange => StepKind::SwapIntent,
        SourceReplacement::MoveAsideThenInstall => StepKind::OriginalMoveIntent,
    };
    steps.has(intent, Some(&exchange.relative_path))
}

/// The state of an attempted replacement, or `NotExchanged` for one never attempted.
fn replacement_state(
    staging: &File,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<ExchangeState, WorkbenchError> {
    if !replacement_attempted(steps, exchange) {
        return Ok(ExchangeState::NotExchanged);
    }
    match platform::SOURCE_REPLACEMENT {
        SourceReplacement::Exchange => exchange_state(staging, exchange, steps),
        SourceReplacement::MoveAsideThenInstall => move_aside_state(staging, exchange, steps),
    }
}

/// The staging entry that holds the original once a file is installed: the stage name after an
/// exchange, or the journaled original slot on the move-aside path.
fn original_entry(exchange: &Exchange, steps: &Steps) -> Result<String, WorkbenchError> {
    match platform::SOURCE_REPLACEMENT {
        SourceReplacement::Exchange => Ok(exchange.stage_name.clone()),
        SourceReplacement::MoveAsideThenInstall => original_slot(steps, exchange),
    }
}

/// The original slot journaled by the last `OriginalMoveIntent` of `exchange`.
fn original_slot(steps: &Steps, exchange: &Exchange) -> Result<String, WorkbenchError> {
    steps
        .last(StepKind::OriginalMoveIntent, Some(&exchange.relative_path))
        .and_then(|step| step.observed.original_name.clone())
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(format!(
                "The original slot of {} was not journaled.",
                exchange.relative_path
            ))
        })
}

/// Classifies an operation from its steps and, when any replacement was attempted, from the
/// stage, original and target entries. An operation with no attempted replacement changed no
/// file and is classified without opening the specification (REQ-049.1).
fn observe(
    operation: &SourceOperation,
    steps: &Steps,
    root: impl FnOnce() -> Result<File, WorkbenchError>,
) -> Observed {
    let attempted = operation
        .exchanges
        .iter()
        .any(|exchange| replacement_attempted(steps, exchange));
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
    let mut moved = Vec::new();
    let mut pending = Vec::new();
    let mut unverified = Vec::new();
    for exchange in &operation.exchanges {
        let state = match replacement_state(&staging, exchange, steps) {
            Ok(state) => state,
            Err(error) => {
                return Observed::Unobservable(format!(
                    "{} cannot be classified: {error}",
                    exchange.relative_path
                ));
            }
        };
        match state {
            ExchangeState::NotExchanged => pending.push(exchange.relative_path.clone()),
            ExchangeState::MovedAside => moved.push(exchange.relative_path.clone()),
            ExchangeState::Exchanged => {
                if let Err(error) = verify_installed(&root, &staging, operation, exchange, steps) {
                    unverified.push(format!("{} ({error})", exchange.relative_path));
                }
                exchanged.push(exchange.relative_path.clone());
            }
        }
    }
    if exchanged.is_empty() && moved.is_empty() {
        return Observed::NothingInstalled;
    }
    if moved.is_empty() && pending.is_empty() && unverified.is_empty() {
        return Observed::Installed;
    }
    let mut diagnostic = String::from("The application stopped part way.");
    if !exchanged.is_empty() {
        diagnostic.push_str(&format!(" Installed: {}.", exchanged.join(", ")));
    }
    if !moved.is_empty() {
        diagnostic.push_str(&format!(
            " Moved aside and not installed (the original is kept in the private staging folder): {}.",
            moved.join(", ")
        ));
    }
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

/// Exchange path: an exchange moved the staged file to the target, so the stage name holds the
/// staged file exactly until the exchange happens (or after it is reverted). The private
/// directory is app-owned, so any other ordinary file there is the displaced original.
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

/// Move-aside path: the stage name holds the staged file until it is installed (or after it is
/// reverted), and the original slot holds the original from step 4a until it is moved back.
///
/// | Original slot | Stage name | State |
/// |---|---|---|
/// | empty | staged file | `NotExchanged` |
/// | a file | staged file | `MovedAside` |
/// | a file | empty | `Exchanged` |
/// | empty | empty | not classifiable |
fn move_aside_state(
    staging: &File,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<ExchangeState, WorkbenchError> {
    let staged = staged_identity(steps, exchange)?;
    let original = original_slot(steps, exchange)?;
    let staged_present = match ordinary_entry(staging, &exchange.stage_name)? {
        Some(entry) if files::identity(&entry)? == staged => true,
        Some(_) => {
            return Err(WorkbenchError::Conflict(
                "The stage entry holds a file this operation did not stage.".into(),
            ));
        }
        None => false,
    };
    let moved = ordinary_entry(staging, &original)?.is_some();
    match (moved, staged_present) {
        (false, true) => Ok(ExchangeState::NotExchanged),
        (true, true) => Ok(ExchangeState::MovedAside),
        (true, false) => Ok(ExchangeState::Exchanged),
        (false, false) => Err(WorkbenchError::Conflict(
            "Neither the staged file nor the original is in the private staging directory.".into(),
        )),
    }
}

/// Opens an existing ordinary file of the staging directory, or `None` when the name is absent.
fn ordinary_entry(staging: &File, name: &str) -> Result<Option<File>, WorkbenchError> {
    let entry = match files::open_child(staging, name, false) {
        Ok(entry) => entry,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !entry.metadata()?.is_file() {
        return Err(WorkbenchError::Conflict(format!(
            "The staging entry \"{name}\" is not an ordinary file."
        )));
    }
    Ok(Some(entry))
}

/// An installed file verifies when its parent is unchanged, the target holds the staged file with
/// the after bytes, and the original entry ([`original_entry`]) holds the original with the
/// before bytes.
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
        &original_entry(exchange, steps)?,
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
            if platform::SOURCE_REPLACEMENT == SourceReplacement::MoveAsideThenInstall {
                // A crash between an install and its access step left the installed file with
                // the staging directory's access.
                let root = journal.root(&operation.specification_id)?;
                for exchange in &operation.exchanges {
                    let (parent, name) = parent(&root, &exchange.relative_path)?;
                    platform::inherit_access(&parent, name.as_ref())?;
                }
            }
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
            SpecPath::parse(&entry.relative_path)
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
            // The code only: an error's text can name specification files and database rows.
            crate::diagnostics_log::warning(
                "review.recovery",
                format_args!(
                    "staging cleanup of source operation {operation_id} could not record its state ({}).",
                    error.code()
                ),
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

/// One file Complete still has to install.
struct PendingInstall {
    exchange: Exchange,
    /// Position in the operation's exchanges, which names its original slot.
    index: usize,
    parent: File,
    name: String,
    /// Move-aside path: the original already moved to its slot (step 4a is done).
    moved_aside: bool,
}

/// Installs every file that is not yet installed, then settles `Applied`. A file that changed
/// since review, or a target name that was recreated after its original moved aside, refuses
/// Complete before anything else changes.
fn complete(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, operation, &steps)?;
    let mut pending = Vec::new();
    for (index, exchange) in operation.exchanges.iter().enumerate() {
        let state = replacement_state(&staging, exchange, &steps)?;
        if state == ExchangeState::Exchanged {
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
        let moved_aside = state == ExchangeState::MovedAside;
        if moved_aside {
            require_absent(&parent, &name).map_err(|_| {
                WorkbenchError::Conflict(format!(
                    "{} was created again after its original was moved aside. Choose Abandon (keep files).",
                    exchange.relative_path
                ))
            })?;
            require_file(
                &staging,
                &original_slot(&steps, exchange)?,
                &before.identity,
                &replacement.before_digest,
            )?;
        } else {
            require_file(&parent, &name, &before.identity, &replacement.before_digest).map_err(
                |_| {
                    WorkbenchError::Conflict(format!(
                        "{} changed since it was reviewed. Choose Revert or Abandon.",
                        exchange.relative_path
                    ))
                },
            )?;
        }
        require_file(
            &staging,
            &exchange.stage_name,
            &staged_identity(&steps, exchange)?,
            &replacement.after_digest,
        )?;
        pending.push(PendingInstall {
            exchange: exchange.clone(),
            index,
            parent,
            name,
            moved_aside,
        });
    }
    for install_step in &pending {
        let PendingInstall {
            exchange,
            index,
            parent,
            name,
            moved_aside,
        } = install_step;
        match platform::SOURCE_REPLACEMENT {
            SourceReplacement::Exchange => swap(
                journal,
                operation,
                exchange,
                parent,
                name,
                &staging,
                StepKind::SwapIntent,
            )?,
            SourceReplacement::MoveAsideThenInstall => {
                if !moved_aside {
                    move_original(
                        journal,
                        operation,
                        exchange,
                        parent,
                        name,
                        &staging,
                        &staging::original_name(*index),
                    )?;
                }
                install(journal, operation, exchange, parent, name, &staging)?;
            }
        }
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

/// Fails unless `name` is absent from `parent`.
fn require_absent(parent: &File, name: &str) -> Result<(), WorkbenchError> {
    match files::open_child(parent, name, false) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err(WorkbenchError::Conflict(format!(
            "\"{name}\" exists where nothing was expected."
        ))),
    }
}

/// Puts every changed file back to the file it displaced, then settles `Reverted`. A file edited
/// after installation, or a target name recreated after its original moved aside, refuses
/// Revert before anything is put back.
fn revert(journal: Journal<'_>, operation: &mut SourceOperation) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, operation, &steps)?;
    let mut changed = Vec::new();
    for exchange in &operation.exchanges {
        let state = replacement_state(&staging, exchange, &steps)?;
        if state == ExchangeState::NotExchanged {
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
        if state == ExchangeState::MovedAside {
            require_absent(&parent, &name).map_err(|_| {
                WorkbenchError::Conflict(format!(
                    "{} was created again after its original was moved aside. Choose Abandon (keep files).",
                    exchange.relative_path
                ))
            })?;
        } else {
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
        }
        changed.push((exchange.clone(), parent, name, state));
    }
    for (exchange, parent, name, state) in &changed {
        match platform::SOURCE_REPLACEMENT {
            SourceReplacement::Exchange => swap(
                journal,
                operation,
                exchange,
                parent,
                name,
                &staging,
                StepKind::RevertIntent,
            )?,
            SourceReplacement::MoveAsideThenInstall => restore_original(
                journal,
                operation,
                exchange,
                parent,
                name,
                &staging,
                &original_slot(&steps, exchange)?,
                *state == ExchangeState::Exchanged,
            )?,
        }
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
    // The code only: a decoding error's text can quote the unreadable record.
    crate::diagnostics_log::warning(
        "review.recovery",
        format_args!(
            "abandoned source operation {operation_id} whose record is unreadable ({}).",
            error.code()
        ),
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
        let relative = SpecPath::parse(&replacement.relative_path)?;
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

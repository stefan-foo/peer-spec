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
//! Entry kinds (SPEC-016 DD-06, A4) reuse these steps on every platform, in the order `Deleted`,
//! `Modified`, `Added`: a `Deleted` file is moved aside into its original slot
//! (`OriginalMoveIntent`/`OriginalMoved`) and stays there until settlement removes the staging
//! folder; an `Added` file gets `Reserved {}` (absent at admission), `FolderIntent`/
//! `FolderCreated` for each missing parent folder, its stage, and `InstallIntent`/`Installed`.
//! Neither uses the platform's replacement strategy; Revert moves an installed `Added` file back
//! to its stage slot and a `Deleted` original back to its name. Created folders are never removed.
//!
//! Classification (recovery, a failed live application and a failed resolve action share it),
//! judging each file by its kind's expected end state:
//!
//! | Observation | Outcome |
//! |---|---|
//! | no file was changed (no replacement started, or every stage still holds its staged file and no original was moved aside; created folders do not count) | settle `Failed`, remove staging, release the reservation — whatever later edits did to the targets |
//! | every file installed (or, for `Deleted`, moved aside) and verified | settle `Applied`, remove staging, release |
//! | some files installed or moved aside, or a changed file no longer verifies | `RecoveryRequired` (partially applied): Complete, Revert, Abandon |
//! | staging or the specification cannot be observed, or a record is unreadable | `RecoveryRequired` (unobservable): Abandon only |
//!
//! Evidence is the before bytes already retained as objects and the stage files; nothing copies
//! the whole specification (REQ-049.6). Displaced files remain private until verified cleanup.
use super::{persistence, preview, staging, types::*};
use crate::agent::workspace::WorkspaceNote;
use crate::journal::{Observation, StepKind, Steps};
use crate::platform::{self, SourceReplacement};
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, ChangeKind, CoreState, WorkbenchError, WriterSection, files, storage::Store,
};
use rusqlite::{OptionalExtension, params};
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

pub(super) fn parent(root: &File, relative: &str) -> Result<(File, String), WorkbenchError> {
    let path = SpecPath::parse(relative)?;
    let parent = match path.parent() {
        Some(folder) => files::open_relative(root, &folder, true)?,
        None => root.try_clone()?,
    };
    Ok((parent, path.file_name().to_owned()))
}

/// The parent folder of `relative` when it exists; `None` when a folder on its path is missing.
fn existing_parent(root: &File, relative: &str) -> Result<Option<File>, WorkbenchError> {
    match parent(root, relative) {
        Ok((parent, _)) => Ok(Some(parent)),
        Err(WorkbenchError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Where a kind is installed in one operation: every `Deleted` file, then every `Modified` file,
/// then every `Added` file (REQ-104.3). Revert undoes them in the opposite order.
fn install_rank(kind: EntryKind) -> u8 {
    match kind {
        EntryKind::Deleted => 0,
        EntryKind::Modified => 1,
        EntryKind::Added => 2,
    }
}

/// The parent identity an exchange's checks compare: the one read before admission, or, for an
/// `Added` file whose parent did not exist then, the identity its `FolderCreated` row recorded.
fn parent_identity(exchange: &Exchange, steps: &Steps) -> Result<String, WorkbenchError> {
    if let Some(identity) = &exchange.parent_identity {
        return Ok(identity.clone());
    }
    let folder = SpecPath::parse(&exchange.relative_path)?.parent();
    folder
        .and_then(|folder| steps.last(StepKind::FolderCreated, Some(folder.as_str())))
        .and_then(|step| step.observed.identity.clone())
        .ok_or_else(|| {
            WorkbenchError::Conflict(format!(
                "The parent folder of {} was not created by this operation.",
                exchange.relative_path
            ))
        })
}

/// Opens the parent folder of a `Modified` or `Deleted` file and checks it is the folder read
/// before admission.
fn checked_parent(root: &File, exchange: &Exchange) -> Result<(File, String), WorkbenchError> {
    let (parent, name) = parent(root, &exchange.relative_path)?;
    if Some(files::identity(&parent)?) != exchange.parent_identity {
        return Err(WorkbenchError::Conflict(
            "A source parent directory was replaced.".into(),
        ));
    }
    Ok((parent, name))
}

/// Opens the parent folder of an `Added` file, creating each missing folder outermost first under
/// `FolderIntent`/`FolderCreated` (REQ-104.6), and checks its identity ([`parent_identity`]). A
/// folder that exists after an interrupted creation (its intent without a completion row) is this
/// operation's and gets its completion row now.
fn ensure_parent(
    journal: Journal<'_>,
    operation: &SourceOperation,
    root: &File,
    exchange: &Exchange,
) -> Result<(File, String), WorkbenchError> {
    let path = SpecPath::parse(&exchange.relative_path)?;
    let mut current = root.try_clone()?;
    if let Some(folder) = path.parent() {
        let steps = journal.steps(&operation.id)?;
        let mut walked: Option<SpecPath> = None;
        for name in folder.names() {
            let relative = match &walked {
                Some(walked) => walked.join(name)?,
                None => SpecPath::name(name)?,
            };
            let journaled = Some(relative.as_str());
            current = match files::open_child(&current, name, true) {
                Ok(directory) => {
                    if steps.has(StepKind::FolderIntent, journaled)
                        && !steps.has(StepKind::FolderCreated, journaled)
                    {
                        journal.record(
                            &operation.id,
                            StepKind::FolderCreated,
                            journaled,
                            &Observation::identity(files::identity(&directory)?),
                        )?;
                    }
                    directory
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    journal.record(
                        &operation.id,
                        StepKind::FolderIntent,
                        journaled,
                        &Observation::default(),
                    )?;
                    platform::create_child_directory(
                        &current,
                        name.as_ref(),
                        platform::AccessMode::SHARED_DIRECTORY,
                    )?;
                    platform::sync_directory(&current)?;
                    let directory = files::open_child(&current, name, true)?;
                    journal.record(
                        &operation.id,
                        StepKind::FolderCreated,
                        journaled,
                        &Observation::identity(files::identity(&directory)?),
                    )?;
                    directory
                }
                Err(error) => return Err(error.into()),
            };
            walked = Some(relative);
        }
    }
    let steps = journal.steps(&operation.id)?;
    if files::identity(&current)? != parent_identity(exchange, &steps)? {
        return Err(WorkbenchError::Conflict(
            "A source parent directory changed.".into(),
        ));
    }
    Ok((current, path.file_name().to_owned()))
}

/// The other half of a case-only rename: an exchange of the opposite whole-file kind whose path
/// names the same entry when letter case is ignored.
fn case_partner<'a>(operation: &'a SourceOperation, exchange: &Exchange) -> Option<&'a Exchange> {
    let partner_kind = match exchange.kind {
        EntryKind::Added => EntryKind::Deleted,
        EntryKind::Deleted => EntryKind::Added,
        EntryKind::Modified => return None,
    };
    let path = SpecPath::parse(&exchange.relative_path).ok()?;
    operation.exchanges.iter().find(|candidate| {
        candidate.kind == partner_kind
            && candidate.relative_path != exchange.relative_path
            && SpecPath::parse(&candidate.relative_path)
                .is_ok_and(|other| other.same_entry(&path, platform::NameCase::Insensitive))
    })
}

/// Fails unless `name` is absent from `parent` or is the file `allowed` (the other half of a
/// case-only rename, which the same name opens on a case-insensitive folder).
pub(super) fn require_absent_except(
    parent: &File,
    name: &str,
    allowed: Option<&str>,
) -> Result<(), WorkbenchError> {
    match files::open_child(parent, name, false) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(file)
            if allowed
                .is_some_and(|allowed| files::identity(&file).is_ok_and(|id| id == allowed)) =>
        {
            Ok(())
        }
        Ok(_) => Err(WorkbenchError::Conflict(format!(
            "\"{name}\" exists where nothing was expected."
        ))),
    }
}

/// The identity a `Deleted` target may still show: its case-only rename partner's installed file.
fn installed_partner(
    operation: &SourceOperation,
    exchange: &Exchange,
    steps: &Steps,
) -> Option<String> {
    case_partner(operation, exchange).and_then(|partner| staged_identity(steps, partner).ok())
}

/// The identity an `Added` target may still show: its case-only rename partner's original, until
/// the `Deleted` step moves it aside.
fn original_partner(operation: &SourceOperation, exchange: &Exchange) -> Option<String> {
    case_partner(operation, exchange).and_then(|partner| {
        operation
            .application
            .inventory
            .iter()
            .find(|entry| entry.relative_path == partner.relative_path)
            .map(|entry| entry.identity.clone())
    })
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
            entries: Vec::new(),
        },
    };
    // Deleted, then Modified, then Added (REQ-104.3): a case-only rename's old name is moved
    // aside before its new name is installed. Exchanges and application entries share the order.
    let mut entries: Vec<&Entry> = proposal.entries.iter().collect();
    entries.sort_by_key(|entry| install_rank(entry.kind));
    for (index, replacement) in entries.into_iter().enumerate() {
        let parent_identity = match replacement.kind {
            EntryKind::Added => existing_parent(&root, &replacement.relative_path)?
                .map(|parent| files::identity(&parent))
                .transpose()?,
            EntryKind::Modified | EntryKind::Deleted => {
                let (parent, _) = parent(&root, &replacement.relative_path)?;
                let source = files::open_relative(
                    &root,
                    &SpecPath::parse(&replacement.relative_path)?,
                    false,
                )?;
                if platform::link_count(&source)? != 1 {
                    return Err(WorkbenchError::Conflict(
                        "Hard-linked source cannot be replaced by this proposal workflow.".into(),
                    ));
                }
                Some(files::identity(&parent)?)
            }
        };
        for digest in [&replacement.before_digest, &replacement.after_digest]
            .into_iter()
            .flatten()
        {
            persistence::object(journal.directory(), digest)?;
        }
        operation.exchanges.push(Exchange {
            relative_path: replacement.relative_path.clone(),
            kind: replacement.kind,
            parent_identity,
            stage_name: (replacement.kind != EntryKind::Deleted)
                .then(|| format!(".peer-spec-apply-{id}-{index}")),
        });
        operation.application.entries.push(replacement.clone());
    }
    // Beside a running in-place turn of the specification, its snapshot takes these files' new
    // text, so the turn's change is only the agent's (SPEC-035 D5).
    let written = written_files(&proposal.entries, None);
    core.in_place_turns().write_beside_turn(
        &proposal.summary.specification_id,
        &written,
        core.objects(),
        || {
            admit(core, preview, root_path, &operation)?;
            let applied =
                apply_prepared(journal, proposal, &root, root_path, &operation).and_then(|()| {
                    journal
                        .with_store(|store| finalize(store, proposal, &mut operation, None, None))
                });
            match applied {
                Ok(()) => {
                    let root =
                        files::open_root(Path::new(root_path), Some(&proposal.root_identity));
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
        },
        |outcome| matches!(outcome, Ok(Application::Applied)),
    )
}

/// The files an application of `entries` writes, as a running in-place turn's snapshot takes them
/// ([`crate::agent::in_place::InPlaceTurns::write_beside_turn`]): each replaces its before side
/// and leaves its after side; the recovery of an interrupted application (`recovering` with its
/// action) replaces whichever side the file holds now and leaves the side the action chose.
fn written_files(
    entries: &[Entry],
    recovering: Option<SourceRecoveryAction>,
) -> Vec<crate::agent::in_place::WrittenFile<'_>> {
    entries
        .iter()
        .map(|entry| crate::agent::in_place::WrittenFile {
            relative_path: &entry.relative_path,
            replaces: match recovering {
                Some(_) => vec![
                    entry.before_digest.as_deref(),
                    entry.after_digest.as_deref(),
                ],
                None => vec![entry.before_digest.as_deref()],
            },
            after: match recovering {
                Some(SourceRecoveryAction::Revert) => entry.before_digest.as_deref(),
                _ => entry.after_digest.as_deref(),
            },
        })
        .collect()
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
    // An empty reservation records an `Added` target as absent at admission.
    for exchange in &operation.exchanges {
        if exchange.kind == EntryKind::Added {
            crate::journal::record(
                &transaction,
                &store.directory,
                &operation.id,
                StepKind::Reserved,
                Some(&exchange.relative_path),
                &Observation::default(),
            )?;
        }
    }
    transaction.commit()?;
    crate::journal::committed(&store.directory, &[StepKind::Reserved]);
    Ok(())
}

/// Stages every file that installs bytes, then changes each file in the operation's order,
/// journaling each step: a `Modified` file is replaced, a `Deleted` file is moved aside into its
/// original slot, an `Added` file is installed after its missing folders are created. `Added`
/// and `Deleted` files use the no-replace rename on every platform (REQ-104.2).
fn apply_prepared(
    journal: Journal<'_>,
    proposal: &Proposal,
    root: &File,
    root_path: &str,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    let staging = staging::create(journal, root, &operation.id)?;
    for (exchange, replacement) in operation
        .exchanges
        .iter()
        .zip(&operation.application.entries)
    {
        let mode = match exchange.kind {
            EntryKind::Deleted => continue,
            // Installed into its folder, whose access it then takes.
            EntryKind::Added => platform::AccessMode::SHARED_FILE,
            EntryKind::Modified => {
                let (parent, name) = parent(root, &exchange.relative_path)?;
                if Some(files::identity(&parent)?) != exchange.parent_identity {
                    return Err(WorkbenchError::Conflict(
                        "A source parent directory changed.".into(),
                    ));
                }
                let source = files::open_child(&parent, &name, false)?;
                platform::access_mode(&source.metadata()?)
            }
        };
        let after_digest = replacement.after()?;
        let stage_name = exchange.stage()?;
        let bytes = persistence::object(journal.directory(), after_digest)?;
        journal.record(
            &operation.id,
            StepKind::StageIntent,
            Some(&exchange.relative_path),
            &Observation {
                stage_name: Some(stage_name.to_owned()),
                ..Observation::default()
            },
        )?;

        // The exclusive create refuses collisions with the private name.
        let mut stage = platform::create_new_child_file(&staging, stage_name.as_ref(), mode)?;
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
                digest: Some(after_digest.to_owned()),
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
        .zip(&operation.application.entries)
        .enumerate()
    {
        let staging = staging::directory(root, &operation.id, &steps)?;
        files::open_root(Path::new(root_path), Some(&proposal.root_identity))?;
        match exchange.kind {
            EntryKind::Modified => {}
            EntryKind::Deleted => {
                let (parent, name) = checked_parent(root, exchange)?;
                let before = before_entry(proposal, &exchange.relative_path)?;
                let before_digest = replacement.before()?;
                require_file(&parent, &name, &before.identity, before_digest)?;
                let original = staging::original_name(index);
                move_original(
                    journal,
                    &operation.id,
                    exchange,
                    &parent,
                    &name,
                    &staging,
                    &original,
                )?;
                // The moved original is retained until settlement removes the staging folder.
                require_file(&staging, &original, &before.identity, before_digest)?;
                continue;
            }
            EntryKind::Added => {
                let (parent, name) = ensure_parent(journal, operation, root, exchange)?;
                require_absent_except(&parent, &name, None).map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{}: a file now exists at this path.",
                        exchange.relative_path
                    ))
                })?;
                let staged = staged_identity(&steps, exchange)?;
                let after_digest = replacement.after()?;
                require_file(&staging, exchange.stage()?, &staged, after_digest)?;
                install(journal, &operation.id, exchange, &parent, &name, &staging)?;
                require_file(&parent, &name, &staged, after_digest)?;
                continue;
            }
        }
        let (before_digest, after_digest) = replacement.modified_digests()?;
        let stage_name = exchange.stage()?;
        let (parent, name) = parent(root, &exchange.relative_path)?;
        if Some(files::identity(&parent)?) != exchange.parent_identity {
            return Err(WorkbenchError::Conflict(
                "A source parent directory was replaced.".into(),
            ));
        }
        let before = before_entry(proposal, &exchange.relative_path)?;
        require_file(&parent, &name, &before.identity, before_digest)?;
        let staged = staged_identity(&steps, exchange)?;
        require_file(&staging, stage_name, &staged, after_digest)?;
        match platform::SOURCE_REPLACEMENT {
            SourceReplacement::Exchange => {
                swap(
                    journal,
                    &operation.id,
                    exchange,
                    &parent,
                    &name,
                    &staging,
                    StepKind::SwapIntent,
                )?;
                // Exchange retains a racing editor's displaced file. Never unlink or blindly swap
                // it back.
                require_file(&staging, stage_name, &before.identity, before_digest)?;
            }
            SourceReplacement::MoveAsideThenInstall => {
                let original = staging::original_name(index);
                move_original(
                    journal,
                    &operation.id,
                    exchange,
                    &parent,
                    &name,
                    &staging,
                    &original,
                )?;
                install(journal, &operation.id, exchange, &parent, &name, &staging)?;
                // The moved original is retained; never unlink or blindly move it back.
                require_file(&staging, &original, &before.identity, before_digest)?;
            }
        }
        require_file(&parent, &name, &staged, after_digest)?;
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
pub(super) fn swap(
    journal: Journal<'_>,
    operation_id: &str,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    intent: StepKind,
) -> Result<(), WorkbenchError> {
    journal.record(
        operation_id,
        intent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    let stage = exchange.stage()?;
    exchange_names(parent, name, staging, stage)?;
    platform::sync_directory(parent)?;
    platform::sync_directory(staging)?;
    let target = files::identity(&files::open_child(parent, name, false)?)?;
    let displaced = files::identity(&files::open_child(staging, stage, false)?)?;
    journal.record(
        operation_id,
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
pub(super) fn move_original(
    journal: Journal<'_>,
    operation_id: &str,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    original: &str,
) -> Result<(), WorkbenchError> {
    journal.record(
        operation_id,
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
        operation_id,
        StepKind::OriginalMoved,
        Some(&exchange.relative_path),
        &Observation::identity(moved),
    )
}

/// Step 4b of the move-aside path, and the install of an `Added` file on every platform: journals
/// `InstallIntent`, moves the stage to the target name without replacing, and journals
/// `Installed` with the installed identity. An entry that appeared at the target name in between
/// is kept, and the install fails as a conflict.
pub(super) fn install(
    journal: Journal<'_>,
    operation_id: &str,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
) -> Result<(), WorkbenchError> {
    journal.record(
        operation_id,
        StepKind::InstallIntent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    platform::rename_no_replace(staging, exchange.stage()?.as_ref(), parent, name.as_ref())
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                WorkbenchError::Conflict(match exchange.kind {
                    EntryKind::Added => format!(
                        "{} was created by another program before it could be added; the other file is kept.",
                        exchange.relative_path
                    ),
                    EntryKind::Modified | EntryKind::Deleted => format!(
                        "{} was created again by another program while it was being replaced; both files are kept.",
                        exchange.relative_path
                    ),
                })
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
        operation_id,
        StepKind::Installed,
        Some(&exchange.relative_path),
        &Observation::identity(installed),
    )
}

/// Reverts one file with no-replace renames under `RevertIntent`/`Reverted`: an installed file
/// (`installed`) moves back to its stage name, then the original, if any, moves back from its slot
/// `original` to the target name. A `Modified` file on the move-aside path has both, an `Added`
/// file only the first and a `Deleted` file only the second. A crash between the two renames
/// leaves the moved-aside state, which recovery classifies like any other. `Reverted` records the
/// restored target's identity and the stage's.
#[expect(
    clippy::too_many_arguments,
    reason = "one explicit step over the held directories"
)]
pub(super) fn restore_original(
    journal: Journal<'_>,
    operation_id: &str,
    exchange: &Exchange,
    parent: &File,
    name: &str,
    staging: &File,
    original: Option<&str>,
    installed: bool,
) -> Result<(), WorkbenchError> {
    journal.record(
        operation_id,
        StepKind::RevertIntent,
        Some(&exchange.relative_path),
        &Observation::default(),
    )?;
    if installed {
        platform::rename_no_replace(parent, name.as_ref(), staging, exchange.stage()?.as_ref())?;
        platform::sync_directory(parent)?;
        platform::sync_directory(staging)?;
    }
    let target = match original {
        Some(original) => {
            platform::rename_no_replace(staging, original.as_ref(), parent, name.as_ref())?;
            platform::sync_directory(staging)?;
            platform::sync_directory(parent)?;
            Some(files::identity(&files::open_child(parent, name, false)?)?)
        }
        None => None,
    };
    let displaced = exchange
        .stage_name
        .as_deref()
        .map(|stage| files::identity(&files::open_child(staging, stage, false)?))
        .transpose()?;
    journal.record(
        operation_id,
        StepKind::Reverted,
        Some(&exchange.relative_path),
        &Observation {
            identity: target,
            displaced_identity: displaced,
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

/// The entry the operation's application records for `path`.
fn planned_entry<'a>(
    operation: &'a SourceOperation,
    path: &str,
) -> Result<&'a Entry, WorkbenchError> {
    operation
        .application
        .entries
        .iter()
        .find(|entry| entry.relative_path == path)
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired("Source journal paths differ from the plan.".into())
        })
}

pub(super) fn staged_identity(
    steps: &Steps,
    exchange: &Exchange,
) -> Result<String, WorkbenchError> {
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

/// Where one file's change stands, observed from the private staging directory.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExchangeState {
    /// The target was not changed: the stage name still holds the staged file (`Modified`,
    /// `Added`), or the original slot is empty (`Deleted`).
    NotExchanged,
    /// The change was made: the staged file was installed at the target name (`Modified`,
    /// `Added`), or the original was moved into its slot (`Deleted`).
    Exchanged,
    /// `Modified` on the move-aside path only: the original is in its slot and the stage is not
    /// installed, so the target name holds nothing the operation put there.
    MovedAside,
}

/// Whether the change of `exchange` was started: its first journaled filesystem step exists.
/// That is `SwapIntent` (or `OriginalMoveIntent` on the move-aside path) for a `Modified` file,
/// `InstallIntent` for an `Added` file and `OriginalMoveIntent` for a `Deleted` file; creating a
/// missing folder changes no file (REQ-104.5).
pub(super) fn replacement_attempted(steps: &Steps, exchange: &Exchange) -> bool {
    let intent = match (exchange.kind, platform::SOURCE_REPLACEMENT) {
        (EntryKind::Modified, SourceReplacement::Exchange) => StepKind::SwapIntent,
        (EntryKind::Modified, SourceReplacement::MoveAsideThenInstall)
        | (EntryKind::Deleted, _) => StepKind::OriginalMoveIntent,
        (EntryKind::Added, _) => StepKind::InstallIntent,
    };
    steps.has(intent, Some(&exchange.relative_path))
}

/// The state of an attempted change, or `NotExchanged` for one never attempted (A4 end states).
pub(super) fn replacement_state(
    staging: &File,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<ExchangeState, WorkbenchError> {
    if !replacement_attempted(steps, exchange) {
        return Ok(ExchangeState::NotExchanged);
    }
    match (exchange.kind, platform::SOURCE_REPLACEMENT) {
        (EntryKind::Modified, SourceReplacement::Exchange) => {
            exchange_state(staging, exchange, steps)
        }
        (EntryKind::Modified, SourceReplacement::MoveAsideThenInstall) => {
            move_aside_state(staging, exchange, steps)
        }
        (EntryKind::Added, _) => {
            if staged_present(staging, exchange, steps)? {
                Ok(ExchangeState::NotExchanged)
            } else {
                Ok(ExchangeState::Exchanged)
            }
        }
        (EntryKind::Deleted, _) => {
            if ordinary_entry(staging, &original_slot(steps, exchange)?)?.is_some() {
                Ok(ExchangeState::Exchanged)
            } else {
                Ok(ExchangeState::NotExchanged)
            }
        }
    }
}

/// Whether the stage name still holds the staged file; any other file there is not the
/// operation's and cannot be classified.
fn staged_present(
    staging: &File,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<bool, WorkbenchError> {
    let staged = staged_identity(steps, exchange)?;
    match ordinary_entry(staging, exchange.stage()?)? {
        Some(entry) if files::identity(&entry)? == staged => Ok(true),
        Some(_) => Err(WorkbenchError::Conflict(
            "The stage entry holds a file this operation did not stage.".into(),
        )),
        None => Ok(false),
    }
}

/// The staging entry that holds a `Modified` file's original once it is installed: the stage name
/// after an exchange, or the journaled original slot on the move-aside path.
pub(super) fn original_entry(exchange: &Exchange, steps: &Steps) -> Result<String, WorkbenchError> {
    match platform::SOURCE_REPLACEMENT {
        SourceReplacement::Exchange => Ok(exchange.stage()?.to_owned()),
        SourceReplacement::MoveAsideThenInstall => original_slot(steps, exchange),
    }
}

/// The original slot journaled by the last `OriginalMoveIntent` of `exchange`.
pub(super) fn original_slot(steps: &Steps, exchange: &Exchange) -> Result<String, WorkbenchError> {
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
    let staging = match staging::find_directory(&root, &operation.id, steps) {
        Ok(Some(staging)) => staging,
        Ok(None) => {
            return Observed::Unobservable(format!(
                "The private staging directory {} was removed.",
                staging::relative_path(&operation.id)
            ));
        }
        Err(error) => {
            return Observed::Unobservable(format!(
                "The private staging directory cannot be observed: {error}"
            ));
        }
    };
    let mut exchanged = Vec::new();
    let mut removed = Vec::new();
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
                if exchange.kind == EntryKind::Deleted {
                    removed.push(exchange.relative_path.clone());
                } else {
                    exchanged.push(exchange.relative_path.clone());
                }
            }
        }
    }
    if exchanged.is_empty() && removed.is_empty() && moved.is_empty() {
        return Observed::NothingInstalled;
    }
    if moved.is_empty() && pending.is_empty() && unverified.is_empty() {
        return Observed::Installed;
    }
    let mut diagnostic = String::from("The application stopped part way.");
    if !exchanged.is_empty() {
        diagnostic.push_str(&format!(" Installed: {}.", exchanged.join(", ")));
    }
    if !removed.is_empty() {
        diagnostic.push_str(&format!(
            " Deleted (the original is kept in the private staging folder): {}.",
            removed.join(", ")
        ));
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
    let entry = files::open_child(staging, exchange.stage()?, false)?;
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
    let original = original_slot(steps, exchange)?;
    let stage_held = staged_present(staging, exchange, steps)?;
    let moved = ordinary_entry(staging, &original)?.is_some();
    match (moved, stage_held) {
        (false, true) => Ok(ExchangeState::NotExchanged),
        (true, true) => Ok(ExchangeState::MovedAside),
        (true, false) => Ok(ExchangeState::Exchanged),
        (false, false) => Err(WorkbenchError::Conflict(
            "Neither the staged file nor the original is in the private staging directory.".into(),
        )),
    }
}

/// Opens an existing ordinary file of the staging directory, or `None` when the name is absent.
pub(super) fn ordinary_entry(staging: &File, name: &str) -> Result<Option<File>, WorkbenchError> {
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

/// A changed file verifies against its kind's expected end state (A4), with its parent unchanged:
/// a `Modified` file's target holds the staged file with the after bytes and its original entry
/// ([`original_entry`]) the original with the before bytes; an `Added` file's target holds the
/// staged file with the after bytes; a `Deleted` file's target is absent (or shows only its
/// case-only rename partner) and its original slot holds the original with the before bytes.
fn verify_installed(
    root: &File,
    staging: &File,
    operation: &SourceOperation,
    exchange: &Exchange,
    steps: &Steps,
) -> Result<(), WorkbenchError> {
    let entry = planned_entry(operation, &exchange.relative_path)?;
    let before = || {
        operation
            .application
            .inventory
            .iter()
            .find(|entry| entry.relative_path == exchange.relative_path)
            .ok_or_else(|| {
                WorkbenchError::RecoveryRequired("Missing displaced source evidence.".into())
            })
    };
    let (parent, name) = parent(root, &exchange.relative_path)?;
    if files::identity(&parent)? != parent_identity(exchange, steps)? {
        return Err(WorkbenchError::Conflict(
            "Its parent folder was replaced.".into(),
        ));
    }
    match exchange.kind {
        EntryKind::Modified => {
            let staged = staged_identity(steps, exchange)?;
            require_file(&parent, &name, &staged, entry.after()?)?;
            require_file(
                staging,
                &original_entry(exchange, steps)?,
                &before()?.identity,
                entry.before()?,
            )
        }
        EntryKind::Added => require_file(
            &parent,
            &name,
            &staged_identity(steps, exchange)?,
            entry.after()?,
        ),
        EntryKind::Deleted => {
            require_absent_except(
                &parent,
                &name,
                installed_partner(operation, exchange, steps).as_deref(),
            )?;
            require_file(
                staging,
                &original_slot(steps, exchange)?,
                &before()?.identity,
                entry.before()?,
            )
        }
    }
}

/// Settles `Applied` in one immediate transaction: `Verified` rows, `SettleIntent`, the
/// operation, the proposal decision, the producing context's workspace mark (SPEC-016 DD-04), the
/// local history entries of the applied files and the reservation release commit together; the
/// local history store cap is applied after the commit. `note` is kept as the operation's diagnostic (for
/// example files that changed after installation). `resolved` is the recovery action that
/// completed the operation, if one did.
fn finalize(
    store: &Store,
    proposal: &Proposal,
    operation: &mut SourceOperation,
    note: Option<String>,
    resolved: Option<SourceRecoveryAction>,
) -> Result<(), WorkbenchError> {
    let transaction = rusqlite::Transaction::new_unchecked(
        &store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    if note.is_none() {
        for (exchange, applied) in operation
            .exchanges
            .iter()
            .zip(&operation.application.entries)
        {
            // A `Deleted` file verifies as absent: its row has no digest.
            crate::journal::record(
                &transaction,
                &store.directory,
                &operation.id,
                StepKind::Verified,
                Some(&exchange.relative_path),
                &Observation {
                    digest: applied.after_digest.clone(),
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
        Some(&staging::relative_path(&operation.id)),
        &Observation::outcome("Applied"),
    )?;
    operation.status = SourceOperationStatus::Applied;
    operation.diagnostic = note;
    operation.recovery = None;
    persistence::save_operation(store, operation)?;
    let proposal_id = &proposal.summary.proposal_id;
    let kept = paths(&operation.exchanges);
    let remaining: Vec<String> = operation
        .remaining
        .iter()
        .flatten()
        .map(|entry| entry.relative_path.clone())
        .collect();
    persistence::set_status(
        store,
        proposal_id,
        if remaining.is_empty() {
            ProposalStatus::Accepted
        } else {
            ProposalStatus::Pending
        },
    )?;
    let decision = match (resolved, remaining.is_empty()) {
        (Some(action), _) => WorkspaceNote::RecoveryResolved {
            proposal_id: proposal_id.clone(),
            action,
        },
        // A revert names the reverted proposal to the context that produced it.
        (None, true) => match proposal.summary.origin.reverted_proposal_id() {
            Some(reverted) => WorkspaceNote::Reverted {
                proposal_id: reverted.to_owned(),
                inverse_id: proposal_id.clone(),
            },
            None => WorkspaceNote::Accepted {
                proposal_id: proposal_id.clone(),
                paths: kept,
            },
        },
        (None, false) => WorkspaceNote::PartlyAccepted {
            proposal_id: proposal_id.clone(),
            kept,
            remaining,
        },
    };
    crate::agent::workspace::note_decision(&transaction, proposal_id, &decision)?;
    // Every acceptance path (Accept, per-block, Keep, auto-approve, queued applications, reverts,
    // accepted peer publications and recovery's Complete) settles here (SPEC-024 §26).
    crate::local_history::record_agent_changes(
        &transaction,
        &store.directory,
        &proposal.summary,
        &operation.application.entries,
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
    crate::own_changes::limit_store(store);
    Ok(())
}

/// Settles `Failed`, `Reverted` or `Abandoned` in one immediate transaction: `SettleIntent`, the
/// operation, a `Conflicted` proposal decision (this version applied nothing that remains), the
/// producing context's workspace mark (SPEC-016 DD-04) and the reservation release. `Abandoned`
/// touches no file, so its `Settled` row commits too.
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
    let path = staging::relative_path(&operation.id);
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
    let proposal_id = operation.proposal_id.clone();
    let decision = match status {
        SourceOperationStatus::Reverted => WorkspaceNote::RecoveryResolved {
            proposal_id,
            action: SourceRecoveryAction::Revert,
        },
        SourceOperationStatus::Abandoned => WorkspaceNote::RecoveryResolved {
            proposal_id,
            action: SourceRecoveryAction::Abandon,
        },
        _ => WorkspaceNote::Conflicted {
            proposal_id,
            paths: paths(&operation.exchanges),
        },
    };
    crate::agent::workspace::note_decision(&transaction, &operation.proposal_id, &decision)?;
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
                for exchange in operation
                    .exchanges
                    .iter()
                    .filter(|exchange| exchange.kind != EntryKind::Deleted)
                {
                    let (parent, name) = parent(&root, &exchange.relative_path)?;
                    platform::inherit_access(&parent, name.as_ref())?;
                }
            }
            journal.with_store(|store| finalize(store, proposal, operation, None, None))?;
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
/// saved bytes now differ from the reviewed before bytes (an added document from none; read with
/// nothing held), the specification's recovery state, its editing revision and its queue
/// wake-up. A document that cannot be read, including a deleted one, is announced as a
/// resynchronization.
fn publish_outcome(
    core: &CoreState,
    proposal: &Proposal,
    operation: &SourceOperation,
) -> Result<(), WorkbenchError> {
    let root = Journal::Shared(core).root(&operation.specification_id);
    let mut documents = Vec::new();
    let mut unreadable = false;
    for entry in &operation.application.entries {
        if entry.kind == EntryKind::Added
            && root.as_ref().is_ok_and(|root| {
                matches!(
                    SpecPath::parse(&entry.relative_path)
                        .and_then(|path| files::open_relative(root, &path, false)),
                    Err(WorkbenchError::NotFound(_))
                )
            })
        {
            // Not installed: nothing changed at this path.
            continue;
        }
        let revision = root.as_ref().map_err(|_| ()).and_then(|root| {
            SpecPath::parse(&entry.relative_path)
                .and_then(|path| {
                    files::read_verified_file_with_cancellation(
                        root,
                        &path,
                        files::ASSET_LIMIT,
                        &Cancellation::new(),
                    )
                })
                .map(|file| files::digest(&file.bytes))
                .map_err(|_| ())
        });
        match revision {
            Ok(revision) if Some(revision.as_str()) != entry.before_digest.as_deref() => {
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
pub(crate) fn publish_recovery(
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
    let reserved = reservations(store)?;
    let mut unrecorded = Vec::new();
    for (specification_id, operation_id) in reserved {
        let Err(error) = recover_reserved(store, &operation_id) else {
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
    for operation_id in cleanup_candidates(store)? {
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

fn reservations(store: &Store) -> Result<Vec<(String, String)>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT specification_id,operation_id FROM source_reservations
             WHERE operation_id IS NOT NULL ORDER BY rowid",
    )?;
    let rows = query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Settled operations whose `Settled` row is missing.
fn cleanup_candidates(store: &Store) -> Result<Vec<String>, WorkbenchError> {
    let mut query = store.connection.prepare(
        "SELECT o.id FROM source_operations o WHERE json_valid(o.journal)
         AND json_extract(o.journal,'$.status') IN ('Applied','Failed','Reverted')
         AND EXISTS(SELECT 1 FROM operation_steps s WHERE s.operation_id=o.id AND s.kind='SettleIntent')
         AND NOT EXISTS(SELECT 1 FROM operation_steps s WHERE s.operation_id=o.id AND s.kind='Settled')
         ORDER BY o.rowid",
    )?;
    let rows = query
        .query_map([], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn resume_cleanup(store: &Store, operation_id: &str) -> Result<(), WorkbenchError> {
    let mut operation = persistence::operation_by_id(&store.connection, operation_id)?;
    let journal = Journal::Held(store);
    let root = journal.root(&operation.specification_id);
    staging::cleanup(journal, &mut operation, root)
}

/// Classifies one reserved operation at startup, where an operation still `Preparing` was
/// interrupted.
fn recover_reserved(store: &Store, operation_id: &str) -> Result<(), WorkbenchError> {
    let mut operation = persistence::operation_by_id(&store.connection, operation_id)?;
    match operation.status {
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
    let cause = if operation.status == SourceOperationStatus::Preparing {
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
    let specification_id = operation.specification_id.clone();
    // Beside a running in-place turn the recovered files are not the agent's (SPEC-035 D5).
    let entries = operation.application.entries.clone();
    let written = written_files(&entries, Some(action));
    core.in_place_turns().write_beside_turn(
        &specification_id,
        &written,
        core.objects(),
        || {
            // Abandon settled above.
            let result = if action == SourceRecoveryAction::Complete {
                complete(journal, &proposal, &mut operation)
            } else {
                revert(journal, &mut operation)
            };
            match result {
                Ok(()) => {
                    publish_outcome(core, &proposal, &operation)?;
                    Ok(specification_id.clone())
                }
                Err(error) => match settle_failure(
                    core,
                    &proposal,
                    &mut operation,
                    error,
                    BlockedError::Primary,
                )? {
                    Application::Applied => Ok(specification_id.clone()),
                    Application::Failed(error) => Err(error),
                },
            }
        },
        Result::is_ok,
    )
}

/// One file Complete still has to change.
struct PendingInstall {
    exchange: Exchange,
    /// Position in the operation's exchanges, which names its original slot.
    index: usize,
    /// The checked parent folder and name; `None` for an `Added` file, whose missing folders are
    /// created when it is installed.
    target: Option<(File, String)>,
    /// `Modified` on the move-aside path: the original already moved to its slot (step 4a is
    /// done).
    moved_aside: bool,
}

/// Changes every file that is not yet changed, in the operation's order (`Deleted`, `Modified`,
/// `Added`), then settles `Applied`. A file that changed since review, a target name that was
/// recreated after its original moved aside, or an `Added` target that now exists refuses
/// Complete before anything else changes.
fn complete(
    journal: Journal<'_>,
    proposal: &Proposal,
    operation: &mut SourceOperation,
) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, &operation.id, &steps)?;
    let mut pending = Vec::new();
    for (index, exchange) in operation.exchanges.iter().enumerate() {
        let state = replacement_state(&staging, exchange, &steps)?;
        if state == ExchangeState::Exchanged {
            continue;
        }
        let entry = planned_entry(operation, &exchange.relative_path)?;
        let target = if exchange.kind == EntryKind::Added {
            // A missing parent folder means the target is absent too.
            if let Some(parent) = existing_parent(&root, &exchange.relative_path)? {
                let name = SpecPath::parse(&exchange.relative_path)?
                    .file_name()
                    .to_owned();
                require_absent_except(
                    &parent,
                    &name,
                    original_partner(operation, exchange).as_deref(),
                )
                .map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} now exists, so it cannot be added. Choose Revert or Abandon.",
                        exchange.relative_path
                    ))
                })?;
            }
            None
        } else {
            let (parent, name) = parent(&root, &exchange.relative_path)?;
            if Some(files::identity(&parent)?) != exchange.parent_identity {
                return Err(WorkbenchError::Conflict(format!(
                    "The parent folder of {} was replaced. Choose Revert or Abandon.",
                    exchange.relative_path
                )));
            }
            let before = before_entry(proposal, &exchange.relative_path)?;
            if state == ExchangeState::MovedAside {
                require_absent_except(&parent, &name, None).map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} was created again after its original was moved aside. Choose Abandon (keep files).",
                        exchange.relative_path
                    ))
                })?;
                require_file(
                    &staging,
                    &original_slot(&steps, exchange)?,
                    &before.identity,
                    entry.before()?,
                )?;
            } else {
                require_file(&parent, &name, &before.identity, entry.before()?).map_err(|_| {
                    WorkbenchError::Conflict(format!(
                        "{} changed since it was reviewed. Choose Revert or Abandon.",
                        exchange.relative_path
                    ))
                })?;
            }
            Some((parent, name))
        };
        if exchange.kind != EntryKind::Deleted {
            require_file(
                &staging,
                exchange.stage()?,
                &staged_identity(&steps, exchange)?,
                entry.after()?,
            )?;
        }
        pending.push(PendingInstall {
            exchange: exchange.clone(),
            index,
            target,
            moved_aside: state == ExchangeState::MovedAside,
        });
    }
    for install_step in &pending {
        let PendingInstall {
            exchange,
            index,
            target,
            moved_aside,
        } = install_step;
        let original = staging::original_name(*index);
        match (exchange.kind, target) {
            (EntryKind::Added, _) => {
                let (parent, name) = ensure_parent(journal, operation, &root, exchange)?;
                install(journal, &operation.id, exchange, &parent, &name, &staging)?;
            }
            (EntryKind::Deleted, Some((parent, name))) => move_original(
                journal,
                &operation.id,
                exchange,
                parent,
                name,
                &staging,
                &original,
            )?,
            (EntryKind::Modified, Some((parent, name))) => match platform::SOURCE_REPLACEMENT {
                SourceReplacement::Exchange => swap(
                    journal,
                    &operation.id,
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
                            &operation.id,
                            exchange,
                            parent,
                            name,
                            &staging,
                            &original,
                        )?;
                    }
                    install(journal, &operation.id, exchange, parent, name, &staging)?;
                }
            },
            (EntryKind::Deleted | EntryKind::Modified, None) => {
                return Err(WorkbenchError::RecoveryRequired(
                    "A checked target was not kept for completion.".into(),
                ));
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
    journal.with_store(|store| {
        finalize(
            store,
            proposal,
            operation,
            note,
            Some(SourceRecoveryAction::Complete),
        )
    })?;
    staging::cleanup(journal, operation, Ok(root))
}

/// Puts every changed file back, then settles `Reverted`: a `Modified` file gets the file it
/// displaced, an installed `Added` file moves back to its stage slot (never unlinked) and a
/// `Deleted` file's original moves back from its slot (REQ-104.4). Files are put back in the
/// opposite kind order (`Added` first), so a case-only rename frees the old name before it is
/// restored. A file edited after installation, or a target name recreated after its original
/// moved aside, refuses Revert before anything is put back. Created folders are kept.
fn revert(journal: Journal<'_>, operation: &mut SourceOperation) -> Result<(), WorkbenchError> {
    let root = journal.root(&operation.specification_id)?;
    let steps = journal.steps(&operation.id)?;
    let staging = staging::directory(&root, &operation.id, &steps)?;
    let mut changed = Vec::new();
    for exchange in &operation.exchanges {
        let state = replacement_state(&staging, exchange, &steps)?;
        if state == ExchangeState::NotExchanged {
            continue;
        }
        let entry = planned_entry(operation, &exchange.relative_path)?;
        let (parent, name) = parent(&root, &exchange.relative_path)?;
        if files::identity(&parent)? != parent_identity(exchange, &steps)? {
            return Err(WorkbenchError::Conflict(format!(
                "The parent folder of {} was replaced. Choose Complete or Abandon.",
                exchange.relative_path
            )));
        }
        if state == ExchangeState::MovedAside || exchange.kind == EntryKind::Deleted {
            require_absent_except(
                &parent,
                &name,
                installed_partner(operation, exchange, &steps).as_deref(),
            )
            .map_err(|_| {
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
                entry.after()?,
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
    changed.sort_by_key(|(exchange, ..)| std::cmp::Reverse(install_rank(exchange.kind)));
    for (exchange, parent, name, state) in &changed {
        match (exchange.kind, platform::SOURCE_REPLACEMENT) {
            (EntryKind::Modified, SourceReplacement::Exchange) => swap(
                journal,
                &operation.id,
                exchange,
                parent,
                name,
                &staging,
                StepKind::RevertIntent,
            )?,
            (EntryKind::Modified, SourceReplacement::MoveAsideThenInstall) => restore_original(
                journal,
                &operation.id,
                exchange,
                parent,
                name,
                &staging,
                Some(original_slot(&steps, exchange)?.as_str()),
                *state == ExchangeState::Exchanged,
            )?,
            (EntryKind::Added, _) => restore_original(
                journal,
                &operation.id,
                exchange,
                parent,
                name,
                &staging,
                None,
                true,
            )?,
            (EntryKind::Deleted, _) => restore_original(
                journal,
                &operation.id,
                exchange,
                parent,
                name,
                &staging,
                Some(original_slot(&steps, exchange)?.as_str()),
                false,
            )?,
        }
    }
    journal.with_store(|store| {
        settle(
            store,
            operation,
            SourceOperationStatus::Reverted,
            "Reverted by the user: every changed file was put back as it was before. Request a new proposal version before retrying.".into(),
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
    let proposal_id: Option<String> = transaction
        .query_row(
            "UPDATE proposals SET status=?2 WHERE id=(SELECT proposal_id FROM source_operations WHERE id=?1)
             RETURNING id",
            params![operation_id, serde_json::to_string(&ProposalStatus::Conflicted)?],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(proposal_id) = proposal_id {
        crate::agent::workspace::note_decision(
            &transaction,
            &proposal_id,
            &WorkspaceNote::RecoveryResolved {
                proposal_id: proposal_id.clone(),
                action: SourceRecoveryAction::Abandon,
            },
        )?;
    }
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
    for replacement in &proposal.entries {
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

/// Marks the proposal conflicted and its producing context's workspace for synchronization
/// (SPEC-016 DD-04) in one transaction, then retains the affected files' current bytes. The
/// decision commits even when retention fails; that failure is returned for the caller to append
/// to its primary error.
pub(super) fn record_conflict(
    core: &CoreState,
    proposal: &Proposal,
    root_path: &str,
) -> Result<(), WorkbenchError> {
    {
        let state = core.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let proposal_id = &proposal.summary.proposal_id;
        persistence::set_status(&state.store, proposal_id, ProposalStatus::Conflicted)?;
        crate::agent::workspace::note_decision(
            &transaction,
            proposal_id,
            &WorkspaceNote::Conflicted {
                proposal_id: proposal_id.clone(),
                paths: proposal
                    .entries
                    .iter()
                    .map(|entry| entry.relative_path.clone())
                    .collect(),
            },
        )?;
        transaction.commit()?;
    }
    record_conflict_evidence(core, proposal, root_path)
}

/// The paths of an operation's files, in its order.
fn paths(exchanges: &[Exchange]) -> Vec<String> {
    exchanges
        .iter()
        .map(|exchange| exchange.relative_path.clone())
        .collect()
}

#[cfg(test)]
#[path = "source_changes_tests.rs"]
mod tests;

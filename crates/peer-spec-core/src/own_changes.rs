//! A person's own changes: direct edits, tweaks, canvas arrangements, undo, redo and restores,
//! written at once without a proposal (SPEC-024 design §22, D44, D51, ADR-008).
//!
//! [`write_own_change`] refuses a stale revision (`DocumentChanged`), a file outside the
//! specification (`OutsideSpecification`) and a guest's replica (`NotForGuests`, D60); then it
//! installs the before and after objects and, in one writer transaction, inserts an
//! `own_change_operations` row (state `preparing`, its journal naming the two objects) and takes
//! the specification's source reservation, so an acceptance and an own change never run on one
//! specification at once. The file is replaced through acceptance's filesystem-step journal
//! (`review::FileReplacement`). In one transaction at the end, the local history entry is
//! appended, the reservation released and the operation row **deleted**: a settled own change
//! keeps its objects only through local history. No proposal, message or change card is created.
//!
//! A write that changed nothing is released at once, leaving the file and local history as they
//! were. A write that stopped part way, or was interrupted (startup marks its row `interrupted`),
//! keeps the reservation and is offered as a source recovery blocker: Complete finishes it and
//! appends the entry, Revert puts the original back and Abandon keeps every file; Revert and
//! Abandon append nothing, and each deletes the row. A write that stopped after its staging
//! folder was removed (settled `Applied`) needs no decision: the file verifiably holds the change
//! and the original is no longer kept, so its entry is appended without a blocker (at once, or at
//! the next start when even that failed).
//!
//! Besides text documents and design assets, a file claimed by an active extension's viewer whose
//! manifest opts in to edits (`edits = true`) takes own changes, which that viewer makes through
//! its program (`plugins::edits`).
//!
//! The person is always this device's own person ([`crate::people::SELF_PERSON_ID`]); guests make
//! no own changes. A design whose agent result is on screen in a registered view is refused as
//! `ResultShown` (D51, `design::results::shows_result`), so a stale panel cannot write the
//! agent's unreviewed content as the person's own change.
//!
//! Dependency direction: uses `review` (file replacement, reservation and recovery publication),
//! `local_history`, `journal`, `files` and the object store; used by `design` edits (T3.2),
//! canvas arrangement, extension viewer edits and the recovery blocker list.
use crate::journal::Writer as Journal;
use crate::local_history::{self, HistoryKind, NewEntry};
use crate::people::SELF_PERSON_ID;
use crate::review::{
    FileReplacement, ReplacementOutcome, ReplacementState, SourceRecoveryAction, SourceRecoveryKind,
};
use crate::spec_path::SpecPath;
use crate::{
    Cancellation, ChangeKind, CoreState, OwnChangeRefusal, Workbench, WorkbenchError, files,
    storage::Store,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::Path;

/// Schema 42 → 43 (SPEC-024 T3.1): the `own_change_operations` and `local_history` tables, and
/// `source_reservations` rebuilt so a reservation names either a proposal application
/// (`operation_id`) or an own change (`own_change_operation_id`), exactly one. Every reservation
/// is copied unchanged with its rowid. A schema 42 build refuses the upgraded store.
pub(crate) fn upgrade_to_43(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE own_change_operations (
            id TEXT PRIMARY KEY,
            specification_id TEXT NOT NULL REFERENCES specifications(id),
            relative_path TEXT NOT NULL,
            person_id TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('preparing','interrupted')),
            record TEXT NOT NULL CHECK (json_valid(record)),
            journal TEXT NOT NULL CHECK (json_valid(journal)),
            diagnostic TEXT
         );
         CREATE TABLE source_reservations_v42 (
            specification_id TEXT PRIMARY KEY REFERENCES specifications(id),
            operation_id TEXT UNIQUE REFERENCES source_operations(id),
            own_change_operation_id TEXT UNIQUE REFERENCES own_change_operations(id),
            CHECK ((operation_id IS NULL) <> (own_change_operation_id IS NULL))
         );
         INSERT INTO source_reservations_v42(rowid,specification_id,operation_id)
             SELECT rowid,specification_id,operation_id FROM source_reservations;",
    )?;
    crate::storage::rebuild_table(connection, "source_reservations", "source_reservations_v42")?;
    connection.execute_batch(local_history::SCHEMA)?;
    Ok(())
}

/// What an own change is. Undo, Redo and Restore are recorded in local history but only own
/// changes and restores can be undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum OwnChangeKind {
    OwnChange,
    Undo,
    Redo,
    Restore,
}

impl OwnChangeKind {
    fn history(self) -> HistoryKind {
        match self {
            Self::OwnChange => HistoryKind::OwnChange,
            Self::Undo => HistoryKind::Undo,
            Self::Redo => HistoryKind::Redo,
            Self::Restore => HistoryKind::Restore,
        }
    }
}

/// What the local history entry of an own change records: its kind, a summary of at most
/// [`local_history::SUMMARY_LIMIT`] characters and, for Undo and Redo, the entry it inverts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OwnChangeRecord {
    pub kind: OwnChangeKind,
    pub summary: String,
    pub undoes: Option<i64>,
}

/// A written own change: its local history entry and the file's new revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct OwnChangeReceipt {
    pub entry_id: i64,
    pub revision: String,
}

/// The `journal` of an `own_change_operations` row: the planned replacement (whose before and
/// after digests are the only objects it names) and, while the row waits for a decision, which
/// recovery actions apply.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct OwnChangeJournal {
    replacement: FileReplacement,
    recovery: Option<SourceRecoveryKind>,
}

/// One `own_change_operations` row.
struct OperationRow {
    id: String,
    specification_id: String,
    interrupted: bool,
    record: OwnChangeRecord,
    journal: OwnChangeJournal,
}

/// Writes `after_bytes` as the person's own change of `relative_path` (design §22). The file must
/// be at `expected_revision`. Returns the local history entry and the new revision; publishes
/// `DocumentChanged` and the specification's recovery state.
///
/// Errors: [`WorkbenchError::OwnChangeRefused`] (`DocumentChanged`, `OutsideSpecification`,
/// `NotForGuests`, `ResultShown`) with nothing written; `RecoveryRequired` when a source operation holds the
/// specification, or when the write stopped part way and now waits for a recovery decision; any
/// other error leaves the file and local history unchanged.
pub(crate) fn write_own_change(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    expected_revision: &str,
    after_bytes: &[u8],
    record: OwnChangeRecord,
) -> Result<OwnChangeReceipt, WorkbenchError> {
    write_own_change_with_admission(
        core,
        specification_id,
        relative_path,
        expected_revision,
        after_bytes,
        record,
        |_| Ok(()),
    )
}

/// As [`write_own_change`], with a final caller-specific check inside the transaction that
/// reserves the source. It may read the transaction, but never enter the writer again.
pub(crate) fn write_own_change_with_admission(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    expected_revision: &str,
    after_bytes: &[u8],
    record: OwnChangeRecord,
    authorize: impl FnOnce(&Connection) -> Result<(), WorkbenchError>,
) -> Result<OwnChangeReceipt, WorkbenchError> {
    if record.summary.chars().count() > local_history::SUMMARY_LIMIT {
        return Err(WorkbenchError::InvalidInput(format!(
            "A version summary has at most {} characters.",
            local_history::SUMMARY_LIMIT
        )));
    }
    if after_bytes.len() as u64 > files::TEXT_LIMIT {
        return Err(WorkbenchError::Limit(
            "The changed file would be larger than 2 MiB.".into(),
        ));
    }
    let outside = || refused(OwnChangeRefusal::OutsideSpecification, relative_path);
    let path = SpecPath::parse(relative_path).map_err(|_| outside())?;
    let claims = core.plugin_claims()?;
    if let Some(refusal) = refusal(core, &claims, specification_id, &path)? {
        return Err(refused(refusal, relative_path));
    }
    let root_path = crate::specification(&core.catalog(), specification_id)?.path;
    let root = core.specification_root(specification_id)?;
    if files::inventory_entry(&root, &path, &Cancellation::new())?.is_none() {
        return Err(outside());
    }
    let current = files::read_verified_file_with_cancellation(
        &root,
        &path,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    let before_digest = files::digest(&current.bytes);
    if before_digest != expected_revision {
        return Err(refused(OwnChangeRefusal::DocumentChanged, relative_path));
    }
    let after_digest = files::digest(after_bytes);
    if after_digest == before_digest {
        return Err(WorkbenchError::InvalidInput(
            "The change leaves the file as it is.".into(),
        ));
    }
    #[cfg(debug_assertions)]
    simulated_disk_error(relative_path)?;
    core.objects().install(&before_digest, &current.bytes)?;
    core.objects().install(&after_digest, after_bytes)?;
    let operation_id = uuid::Uuid::new_v4().to_string();
    let replacement =
        FileReplacement::plan(&root, &operation_id, &path, &current, after_digest.clone())?;
    let journal = OwnChangeJournal {
        replacement,
        recovery: None,
    };
    // Beside a running in-place turn of the specification, its snapshot takes the new text, so
    // the turn's change never includes the person's edit (SPEC-035 D5).
    let written = crate::agent::in_place::WrittenFile {
        relative_path: path.as_str(),
        replaces: vec![Some(&before_digest)],
        after: Some(&after_digest),
    };
    let (operation, entry_id) = core.in_place_turns().write_beside_turn(
        specification_id,
        std::slice::from_ref(&written),
        core.objects(),
        || {
            admit(
                core,
                &root_path,
                specification_id,
                &operation_id,
                &record,
                &journal,
                authorize,
            )?;
            let mut operation = OperationRow {
                id: operation_id,
                specification_id: specification_id.to_owned(),
                interrupted: false,
                record,
                journal,
            };
            let settled = operation
                .journal
                .replacement
                .apply(Journal::Shared(core), &root, &operation.id, after_bytes)
                .and_then(|()| settle_applied(core, &root, &operation));
            let entry_id = match settled {
                Ok(entry_id) => entry_id,
                Err(error) => settle_failure(core, &root, &mut operation, error)?,
            };
            Ok((operation, entry_id))
        },
        Result::is_ok,
    )?;
    publish_applied(core, &operation)?;
    Ok(OwnChangeReceipt {
        entry_id,
        revision: after_digest,
    })
}

/// Debug builds only: the specification-relative path that
/// `PEER_SPEC_DEBUG_OWN_CHANGE_DISK_ERROR` names fails its own changes as a disk error would,
/// before anything is stored or written (the real-window check of SCN-583's failure message).
#[cfg(debug_assertions)]
fn simulated_disk_error(relative_path: &str) -> Result<(), WorkbenchError> {
    match std::env::var("PEER_SPEC_DEBUG_OWN_CHANGE_DISK_ERROR") {
        Ok(failing) if failing == relative_path => {
            Err(std::io::Error::other("The disk refused the write (simulated).").into())
        }
        _ => Ok(()),
    }
}

/// Why the person can make no own change of `path` in `specification_id` now, judged before
/// its file is read with the extension `claims` the caller holds; `None` when these rules admit
/// one. Refused are a file that is neither text, a design asset a token edit writes (design §25)
/// nor claimed by an active extension's viewer that opts in to edits (`OutsideSpecification`), a
/// guest's replica (`NotForGuests`, D60) and a design whose agent result is on screen
/// (`ResultShown`, D51). [`write_own_change`] applies them first; a read document's extension
/// viewer learns from them whether it may edit ([`crate::PluginViewer::edits`]).
pub(crate) fn refusal(
    core: &CoreState,
    claims: &crate::plugins::Claims,
    specification_id: &str,
    path: &SpecPath,
) -> Result<Option<OwnChangeRefusal>, WorkbenchError> {
    if !files::is_editable_text(path.as_str()) && !claims.viewer_edits(path.as_str()) {
        return Ok(Some(OwnChangeRefusal::OutsideSpecification));
    }
    if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
        return Ok(Some(OwnChangeRefusal::NotForGuests));
    }
    if crate::design::results::shows_result(core, specification_id, path)? {
        return Ok(Some(OwnChangeRefusal::ResultShown));
    }
    Ok(None)
}

pub(crate) fn refused(refusal: OwnChangeRefusal, relative_path: &str) -> WorkbenchError {
    WorkbenchError::OwnChangeRefused {
        refusal,
        detail: relative_path.to_owned(),
    }
}

/// The admission transaction: the checkout and the specification must be free; inserts the
/// operation row, its reservation and its `Reserved` row.
fn admit(
    core: &CoreState,
    root_path: &str,
    specification_id: &str,
    operation_id: &str,
    record: &OwnChangeRecord,
    journal: &OwnChangeJournal,
    authorize: impl FnOnce(&Connection) -> Result<(), WorkbenchError>,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    let store = &state.store;
    let transaction =
        rusqlite::Transaction::new_unchecked(&store.connection, TransactionBehavior::Immediate)?;
    authorize(&transaction)?;
    state.checkouts.require_unreserved(Path::new(root_path))?;
    crate::review::require_no_reservation(&transaction, specification_id)?;
    transaction.execute(
        "INSERT INTO own_change_operations(id,specification_id,relative_path,person_id,state,
             record,journal)
         VALUES(?1,?2,?3,?4,'preparing',?5,?6)",
        params![
            operation_id,
            specification_id,
            journal.replacement.relative_path(),
            SELF_PERSON_ID,
            serde_json::to_string(record)?,
            serde_json::to_string(journal)?
        ],
    )?;
    transaction.execute(
        "INSERT INTO source_reservations(specification_id,own_change_operation_id) VALUES(?1,?2)",
        params![specification_id, operation_id],
    )?;
    journal
        .replacement
        .record_reserved(&transaction, &store.directory, operation_id)?;
    transaction.commit()?;
    crate::journal::committed(&store.directory, &[crate::journal::StepKind::Reserved]);
    Ok(())
}

/// Settles a verified replacement: journals `Verified`, removes the staging folder, then records
/// the settlement ([`record_applied`]). Returns the entry id. Repeating it after a failure is safe.
fn settle_applied(
    core: &CoreState,
    root: &File,
    operation: &OperationRow,
) -> Result<i64, WorkbenchError> {
    let journal = Journal::Shared(core);
    let replacement = &operation.journal.replacement;
    replacement.record_verified(journal, &operation.id)?;
    replacement.remove_staging(journal, root, &operation.id, ReplacementOutcome::Applied)?;
    record_applied(journal, operation)
}

/// Records a replacement settled `Applied`: in one transaction appends the entry, releases the
/// reservation and deletes the row, then applies the store cap. Returns the entry id.
fn record_applied(journal: Journal<'_>, operation: &OperationRow) -> Result<i64, WorkbenchError> {
    let replacement = &operation.journal.replacement;
    journal.with_store(|store| {
        let transaction = rusqlite::Transaction::new_unchecked(
            &store.connection,
            TransactionBehavior::Immediate,
        )?;
        let entry_id = local_history::append(
            &transaction,
            &store.directory,
            &NewEntry {
                specification_id: &operation.specification_id,
                relative_path: replacement.relative_path(),
                kind: operation.record.kind.history(),
                person_id: Some(SELF_PERSON_ID),
                proposal_id: None,
                conversation_id: None,
                summary: &operation.record.summary,
                before_digest: Some(replacement.before_digest()),
                after_digest: Some(replacement.after_digest()),
                undoes: operation.record.undoes,
            },
        )?;
        release(&transaction, &operation.id)?;
        transaction.commit()?;
        limit_store(store);
        Ok(entry_id)
    })
}

/// How an installed change whose settling failed with `error` waits: Complete, Revert or Abandon
/// while its staging folder holds the original; once the folder is gone (settled `Applied`) the
/// original is no longer kept, so only Abandon is offered now and the next start records the
/// change (`recover_one`). Returns the kind and the diagnostic's detail.
fn unsettled(
    journal: Journal<'_>,
    root: &File,
    operation: &OperationRow,
    error: &WorkbenchError,
) -> (SourceRecoveryKind, String) {
    let relative_path = operation.journal.replacement.relative_path();
    if is_settled(journal, root, operation) {
        (
            SourceRecoveryKind::Unobservable,
            not_in_history(relative_path, error),
        )
    } else {
        (
            SourceRecoveryKind::PartiallyApplied,
            format!("{relative_path} holds the change, but it could not be settled: {error}."),
        )
    }
}

/// Whether the replacement is classified [`ReplacementState::Settled`] now.
fn is_settled(journal: Journal<'_>, root: &File, operation: &OperationRow) -> bool {
    let observed = root.try_clone().map_err(WorkbenchError::from);
    operation
        .journal
        .replacement
        .classify(journal, observed, &operation.id)
        == ReplacementState::Settled
}

/// The detail of a settled change whose entry could not be appended.
fn not_in_history(relative_path: &str, error: &WorkbenchError) -> String {
    format!(
        "{relative_path} holds the change, but it could not be added to Version history: {error}. It is added when PeerSpec starts again."
    )
}

/// Announces a settled own change: the document's new revision and the specification's
/// released reservation.
fn publish_applied(core: &CoreState, operation: &OperationRow) -> Result<(), WorkbenchError> {
    let replacement = &operation.journal.replacement;
    let state = core.writer()?;
    state.publish(ChangeKind::DocumentChanged {
        specification_id: operation.specification_id.clone(),
        relative_path: replacement.relative_path().to_owned(),
        revision: replacement.after_digest().to_owned(),
    })?;
    crate::review::publish_recovery(&state, &operation.specification_id)
}

/// Applies the local history store cap after an append. The entry is already committed, so a
/// failure here is logged (by code) rather than undoing the change; start-up applies it again.
pub(crate) fn limit_store(store: &Store) {
    if let Err(error) = local_history::enforce_store_cap(&store.connection, &store.directory) {
        crate::diagnostics_log::warning(
            "local_history",
            format_args!("the store cap could not be applied ({}).", error.code()),
        );
    }
}

/// Deletes the operation row and its reservation inside the caller's transaction.
fn release(connection: &Connection, operation_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "DELETE FROM source_reservations WHERE own_change_operation_id=?1",
        [operation_id],
    )?;
    connection.execute(
        "DELETE FROM own_change_operations WHERE id=?1",
        [operation_id],
    )?;
    Ok(())
}

/// Classifies an operation whose step failed with `error` and settles it: nothing changed is
/// released (the error is returned with "No file was changed"); installed is settled and its
/// entry id returned (the caller publishes); anything else keeps the reservation and waits for a
/// decision (`RecoveryRequired`).
fn settle_failure(
    core: &CoreState,
    root: &File,
    operation: &mut OperationRow,
    error: WorkbenchError,
) -> Result<i64, WorkbenchError> {
    let journal = Journal::Shared(core);
    let relative_path = operation.journal.replacement.relative_path().to_owned();
    let state =
        operation
            .journal
            .replacement
            .classify(journal, Ok(root.try_clone()?), &operation.id);
    let cause = format!("Your change was not completed: {error}. ");
    let blocked = match state {
        ReplacementState::Unchanged => {
            match release_unchanged(journal, root, operation, ReplacementOutcome::Failed) {
                Ok(()) => {
                    publish_recovery(core, &operation.specification_id)?;
                    return Err(error.with_diagnostic("No file was changed."));
                }
                Err(cleanup) => block(
                    journal,
                    operation,
                    SourceRecoveryKind::Unobservable,
                    format!("{cause}The temporary files could not be removed: {cleanup}."),
                ),
            }
        }
        ReplacementState::Installed => match settle_applied(core, root, operation) {
            Ok(entry_id) => return Ok(entry_id),
            Err(settle) => {
                let (kind, detail) = unsettled(journal, root, operation, &settle);
                block(journal, operation, kind, format!("{cause}{detail}"))
            }
        },
        ReplacementState::Settled => match record_applied(journal, operation) {
            Ok(entry_id) => return Ok(entry_id),
            Err(record) => block(
                journal,
                operation,
                SourceRecoveryKind::Unobservable,
                format!("{cause}{}", not_in_history(&relative_path, &record)),
            ),
        },
        ReplacementState::MovedAside => block(
            journal,
            operation,
            SourceRecoveryKind::PartiallyApplied,
            format!(
                "{cause}The original of {relative_path} was moved aside and the change was not installed."
            ),
        ),
        ReplacementState::Unobservable(detail) => block(
            journal,
            operation,
            SourceRecoveryKind::Unobservable,
            format!("{cause}{detail}"),
        ),
    };
    match blocked {
        Ok(diagnostic) => {
            publish_recovery(core, &operation.specification_id)?;
            Err(WorkbenchError::RecoveryRequired(diagnostic))
        }
        Err(record) => {
            let diagnostic = format!(
                "{cause}Its outcome could not be recorded ({record}); the specification stays reserved and is classified again on restart. Abandon (keep files) releases it now."
            );
            core.recovery().operation_unrecorded(
                &operation.specification_id,
                &operation.id,
                &diagnostic,
            );
            Err(error.with_diagnostic(&diagnostic))
        }
    }
}

/// Removes the staging of a replacement that leaves the file as it was (`outcome` `Failed`, or
/// `Reverted` after Revert), then deletes the row and releases the reservation; no entry is
/// appended.
fn release_unchanged(
    journal: Journal<'_>,
    root: &File,
    operation: &OperationRow,
    outcome: ReplacementOutcome,
) -> Result<(), WorkbenchError> {
    operation
        .journal
        .replacement
        .remove_staging(journal, root, &operation.id, outcome)?;
    journal.with_store(|store| {
        let transaction = rusqlite::Transaction::new_unchecked(
            &store.connection,
            TransactionBehavior::Immediate,
        )?;
        release(&transaction, &operation.id)?;
        transaction.commit()?;
        Ok(())
    })
}

/// Marks the operation `interrupted` with `kind` and `diagnostic`, keeping the reservation.
/// Returns the diagnostic.
fn block(
    journal: Journal<'_>,
    operation: &mut OperationRow,
    kind: SourceRecoveryKind,
    diagnostic: String,
) -> Result<String, WorkbenchError> {
    let diagnostic = match kind {
        SourceRecoveryKind::PartiallyApplied => {
            format!("{diagnostic} Choose Complete, Revert or Abandon (keep files).")
        }
        SourceRecoveryKind::Unobservable => format!(
            "{diagnostic} Abandon (keep files) releases the specification without changing any file."
        ),
    };
    operation.journal.recovery = Some(kind);
    operation.interrupted = true;
    journal.with_store(|store| {
        store.connection.execute(
            "UPDATE own_change_operations SET state='interrupted',journal=?2,diagnostic=?3
             WHERE id=?1",
            params![
                operation.id,
                serde_json::to_string(&operation.journal)?,
                diagnostic
            ],
        )?;
        Ok(())
    })?;
    Ok(diagnostic)
}

fn publish_recovery(core: &CoreState, specification_id: &str) -> Result<(), WorkbenchError> {
    crate::review::publish_recovery(&core.writer()?, specification_id)
}

/// Opens a specification's folder by its registered path and identity, for recovery.
fn root_of(store: &Store, specification_id: &str) -> Result<File, WorkbenchError> {
    let (path, identity) = store.connection.query_row(
        "SELECT path,identity FROM specifications WHERE id=?1",
        [specification_id],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    files::open_root(Path::new(&path), Some(&identity))
}

fn read_operation(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(String, String, String, String, String)> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

fn parse_operation(
    (id, specification_id, state, record, journal): (String, String, String, String, String),
) -> Result<OperationRow, WorkbenchError> {
    let unreadable = |error: serde_json::Error| {
        WorkbenchError::RecoveryRequired(format!("The own change record is unreadable: {error}"))
    };
    Ok(OperationRow {
        id,
        specification_id,
        interrupted: state == "interrupted",
        record: serde_json::from_str(&record).map_err(unreadable)?,
        journal: serde_json::from_str(&journal).map_err(unreadable)?,
    })
}

const OPERATION_COLUMNS: &str = "id,specification_id,state,record,journal";

/// An own change whose recovery could not even record a blocker at startup.
pub(crate) struct UnrecordedOwnChange {
    pub specification_id: String,
    pub operation_id: String,
    pub diagnostic: String,
}

/// Startup recovery of every own change still recorded: each is marked `interrupted` and
/// classified independently. One that changed nothing is released (no entry); one that changed
/// the file, or cannot be classified, waits for a decision. Returns the operations for which
/// even the blocker could not be recorded.
pub(crate) fn recover(store: &Store) -> Result<Vec<UnrecordedOwnChange>, WorkbenchError> {
    let rows = store
        .connection
        .prepare(&format!(
            "SELECT {OPERATION_COLUMNS} FROM own_change_operations ORDER BY rowid"
        ))?
        .query_map([], read_operation)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut unrecorded = Vec::new();
    for row in rows {
        let (operation_id, specification_id) = (row.0.clone(), row.1.clone());
        store.connection.execute(
            "UPDATE own_change_operations SET state='interrupted' WHERE id=?1",
            [&operation_id],
        )?;
        let Err(error) = recover_one(store, row) else {
            continue;
        };
        let diagnostic = format!(
            "Recovery could not classify this change: {error}. Abandon (keep files) releases the specification without changing any file."
        );
        let recorded = store.connection.execute(
            "UPDATE own_change_operations SET diagnostic=?2 WHERE id=?1",
            params![operation_id, diagnostic],
        );
        if let Err(record) = recorded {
            unrecorded.push(UnrecordedOwnChange {
                specification_id,
                operation_id,
                diagnostic: format!("{error} The blocker could not be recorded: {record}."),
            });
        }
    }
    Ok(unrecorded)
}

fn recover_one(
    store: &Store,
    row: (String, String, String, String, String),
) -> Result<(), WorkbenchError> {
    let mut operation = parse_operation(row)?;
    let journal = Journal::Held(store);
    let root = root_of(store, &operation.specification_id);
    let cause = "Your change was interrupted. ";
    let relative_path = operation.journal.replacement.relative_path().to_owned();
    let observed_root = match &root {
        Ok(root) => root.try_clone().map_err(WorkbenchError::from),
        Err(error) => Err(WorkbenchError::Unavailable(error.to_string())),
    };
    let state = operation
        .journal
        .replacement
        .classify(journal, observed_root, &operation.id);
    match (state, root) {
        (ReplacementState::Unchanged, Ok(root)) => {
            if let Err(cleanup) =
                release_unchanged(journal, &root, &operation, ReplacementOutcome::Failed)
            {
                block(
                    journal,
                    &mut operation,
                    SourceRecoveryKind::Unobservable,
                    format!("{cause}The temporary files could not be removed: {cleanup}."),
                )?;
            }
        }
        // Settled before the interruption: nothing is left to decide, only to record.
        (ReplacementState::Settled, _) => {
            if let Err(record) = record_applied(journal, &operation) {
                block(
                    journal,
                    &mut operation,
                    SourceRecoveryKind::Unobservable,
                    format!("{cause}{}", not_in_history(&relative_path, &record)),
                )?;
            }
        }
        (ReplacementState::Installed, _) => {
            block(
                journal,
                &mut operation,
                SourceRecoveryKind::PartiallyApplied,
                format!(
                    "{cause}{relative_path} holds the change, which is not yet in Version history."
                ),
            )?;
        }
        (ReplacementState::MovedAside, _) => {
            block(
                journal,
                &mut operation,
                SourceRecoveryKind::PartiallyApplied,
                format!(
                    "{cause}The original of {relative_path} was moved aside and the change was not installed."
                ),
            )?;
        }
        (ReplacementState::Unobservable(detail), _) => {
            block(
                journal,
                &mut operation,
                SourceRecoveryKind::Unobservable,
                format!("{cause}{detail}"),
            )?;
        }
        (ReplacementState::Unchanged, Err(error)) => {
            block(
                journal,
                &mut operation,
                SourceRecoveryKind::Unobservable,
                format!("{cause}The specification folder cannot be observed: {error}"),
            )?;
        }
    }
    Ok(())
}

/// An own change that waits for a recovery decision, for the recovery blocker list.
pub(crate) struct OwnChangeBlocker {
    pub specification_id: String,
    pub operation_id: String,
    pub kind: SourceRecoveryKind,
    pub diagnostic: String,
}

/// Every interrupted own change, and those `unrecorded` lists (startup could not record their
/// blocker). Own changes in flight are not listed.
pub(crate) fn blockers(
    connection: &Connection,
    unrecorded: &[(String, String, String)],
) -> Result<Vec<OwnChangeBlocker>, WorkbenchError> {
    let rows = connection
        .prepare(
            "SELECT id,specification_id,state,journal,diagnostic FROM own_change_operations
             ORDER BY rowid",
        )?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut blockers = Vec::new();
    for (operation_id, specification_id, state, journal, diagnostic) in rows {
        let session = unrecorded
            .iter()
            .find(|(_, id, _)| id == &operation_id)
            .map(|(_, _, diagnostic)| diagnostic.clone());
        let (kind, diagnostic) = match (session, state.as_str()) {
            (Some(diagnostic), _) => (SourceRecoveryKind::Unobservable, diagnostic),
            (None, "interrupted") => match serde_json::from_str::<OwnChangeJournal>(&journal) {
                Ok(journal) => (
                    journal.recovery.unwrap_or(SourceRecoveryKind::Unobservable),
                    diagnostic.unwrap_or_else(|| "This change needs a decision.".into()),
                ),
                Err(error) => (
                    SourceRecoveryKind::Unobservable,
                    format!(
                        "The own change record is unreadable: {error}. Abandon (keep files) releases the specification without changing any file."
                    ),
                ),
            },
            (None, _) => continue,
        };
        blockers.push(OwnChangeBlocker {
            specification_id,
            operation_id,
            kind,
            diagnostic,
        });
    }
    Ok(blockers)
}

/// Whether `operation_id` names an own change operation (rather than a proposal application).
pub(crate) fn is_operation(
    connection: &Connection,
    operation_id: &str,
) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM own_change_operations WHERE id=?1)",
        [operation_id],
        |row| row.get(0),
    )?)
}

/// Resolves an interrupted own change with a confirmed action: Complete installs the change if
/// needed and appends its entry; Revert puts the original back; Abandon keeps every file. Each
/// deletes the row and releases the specification, except a refused Complete or Revert, which
/// keeps the blocker with the reason. `interrupted` is true when this session could not record
/// the operation's outcome (it then offers Abandon only).
pub(crate) fn resolve(
    core: &CoreState,
    operation_id: &str,
    action: SourceRecoveryAction,
    interrupted: bool,
) -> Result<(), WorkbenchError> {
    let mut operation = {
        let state = core.writer()?;
        let row = state
            .store
            .connection
            .query_row(
                &format!("SELECT {OPERATION_COLUMNS} FROM own_change_operations WHERE id=?1"),
                [operation_id],
                read_operation,
            )
            .optional()?
            .ok_or_else(|| {
                WorkbenchError::Conflict("This change no longer needs a decision.".into())
            })?;
        let specification_id = row.1.clone();
        let mut operation = match parse_operation(row) {
            Ok(operation) => operation,
            Err(error) if action == SourceRecoveryAction::Abandon => {
                abandon(&state.store, operation_id)?;
                crate::review::publish_recovery(&state, &specification_id)?;
                crate::diagnostics_log::warning(
                    "own_changes.recovery",
                    format_args!(
                        "abandoned own change {operation_id} whose record is unreadable ({}).",
                        error.code()
                    ),
                );
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let kind = match (operation.interrupted, operation.journal.recovery) {
            (true, Some(kind)) => kind,
            (_, _) if interrupted => SourceRecoveryKind::Unobservable,
            _ => {
                return Err(WorkbenchError::Conflict(
                    "This change is in progress or no longer needs a decision.".into(),
                ));
            }
        };
        if !kind.actions().contains(&action) {
            return Err(WorkbenchError::InvalidInput(
                "This recovery action is not available for this change.".into(),
            ));
        }
        if action == SourceRecoveryAction::Abandon {
            abandon(&state.store, operation_id)?;
            crate::review::publish_recovery(&state, &operation.specification_id)?;
            return Ok(());
        }
        // In flight: a concurrent resolve finds it in progress.
        state.store.connection.execute(
            "UPDATE own_change_operations SET state='preparing' WHERE id=?1",
            [operation_id],
        )?;
        operation.interrupted = false;
        operation
    };
    let journal = Journal::Shared(core);
    let root = core.specification_root(&operation.specification_id);
    // Beside a running in-place turn the recovered file is not the agent's (SPEC-035 D5): it holds
    // either side of the interrupted change.
    let replacement = &operation.journal.replacement;
    let written = crate::agent::in_place::WrittenFile {
        relative_path: replacement.relative_path(),
        replaces: vec![
            Some(replacement.before_digest()),
            Some(replacement.after_digest()),
        ],
        after: Some(match action {
            SourceRecoveryAction::Revert => replacement.before_digest(),
            _ => replacement.after_digest(),
        }),
    };
    let result = core.in_place_turns().write_beside_turn(
        &operation.specification_id,
        std::slice::from_ref(&written),
        core.objects(),
        || {
            root.and_then(|root| match action {
                SourceRecoveryAction::Complete => {
                    replacement.complete(journal, &root, &operation.id)?;
                    settle_applied(core, &root, &operation)?;
                    publish_applied(core, &operation)
                }
                SourceRecoveryAction::Revert => {
                    replacement.revert(journal, &root, &operation.id)?;
                    release_unchanged(journal, &root, &operation, ReplacementOutcome::Reverted)?;
                    let state = core.writer()?;
                    state.publish(ChangeKind::DocumentChanged {
                        specification_id: operation.specification_id.clone(),
                        relative_path: replacement.relative_path().to_owned(),
                        revision: replacement.before_digest().to_owned(),
                    })?;
                    crate::review::publish_recovery(&state, &operation.specification_id)
                }
                SourceRecoveryAction::Abandon => Err(WorkbenchError::RecoveryRequired(
                    "Abandon settled before any file was opened.".into(),
                )),
            })
        },
        Result::is_ok,
    );
    let Err(error) = result else {
        return Ok(());
    };
    // Still waiting: keep the blocker with the reason the action was refused. A Complete that
    // removed the staging folder before failing leaves a change that can no longer be reverted.
    let settled = core
        .specification_root(&operation.specification_id)
        .is_ok_and(|root| is_settled(journal, &root, &operation));
    let (kind, diagnostic) = if settled {
        (
            SourceRecoveryKind::Unobservable,
            not_in_history(operation.journal.replacement.relative_path(), &error),
        )
    } else {
        (
            operation
                .journal
                .recovery
                .unwrap_or(SourceRecoveryKind::Unobservable),
            format!("{} was not completed: {error}.", action_name(action)),
        )
    };
    if let Err(record) = block(journal, &mut operation, kind, diagnostic.clone()) {
        // The row stays `preparing` with the reservation held: list it for this session so
        // Abandon releases it, as for a failed write.
        let diagnostic = format!(
            "{diagnostic} Its outcome could not be recorded ({record}); the specification stays reserved and is classified again on restart. Abandon (keep files) releases it now."
        );
        core.recovery().operation_unrecorded(
            &operation.specification_id,
            &operation.id,
            &diagnostic,
        );
        return Err(error.with_diagnostic(&diagnostic));
    }
    publish_recovery(core, &operation.specification_id)?;
    Err(error.with_diagnostic("The change still needs a decision."))
}

fn action_name(action: SourceRecoveryAction) -> &'static str {
    match action {
        SourceRecoveryAction::Complete => "Complete",
        SourceRecoveryAction::Revert => "Revert",
        SourceRecoveryAction::Abandon => "Abandon",
    }
}

/// Abandon (keep files): journals the settlement and deletes the row and its reservation in one
/// transaction; no file is touched and no entry appended.
fn abandon(store: &Store, operation_id: &str) -> Result<(), WorkbenchError> {
    let transaction =
        rusqlite::Transaction::new_unchecked(&store.connection, TransactionBehavior::Immediate)?;
    FileReplacement::record_abandoned(&transaction, &store.directory, operation_id)?;
    release(&transaction, operation_id)?;
    transaction.commit()?;
    Ok(())
}

/// The verified bytes of a stored version, refused as `VersionMissing` when they are gone.
fn stored_version(
    core: &CoreState,
    digest: Option<&str>,
    relative_path: &str,
) -> Result<Vec<u8>, WorkbenchError> {
    let missing = || refused(OwnChangeRefusal::VersionMissing, relative_path);
    let digest = digest.ok_or_else(missing)?;
    if !crate::storage::contains_object(core.directory(), digest)? {
        return Err(missing());
    }
    crate::review::read_object(core.directory(), digest)
}

impl Workbench {
    /// Undoes the person's own change or restore `entry_id` (design §22): writes the entry's
    /// before bytes as an own change of kind `Undo`. The interface keeps the undo stack.
    ///
    /// Errors: `NoLongerInHistory` when the entry was dropped or cleared; `ChangedSince` when the
    /// file is no longer at the entry's after revision; `InvalidInput` for an entry that is not
    /// the person's own change or restore, or is already undone; `NotForGuests`.
    pub fn undo_own_change(&self, entry_id: i64) -> Result<OwnChangeReceipt, WorkbenchError> {
        self.invert_own_change(entry_id, Inversion::Undo)
    }

    /// Redoes the undone own change or restore `entry_id`: writes its after bytes again as an own
    /// change of kind `Redo`, which inverts the undo entry.
    ///
    /// Errors: as [`Self::undo_own_change`]; `InvalidInput` when the entry is not undone.
    pub fn redo_own_change(&self, entry_id: i64) -> Result<OwnChangeReceipt, WorkbenchError> {
        self.invert_own_change(entry_id, Inversion::Redo)
    }

    /// Undo writes the entry's before bytes over its after revision and inverts the entry; Redo
    /// writes its after bytes over its before revision and inverts the entry's active Undo.
    fn invert_own_change(
        &self,
        entry_id: i64,
        inversion: Inversion,
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        let (entry, undo) = {
            let reads = self.core.reads()?;
            let entry = local_history::entry(&reads, entry_id)?.ok_or_else(|| {
                refused(OwnChangeRefusal::NoLongerInHistory, &entry_id.to_string())
            })?;
            let undo = local_history::active_undo(&reads, entry_id)?;
            (entry, undo)
        };
        let undoes = match (inversion, undo) {
            (Inversion::Undo, _)
                if !matches!(entry.kind, HistoryKind::OwnChange | HistoryKind::Restore)
                    || entry.person_id.as_deref() != Some(SELF_PERSON_ID) =>
            {
                return Err(WorkbenchError::InvalidInput(
                    "Only your own changes can be undone.".into(),
                ));
            }
            (Inversion::Undo, None) => entry.id,
            (Inversion::Undo, Some(_)) => {
                return Err(WorkbenchError::InvalidInput(
                    "This change is already undone.".into(),
                ));
            }
            (Inversion::Redo, Some(undo)) => undo,
            (Inversion::Redo, None) => {
                return Err(WorkbenchError::InvalidInput(
                    "This change is not undone.".into(),
                ));
            }
        };
        let (Some(before), Some(after)) = (&entry.before_digest, &entry.after_digest) else {
            return Err(refused(
                OwnChangeRefusal::NoLongerInHistory,
                &entry.relative_path,
            ));
        };
        let (kind, expected, written) = match inversion {
            Inversion::Undo => (OwnChangeKind::Undo, after, before),
            Inversion::Redo => (OwnChangeKind::Redo, before, after),
        };
        let bytes = stored_version(&self.core, Some(written), &entry.relative_path)?;
        write_own_change(
            &self.core,
            &entry.specification_id,
            &entry.relative_path,
            expected,
            &bytes,
            OwnChangeRecord {
                kind,
                summary: local_history::bounded_summary(&format!(
                    "{} {}",
                    inversion.verb(),
                    entry.summary
                )),
                undoes: Some(undoes),
            },
        )
        .map_err(changed_since)
    }

    /// Writes one side of a kept version as an own change of kind `Restore` ("Restored ‹time›",
    /// design §26). The file must be at `expected_revision`.
    ///
    /// Errors: `NoLongerInHistory` when the entry is gone or belongs to another document;
    /// `VersionMissing` when that side's bytes are not stored (or the file was absent on that
    /// side); `DocumentChanged` and the other refusals of an own change.
    pub fn restore_version(
        &self,
        specification_id: &str,
        relative_path: &str,
        entry_id: i64,
        side: crate::HistorySide,
        expected_revision: &str,
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        let (entry, bytes) =
            self.history_version(specification_id, relative_path, entry_id, side)?;
        write_own_change(
            &self.core,
            specification_id,
            relative_path,
            expected_revision,
            &bytes,
            OwnChangeRecord {
                kind: OwnChangeKind::Restore,
                summary: format!("Restored {}", entry.recorded_local),
                undoes: None,
            },
        )
    }

    /// A kept entry of a document and the bytes of one side of it, for a restore or a read-only
    /// view of that version (design §4, `HistoryVersion`). Errors as [`Self::restore_version`]
    /// before it writes.
    pub(crate) fn history_version(
        &self,
        specification_id: &str,
        relative_path: &str,
        entry_id: i64,
        side: crate::HistorySide,
    ) -> Result<(local_history::HistoryEntry, Vec<u8>), WorkbenchError> {
        let entry = local_history::entry(&*self.core.reads()?, entry_id)?
            .filter(|entry| {
                entry.specification_id == specification_id && entry.relative_path == relative_path
            })
            .ok_or_else(|| refused(OwnChangeRefusal::NoLongerInHistory, relative_path))?;
        let digest = match side {
            crate::HistorySide::Before => entry.before_digest.as_deref(),
            crate::HistorySide::After => entry.after_digest.as_deref(),
        };
        let bytes = stored_version(&self.core, digest, relative_path)?;
        Ok((entry, bytes))
    }
}

/// Which way an own change entry is inverted.
#[derive(Clone, Copy)]
enum Inversion {
    Undo,
    Redo,
}

impl Inversion {
    fn verb(self) -> &'static str {
        match self {
            Self::Undo => "Undo",
            Self::Redo => "Redo",
        }
    }
}

/// Undo and redo name a stale file "changed since" rather than "changed since it was shown".
fn changed_since(error: WorkbenchError) -> WorkbenchError {
    match error {
        WorkbenchError::OwnChangeRefused {
            refusal: OwnChangeRefusal::DocumentChanged,
            detail,
        } => WorkbenchError::OwnChangeRefused {
            refusal: OwnChangeRefusal::ChangedSince,
            detail,
        },
        error => error,
    }
}

#[cfg(test)]
#[path = "own_changes_tests.rs"]
mod tests;

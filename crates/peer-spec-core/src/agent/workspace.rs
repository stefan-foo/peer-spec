//! Agent workspaces (SPEC-016 DD-01–DD-03): one private, core-owned copy of a specification per
//! editing-capable agent context. The agent's own tools edit the copy; the core derives the
//! proposal from bytes by comparing the copy with the base it was last made equal to.
//!
//! Layout: `<data dir>/agent-workspaces/<context id>/specification/` is the copy and every turn's
//! working directory; `trash-<sync id>/` beside it receives what one synchronization moved out and
//! is removed after the record is written ([`finish_preparation`]). Neither is ever walked as part
//! of the copy. A trash folder that cannot be removed yet (a file another program holds open) is
//! left for the next preparation of the context, which tries again before it synchronizes.
//!
//! Dependency direction: this module depends on `files` (walks and verified reads), `platform`
//! (descriptor-relative creation and renames), `review` (the base entry and its revision encoding)
//! and the object store. File work here runs without the writer (SPEC-007 REQ-050.1); the record is
//! read and written by callers inside their own transactions through [`load`] and [`store`].
//!
//! A turn's lifecycle (DD-02–DD-04): admission [`reserve`]s the workspace for the run; run
//! preparation reads the record with [`prepare_turn`], synchronizes the copy outside the writer,
//! writes the result with [`record_preparation`] in the capture-publication transaction and then
//! [`finish_preparation`]; the output commit derives and records the outcome ([`derive`],
//! [`plan`], [`record_derivation`]); the run's terminal save [`release`]s it. Review decisions only
//! mark the record ([`note_decision`]); the next turn's preparation acts on the mark.

use crate::WorkbenchError;
use crate::cancellation::Cancellation;
use crate::files::{self, WalkExclusion};
use crate::platform::{self, AccessMode, OpenRefusal};
use crate::spec_path::SpecPath;
use crate::storage::ObjectStore;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The data-directory folder that holds every context's workspace.
pub(crate) const WORKSPACES_DIRECTORY: &str = "agent-workspaces";
/// The copy inside a context's workspace folder, and the turns' working directory.
const SPECIFICATION_FOLDER: &str = "specification";
/// Folders beside the copy that receive what one synchronization moved out of it.
const TRASH_PREFIX: &str = "trash-";
/// A fresh file written before it is renamed over its target name.
const SYNC_STAGE_PREFIX: &str = ".peer-spec-sync-";
/// A derived proposal holds at most this many entries (REQ-101.3).
pub(crate) const PROPOSAL_ENTRY_LIMIT: usize = files::INVENTORY_LIMIT;
/// A derived proposal's after text is at most this many bytes in total (REQ-101.3).
pub(crate) const PROPOSAL_TEXT_LIMIT: u64 = 4 * 1024 * 1024;

/// The `agent_workspaces` table (DD-01), created by the schema 28 upgrade ([`upgrade_to_28`]).
pub(crate) const SCHEMA: &str = "
CREATE TABLE agent_workspaces (
  context_id TEXT PRIMARY KEY,
  owner TEXT NOT NULL,
  specification_id TEXT NOT NULL REFERENCES specifications(id),
  settled_state TEXT NOT NULL CHECK(settled_state IN ('Synced','Collected','NeedsSync','Unverifiable')),
  running_run_id TEXT REFERENCES agent_runs(id),
  carried INTEGER NOT NULL DEFAULT 0,
  root_identity TEXT NOT NULL,
  base TEXT NOT NULL,
  base_revision TEXT NOT NULL,
  proposal_id TEXT REFERENCES proposals(id),
  notes TEXT NOT NULL DEFAULT '[]',
  synced_at TEXT NOT NULL,
  copy_files TEXT NOT NULL DEFAULT '[]',
  last_used_at TEXT NOT NULL);
CREATE INDEX agent_workspaces_specification ON agent_workspaces(specification_id);
";

/// Schema 27 → 28 (SPEC-016 DD-09, A3), inside the store's one upgrade transaction with foreign
/// keys off: `proposals` is rebuilt with the `revert` origin, its reverted proposal and actor
/// ([`crate::review::upgrade_to_28`]); `agent_workspaces` is created; every agent context is
/// closed with `PolicyUpgrade` and the worker contexts are released
/// ([`super::persistence::upgrade_to_28`]). Proposal, operation and receipt rows are kept as they
/// are: their evidence is read in both shapes. Editing jobs and follow-ups need no change.
/// Builds before schema 28 refuse an upgraded store as newer.
pub(crate) fn upgrade_to_28(connection: &Connection) -> Result<(), WorkbenchError> {
    crate::review::upgrade_to_28(connection)?;
    connection.execute_batch(SCHEMA)?;
    super::persistence::upgrade_to_28(connection)
}

/// Who owns a workspace; removal follows the owner's lifetime (REQ-102.11). Stored as
/// `conversation:<id>`, `worker:<specification id>` or `reconciliation:<run id>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum WorkspaceOwner {
    /// A specification discussion's own agent context.
    Conversation(String),
    /// The specification's worker context in One session mode.
    Worker(String),
    /// One reconciliation run's fresh context, recorded before conflict handling was removed
    /// (SPEC-035 D6). Nothing creates one now; it is never current, so storage maintenance
    /// removes it.
    Reconciliation(String),
}

impl WorkspaceOwner {
    fn encode(&self) -> String {
        match self {
            Self::Conversation(id) => format!("conversation:{id}"),
            Self::Worker(id) => format!("worker:{id}"),
            Self::Reconciliation(id) => format!("reconciliation:{id}"),
        }
    }

    fn parse(value: &str) -> Result<Self, WorkbenchError> {
        match value.split_once(':') {
            Some(("conversation", id)) if !id.is_empty() => Ok(Self::Conversation(id.into())),
            Some(("worker", id)) if !id.is_empty() => Ok(Self::Worker(id.into())),
            Some(("reconciliation", id)) if !id.is_empty() => Ok(Self::Reconciliation(id.into())),
            _ => Err(WorkbenchError::RecoveryRequired(
                "An agent workspace record names an unknown owner.".into(),
            )),
        }
    }
}

/// How a workspace relates to its specification between turns (REQ-102.1). The running turn is
/// kept separately on the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettledState {
    /// The copy equals the specification at its base.
    Synced,
    /// The record's pending proposal describes the copy's delta from its base.
    Collected,
    /// A decision or an external change requires synchronization before the next turn.
    NeedsSync,
    /// The copy cannot be trusted; the next turn recreates it.
    Unverifiable,
}

impl SettledState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "Synced",
            Self::Collected => "Collected",
            Self::NeedsSync => "NeedsSync",
            Self::Unverifiable => "Unverifiable",
        }
    }

    fn parse(value: &str) -> Result<Self, WorkbenchError> {
        match value {
            "Synced" => Ok(Self::Synced),
            "Collected" => Ok(Self::Collected),
            "NeedsSync" => Ok(Self::NeedsSync),
            "Unverifiable" => Ok(Self::Unverifiable),
            _ => Err(WorkbenchError::RecoveryRequired(
                "An agent workspace record has an unknown state.".into(),
            )),
        }
    }
}

/// One base file: the live specification file the copy was made equal to.
pub(crate) type BaseEntry = crate::review::SourceEntry;

/// One context's workspace record (`agent_workspaces`, DD-01). Paths are relative and the root
/// is named by identity, never by an absolute path (REQ-108.3). Every write of the record also
/// records when the workspace was last used (`last_used_at`), which orders the storage budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceRecord {
    pub context_id: String,
    pub owner: WorkspaceOwner,
    pub specification_id: String,
    pub settled: SettledState,
    /// The turn that holds the workspace now (REQ-102.1); set at admission, cleared by the run's
    /// terminal save. Preparation keeps it as it found it.
    pub running_run_id: Option<String>,
    /// The running turn's copy holds the pending proposal's entries (D17).
    pub carried: bool,
    /// The live specification root's identity at the last synchronization.
    pub root_identity: String,
    /// The live files at the last synchronization, sorted by path.
    pub base: Vec<BaseEntry>,
    /// The [`live_stamp`] of each base file as that synchronization read it, by path. A live file
    /// whose stamp still matches is not read again (DD-02); a base file without one is.
    pub base_stamps: BTreeMap<String, String>,
    /// `review::base_revision` over `base`.
    pub base_revision: String,
    /// The pending proposal the copy carries.
    pub proposal_id: Option<String>,
    /// What happened since the context's previous turn (DD-07).
    pub notes: Vec<WorkspaceNote>,
    pub synced_at: String,
    /// The copy's files as the last synchronization left them, sorted by path.
    pub copy: Vec<CopyFile>,
}

/// One base entry as the `base` column stores it: the entry and, when known, the live file's
/// [`live_stamp`] at the synchronization that read it.
#[derive(Serialize, Deserialize)]
struct StoredBaseEntry {
    #[serde(flatten)]
    entry: BaseEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stamp: Option<String>,
}

/// The metadata that shows a live specification file is unchanged since a synchronization read
/// it: its size, modification time and recorded identity. Any change means it is read and hashed
/// again.
fn live_stamp(metadata: &Metadata, identity: &str) -> String {
    format!(
        "{}:{}:{identity}",
        metadata.len(),
        platform::modified_time(metadata).as_nanoseconds()
    )
}

/// One file of the copy as a synchronization left it: the bytes it holds and the [`stamp`] that
/// shows it is untouched since. A file whose stamp still matches is not read again (DD-02).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CopyFile {
    pub relative_path: String,
    pub digest: String,
    pub stamp: String,
}

/// The metadata that shows a copy file is untouched: its size, modification time and volume file
/// index. Any change means its bytes are read and hashed again.
fn stamp(metadata: &Metadata, index: platform::FileIndex) -> String {
    format!(
        "{}:{}:{:x}:{:x}",
        metadata.len(),
        platform::modified_time(metadata).as_nanoseconds(),
        index.device,
        index.file
    )
}

/// One derived file and its kind: the proposal evidence entry (A2), owned by `review`.
pub(crate) use crate::review::{Entry, EntryKind};

/// Why a workspace file was left out of a derived proposal (REQ-101.2, REQ-101.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ExcludedReason {
    /// A link, or a file with more than one hard link.
    Link,
    /// Not a Markdown or configuration text file, or not UTF-8 text without null bytes (D8).
    NotText,
    /// Larger than the 2 MiB text limit.
    TooLarge,
    /// A name the source rules always skip (`.git`, `.peer-spec`, OS metadata, build folders).
    SkippedFolder,
    /// A name that cannot be a specification path.
    InvalidPath,
    /// An entry that could not be read as an ordinary file or folder.
    Unreadable,
    /// A file replaced by a folder of the same name, or a folder by a file: a proposal cannot
    /// install that change, so both sides are left out.
    FileFolderSwap,
    /// A file in a project discussion's `new-specification` folder outside the one
    /// `<root>/<folder>` the creation was read from (SPEC-026 D2).
    OutsideCreationFolder,
    /// A file of the project outside the specification folder that changed during an in-place
    /// turn (SPEC-035 D5), by the agent or anything else, and how; its path is relative to the
    /// repository or project root. Listed only, without lines: the turn change and its Undo cover
    /// the specification folder.
    OutsideSpecification(OutsideChange),
}

/// How a file outside the specification folder differs after an in-place turn from before it,
/// known from the file's size and modification time alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum OutsideChange {
    /// Absent before the turn.
    Added,
    /// Present before and after, with another size or modification time.
    Modified,
    /// Absent after the turn.
    Deleted,
}

/// One workspace entry left out of a derived proposal, with its reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExcludedFile {
    pub relative_path: String,
    pub reason: ExcludedReason,
}

/// What happened to a context's workspace since its previous turn (REQ-102.7, DD-07); the next
/// turn's instructions state each one. JSON: `{"kind": "<Variant>", ...fields}` (A7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind")]
pub enum WorkspaceNote {
    Accepted {
        proposal_id: String,
        paths: Vec<String>,
    },
    PartlyAccepted {
        proposal_id: String,
        kept: Vec<String>,
        remaining: Vec<String>,
    },
    Rejected {
        proposal_id: String,
    },
    AlreadySatisfied {
        proposal_id: String,
    },
    Conflicted {
        proposal_id: String,
        paths: Vec<String>,
    },
    Reverted {
        proposal_id: String,
        inverse_id: String,
    },
    RecoveryResolved {
        proposal_id: String,
        action: crate::review::SourceRecoveryAction,
    },
    HostDecided {
        proposal_id: String,
        accepted: bool,
    },
    Excluded {
        files: Vec<ExcludedFile>,
    },
    /// Workspace changes a synchronization undid: unfinished edits of a stopped turn, an Ask
    /// turn's writes, stray writes, links (REQ-101.5, REQ-102.2).
    Discarded {
        paths: Vec<String>,
    },
    Reapplied {
        proposal_id: String,
        paths: Vec<String>,
    },
    /// No entry was re-applied because `blocking` could not be; `skipped` were not tried.
    NotReapplied {
        proposal_id: String,
        blocking: Vec<String>,
        skipped: Vec<String>,
    },
    /// The copy was missing or unverifiable and was made again; edits it held are lost.
    Recreated,
    /// The turn's proposal may still contain the edits of `proposal_id`, which was rejected while
    /// the turn ran (REQ-102.6).
    MayContainRejected {
        proposal_id: String,
    },
}

/// A proposal's entries, to carry into a workspace (the context's pending proposal, or the
/// proposal a refinement turn starts from).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingEntries {
    pub proposal_id: String,
    pub entries: Vec<Entry>,
}

/// The live specification a workspace copies, as the run's admission recorded it.
#[derive(Clone, Debug)]
pub(crate) struct SpecificationRoot {
    pub specification_id: String,
    /// The canonical absolute path of the live specification folder.
    pub path: PathBuf,
    /// Its recorded identity; a replaced folder is refused.
    pub identity: String,
}

/// The inputs of one turn's workspace preparation.
pub(crate) struct PreparationRequest<'a> {
    pub context_id: &'a str,
    pub owner: &'a WorkspaceOwner,
    /// The record read before preparation, or `None` for the context's first turn.
    pub record: Option<WorkspaceRecord>,
    pub specification: &'a SpecificationRoot,
    /// The context's pending proposal, only while it is still pending.
    pub pending: Option<&'a PendingEntries>,
    /// The decided proposal a `NeedsSync` record names: its edits were collected, so resetting
    /// them away is synchronization, not a discard.
    pub collected: Option<&'a PendingEntries>,
    /// The proposal a refinement turn applies into the workspace (REQ-102.9).
    pub refine: Option<&'a PendingEntries>,
}

/// A prepared workspace: the record to write, the notes for the turn's instructions and the
/// working directory. The record's own notes are empty: [`Self::notes`] carries them into the
/// turn's frozen context.
#[derive(Debug)]
pub(crate) struct Preparation {
    pub record: WorkspaceRecord,
    /// The record's notes since the previous turn, then this synchronization's.
    pub notes: Vec<WorkspaceNote>,
    /// `<data dir>/agent-workspaces/<context id>/specification`, canonical
    /// ([`session_working_directory`]).
    pub working_directory: PathBuf,
    trash: Option<PathBuf>,
}

/// A turn's derived change (DD-03).
#[derive(Debug)]
pub(crate) struct Derivation {
    pub proposal: DerivedProposal,
    pub excluded: Vec<ExcludedFile>,
}

/// The entries a turn derived, or why no proposal can carry them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DerivedProposal {
    /// Entries sorted by path; empty when nothing changed. Their after objects are installed.
    Entries(Vec<Entry>),
    /// More than 2,000 entries or 4 MiB of after text (REQ-101.3): the turn publishes no
    /// proposal and says why.
    TooLarge {
        entry_count: usize,
        after_text_bytes: u64,
    },
}

/// Reads one context's workspace record.
pub(crate) fn load(
    connection: &Connection,
    context_id: &str,
) -> Result<Option<WorkspaceRecord>, WorkbenchError> {
    let row = connection
        .query_row(
            "SELECT owner,specification_id,settled_state,running_run_id,carried,root_identity,
                    base,base_revision,proposal_id,notes,synced_at,copy_files
             FROM agent_workspaces WHERE context_id=?1",
            [context_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, bool>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                    row.get::<_, String>(11)?,
                ))
            },
        )
        .optional()?;
    let Some((
        owner,
        specification_id,
        settled,
        running_run_id,
        carried,
        root_identity,
        base,
        base_revision,
        proposal_id,
        notes,
        synced_at,
        copy,
    )) = row
    else {
        return Ok(None);
    };
    let stored: Vec<StoredBaseEntry> = serde_json::from_str(&base)?;
    let base_stamps = stored
        .iter()
        .filter_map(|stored| {
            let stamp = stored.stamp.clone()?;
            Some((stored.entry.relative_path.clone(), stamp))
        })
        .collect();
    let base = stored.into_iter().map(|stored| stored.entry).collect();
    Ok(Some(WorkspaceRecord {
        context_id: context_id.into(),
        owner: WorkspaceOwner::parse(&owner)?,
        specification_id,
        settled: SettledState::parse(&settled)?,
        running_run_id,
        carried,
        root_identity,
        base,
        base_stamps,
        base_revision,
        proposal_id,
        notes: serde_json::from_str(&notes)?,
        synced_at,
        copy: serde_json::from_str(&copy)?,
    }))
}

/// Writes one context's workspace record, replacing the previous one, and records it as used now.
/// The caller's transaction decides when it becomes visible; until it commits the previous record
/// stays.
pub(crate) fn store(
    connection: &Connection,
    record: &WorkspaceRecord,
) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO agent_workspaces(context_id,owner,specification_id,settled_state,
             running_run_id,carried,root_identity,base,base_revision,proposal_id,notes,synced_at,
             copy_files,last_used_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         ON CONFLICT(context_id) DO UPDATE SET owner=excluded.owner,
             specification_id=excluded.specification_id,settled_state=excluded.settled_state,
             running_run_id=excluded.running_run_id,carried=excluded.carried,
             root_identity=excluded.root_identity,base=excluded.base,
             base_revision=excluded.base_revision,proposal_id=excluded.proposal_id,
             notes=excluded.notes,synced_at=excluded.synced_at,copy_files=excluded.copy_files,
             last_used_at=excluded.last_used_at",
        params![
            record.context_id,
            record.owner.encode(),
            record.specification_id,
            record.settled.as_str(),
            record.running_run_id,
            record.carried,
            record.root_identity,
            serde_json::to_string(
                &record
                    .base
                    .iter()
                    .map(|entry| StoredBaseEntry {
                        entry: entry.clone(),
                        stamp: record.base_stamps.get(&entry.relative_path).cloned(),
                    })
                    .collect::<Vec<_>>()
            )?,
            record.base_revision,
            record.proposal_id,
            serde_json::to_string(&record.notes)?,
            record.synced_at,
            serde_json::to_string(&record.copy)?,
            now(),
        ],
    )?;
    Ok(())
}

/// The current UTC time as the record's timestamps store it.
fn now() -> String {
    crate::diagnostics_log::utc_timestamp(std::time::SystemTime::now())
}

/// Removes a closed context's record, in the transaction that closes the context. Its files are
/// removed after commit with [`remove_files`] or, once the folder has no record, by storage
/// maintenance.
pub(crate) fn forget(connection: &Connection, context_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "DELETE FROM agent_workspaces WHERE context_id=?1",
        [context_id],
    )?;
    Ok(())
}

/// Removes the workspace record of the discussion's agent context, in the transaction that ends
/// that context (the discussion is deleted, or Start fresh resets it). Returns the context, whose
/// folder the caller removes after commit with [`remove_closed_files`].
pub(crate) fn forget_conversation_context(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let context_id = connection
        .query_row(
            "SELECT context_id FROM agent_contexts WHERE conversation_id=?1",
            [conversation_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    if let Some(context_id) = &context_id {
        forget(connection, context_id)?;
    }
    Ok(context_id)
}

/// Removes a context's workspace folder, outside the writer. A missing folder is already removed.
pub(crate) fn remove_files(data_directory: &Path, context_id: &str) -> Result<(), WorkbenchError> {
    files::remove_owned_tree(&context_directory(data_directory, context_id)?)
}

/// Ends a closed context's Claude Code process (SPEC-026 D10), which works in its folder, then
/// removes the context's workspace folder after the commit that forgot its record (REQ-102.11).
/// A folder that cannot be removed yet (a lingering process holds a file) is left to storage
/// maintenance, which removes a workspace folder without a record; closing the context never
/// fails for it.
pub(crate) fn remove_closed_files(core: &crate::CoreState, context_id: &str) {
    core.claude_processes().stop(context_id);
    if let Err(error) = remove_files(core.directory(), context_id) {
        crate::diagnostics_log::warning(
            "agent workspace",
            format_args!("A closed context's workspace is left for storage maintenance: {error}"),
        );
    }
}

/// Reserves the context's workspace for the admitted `run_id`, in the admission transaction
/// (DD-02): from then on no other turn and no storage maintenance touches it until the run's
/// terminal save [`release`]s it. A context without a record (its first turn) has nothing to
/// reserve yet: maintenance keeps the folder of a context with a live run, and the turn's
/// preparation writes the record. No file is touched.
///
/// Errors: `Conflict` when another run that still holds its reservation holds the workspace.
pub(crate) fn reserve(
    connection: &Connection,
    context_id: &str,
    run_id: &str,
) -> Result<(), WorkbenchError> {
    let held: Option<Option<String>> = connection
        .query_row(
            "SELECT running_run_id FROM agent_workspaces WHERE context_id=?1",
            [context_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(held) = held else {
        return Ok(());
    };
    if let Some(other) = held.filter(|other| other != run_id) {
        let live: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1)",
            [&other],
            |row| row.get(0),
        )?;
        if live {
            return Err(WorkbenchError::Conflict(
                "Another agent turn of this context is still using its workspace.".into(),
            ));
        }
    }
    connection.execute(
        "UPDATE agent_workspaces SET running_run_id=?2,last_used_at=?3 WHERE context_id=?1",
        params![context_id, run_id, now()],
    )?;
    Ok(())
}

/// Prepares the workspace `run` holds for its turn (DD-02 step 1), on the run's thread: reads the
/// record and, for a `Collected` workspace, the pending proposal's entries in one read, then
/// synchronizes the copy with [`prepare`] without the writer. A refinement turn passes the
/// entries of the proposal it refines as `refine` (REQ-102.9): the copy is reset to the
/// specification with them applied, or the turn is refused. The caller records the result with
/// [`record_preparation`] in its capture-publication transaction.
///
/// Errors: the record is held by another run (`RecoveryRequired`); those of [`prepare`].
pub(crate) fn prepare_turn(
    core: &crate::CoreState,
    run: &super::AgentRun,
    owner: &WorkspaceOwner,
    specification: &SpecificationRoot,
    refine: Option<&PendingEntries>,
    cancellation: &Cancellation,
) -> Result<Preparation, WorkbenchError> {
    let (record, pending, collected) = {
        let reads = core.reads()?;
        let record = load(&reads, &run.context_id)?;
        if record
            .as_ref()
            .is_some_and(|record| record.running_run_id.as_deref() != Some(run.run_id.as_str()))
        {
            return Err(WorkbenchError::RecoveryRequired(
                "The agent workspace is not reserved for this turn.".into(),
            ));
        }
        let (pending, collected) = match record.as_ref() {
            Some(record) if record.settled == SettledState::Collected => {
                match &record.proposal_id {
                    Some(id) => {
                        let carried = crate::review::carried_proposal(&reads, id)?;
                        let pending = carried.pending.then(|| PendingEntries {
                            proposal_id: id.clone(),
                            entries: carried.entries,
                        });
                        (pending, None)
                    }
                    None => (None, None),
                }
            }
            Some(WorkspaceRecord {
                settled: SettledState::NeedsSync,
                proposal_id: Some(id),
                ..
            }) => {
                let carried = crate::review::carried_proposal(&reads, id)?;
                let collected = PendingEntries {
                    proposal_id: id.clone(),
                    entries: carried.entries,
                };
                (None, Some(collected))
            }
            _ => (None, None),
        };
        (record, pending, collected)
    };
    prepare(
        core.directory(),
        PreparationRequest {
            context_id: &run.context_id,
            owner,
            record,
            specification,
            pending: pending.as_ref(),
            collected: collected.as_ref(),
            refine,
        },
        core.objects(),
        cancellation,
    )
}

/// Writes a prepared workspace's record held by `run_id`, inside the capture-publication
/// transaction (DD-02 step 5), with its notes cleared: they travel in the turn's frozen context.
///
/// Errors: `Conflict` when the record changed since the preparation read it (it was forgotten,
/// or another run holds it); the preparation's files are then left for the next turn to check.
pub(crate) fn record_preparation(
    connection: &Connection,
    run_id: &str,
    preparation: &Preparation,
) -> Result<(), WorkbenchError> {
    let current: Option<Option<String>> = connection
        .query_row(
            "SELECT running_run_id FROM agent_workspaces WHERE context_id=?1",
            [&preparation.record.context_id],
            |row| row.get(0),
        )
        .optional()?;
    let held = match (current, preparation.record.running_run_id.as_deref()) {
        // The context's first turn: no record existed when it was prepared, and none since.
        (None, None) => true,
        (Some(Some(current)), Some(prepared)) => current == run_id && prepared == run_id,
        _ => false,
    };
    if !held {
        return Err(WorkbenchError::Conflict(
            "The agent workspace changed while this turn was being prepared.".into(),
        ));
    }
    let mut record = preparation.record.clone();
    record.running_run_id = Some(run_id.into());
    store(connection, &record)
}

/// Records `note` for the next turn of the context that produced `proposal_id` (DD-04,
/// REQ-102.6), inside the transaction that records the decision, and marks its workspace
/// `NeedsSync` when the decided proposal is the one the record carries, whether or not a turn of
/// that context runs: a running turn's derivation decides what it publishes, and the next turn
/// start resets the copy. Deciding an older proposal of the context leaves the settled state, so
/// the carried pending proposal stays carried; a specification that the decision changed is
/// found by the next turn start, which resets onto it and re-applies the pending entries. No file
/// is touched; a proposal without a local producing context (a peer's publication) marks nothing.
/// A decision on a revert inverse marks the context of the proposal it reverts.
pub(crate) fn note_decision(
    connection: &Connection,
    proposal_id: &str,
    note: &WorkspaceNote,
) -> Result<(), WorkbenchError> {
    // A revert inverse has no run: its producer is the proposal it reverts, followed through
    // inverses of inverses to the proposal a run published (SPEC-016 DD-04).
    connection.execute(
        "WITH RECURSIVE chain(id,run_id,reverted) AS (
             SELECT id,run_id,reverted_proposal_id FROM proposals WHERE id=?1
             UNION ALL
             SELECT p.id,p.run_id,p.reverted_proposal_id FROM proposals p
                 JOIN chain c ON p.id=c.reverted
         ), producer AS (
             SELECT c.id,json_extract(r.snapshot,'$.context_id') AS context_id
             FROM chain c JOIN agent_runs r ON r.id=c.run_id
         )
         UPDATE agent_workspaces SET
             settled_state=CASE WHEN proposal_id=(SELECT id FROM producer)
                 THEN 'NeedsSync' ELSE settled_state END,
             notes=json_insert(notes,'$[#]',json(?2)),last_used_at=?3
         WHERE context_id=(SELECT context_id FROM producer)",
        params![proposal_id, serde_json::to_string(note)?, now()],
    )?;
    Ok(())
}

/// The working directory of a context's turns: `<data dir>/agent-workspaces/<id>/specification`.
pub(crate) fn working_directory(
    data_directory: &Path,
    context_id: &str,
) -> Result<PathBuf, WorkbenchError> {
    Ok(context_directory(data_directory, context_id)?.join(SPECIFICATION_FOLDER))
}

/// The existing working directory of a context as its provider session is given it: canonical,
/// like the run's capture and scratch. Codex records a thread's working directory canonically and
/// reports that spelling when the thread is resumed, so a data directory reached through a link
/// or a redirected folder would otherwise read as another directory and refuse the context.
pub(crate) fn session_working_directory(
    data_directory: &Path,
    context_id: &str,
) -> Result<PathBuf, WorkbenchError> {
    Ok(platform::canonicalize(&working_directory(
        data_directory,
        context_id,
    )?)?)
}

pub(super) fn context_directory(
    data_directory: &Path,
    context_id: &str,
) -> Result<PathBuf, WorkbenchError> {
    uuid::Uuid::parse_str(context_id).map_err(|_| {
        WorkbenchError::InvalidInput("An agent context needs a UUID identity.".into())
    })?;
    Ok(data_directory.join(WORKSPACES_DIRECTORY).join(context_id))
}

/// Makes the context's workspace ready for a turn (DD-02), on the run's thread without the
/// writer. The copy is continued when it holds exactly what its settled state says and the
/// specification is unchanged since its base; otherwise it is reset to the current specification
/// and, for a `Collected` workspace, the pending proposal's entries are re-applied all or none.
/// A missing or unverifiable copy is recreated, and so is a copy the reset cannot address or
/// change in place: one deeper or larger than a walk may go, one holding an unreadable entry, or
/// one in which a folder lost the owner's write permission. Only files whose stamp changed since
/// the last synchronization are read. Files within the buffered read limit are installed as
/// objects; larger files are hashed and copied in bounded chunks without retaining an object.
///
/// Errors: the specification folder was replaced (`Conflict`), exceeds the traversal limits
/// (`Limit`) or changed while it was copied (`Conflict`); a refinement whose entries cannot all
/// be applied is refused (`Conflict`, naming the files); cancellation (`Cancelled`). Nothing is
/// recorded: the caller writes [`Preparation::record`] in its own transaction, then calls
/// [`finish_preparation`].
pub(crate) fn prepare(
    data_directory: &Path,
    request: PreparationRequest<'_>,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<Preparation, WorkbenchError> {
    let PreparationRequest {
        context_id,
        owner,
        record,
        specification,
        pending,
        collected,
        refine,
    } = request;
    if let Some(record) = &record
        && (record.context_id != context_id
            || &record.owner != owner
            || record.specification_id != specification.specification_id)
    {
        return Err(WorkbenchError::RecoveryRequired(
            "The agent workspace record belongs to another context or specification.".into(),
        ));
    }
    let context_path = context_directory(data_directory, context_id)?;
    let source = files::open_root(&specification.path, Some(&specification.identity))?;
    let previous = record
        .as_ref()
        .filter(|record| record.root_identity == specification.identity);
    let (current, current_stamps) =
        specification_entries(&source, previous, objects, cancellation)?;
    let context = open_context(&context_path)?;
    remove_leftover_trash(&context, &context_path, cancellation)?;
    let sync_id = uuid::Uuid::new_v4().to_string();
    let mut trash = Trash::new(context_path.join(format!("{TRASH_PREFIX}{sync_id}")));
    let working_directory = context_path.join(SPECIFICATION_FOLDER);
    let workspace = match files::open_child(&context, SPECIFICATION_FOLDER, true) {
        Ok(root) => Some(root),
        Err(error) => match platform::open_refusal(&error) {
            Some(OpenRefusal::NotFound) => None,
            // A link or a file in place of the copy: move it aside unopened and recreate.
            Some(OpenRefusal::Link | OpenRefusal::NotADirectory) => {
                trash.take(&context, &context, SPECIFICATION_FOLDER)?;
                None
            }
            // A folder the owner can no longer open: move it aside and recreate.
            _ => {
                set_copy_aside(&context, &working_directory, &mut trash)?;
                None
            }
        },
    };
    let recorded = record.as_ref().map_or(&[][..], |record| &record.copy[..]);
    let observed = match &workspace {
        Some(root) => match Observed::walk(root, recorded, cancellation) {
            Ok(observed) => Some(observed),
            // Deeper or larger than the walk may go, or not listable: replaced whole below.
            Err(WorkbenchError::Limit(_) | WorkbenchError::Io(_)) => None,
            Err(error) => return Err(error),
        },
        None => None,
    };
    let mut notes = record
        .as_ref()
        .map(|record| record.notes.clone())
        .unwrap_or_default();
    let pending = pending.filter(|pending| {
        record.as_ref().is_some_and(|record| {
            record.settled == SettledState::Collected
                && record.proposal_id.as_deref() == Some(pending.proposal_id.as_str())
        })
    });

    // The files the settled state says the copy holds, and what differs from them.
    let mut differences = Vec::new();
    let mut expected = None;
    // What differs from the copy's collected state: the base with the decided proposal's edits
    // when a `NeedsSync` record names one, else `differences`. Only these paths are discarded.
    let mut uncollected = None;
    if let (Some(record), Some(observed), Some(root)) = (&record, &observed, &workspace) {
        let base = from_base(&record.base)?;
        if let Some(collected) = collected.filter(|collected| {
            record.settled == SettledState::NeedsSync
                && record.proposal_id.as_deref() == Some(collected.proposal_id.as_str())
        }) && let Ok(files) = reapplied(&base, collected)
        {
            uncollected = Some(observed.differences(root, &files, cancellation)?);
        }
        match pending.map(|pending| reapplied(&base, pending)) {
            None => {
                differences = observed.differences(root, &base, cancellation)?;
                expected = Some(base);
            }
            Some(Ok(files)) => {
                differences = observed.differences(root, &files, cancellation)?;
                expected = Some(files);
            }
            // Entries derived against this base always apply to it; if they do not, what the
            // copy should hold is unknown and the reset below reports what it re-applies.
            Some(Err(_)) => differences = observed.differences(root, &base, cancellation)?,
        }
    }
    let continuable = refine.is_none()
        && expected.is_some()
        && observed.as_ref().is_some_and(Observed::addressable)
        && differences.is_empty()
        && record.as_ref().is_some_and(|record| {
            record.base == current
                && record.root_identity == specification.identity
                && match record.settled {
                    SettledState::Synced => true,
                    SettledState::Collected => pending.is_some(),
                    SettledState::NeedsSync | SettledState::Unverifiable => false,
                }
        });
    if continuable
        && let (Some(record), Some(observed), Some(expected)) = (&record, &observed, &expected)
    {
        let mut record = record.clone();
        record.carried = record.settled == SettledState::Collected;
        record.notes = Vec::new();
        record.base_stamps = current_stamps;
        // The copy holds every expected file; a file only touched is not read again next time.
        record.copy = observed.copy_files(expected);
        return Ok(Preparation {
            record,
            notes,
            working_directory: session_working_directory(data_directory, context_id)?,
            trash: None,
        });
    }

    // Reset: the target is the current specification, plus the carried entries when every one
    // of them still applies (REQ-102.5, D17).
    let specification_files = from_base(&current)?;
    let mut target = specification_files.clone();
    let mut settled = SettledState::Synced;
    let mut proposal_id = None;
    if let Some(refine) = refine {
        target = reapplied(&specification_files, refine).map_err(|refusal| {
            WorkbenchError::Conflict(format!(
                "The proposal cannot be refined because these files changed: {}.",
                refusal.blocking.join(", ")
            ))
        })?;
        notes.push(WorkspaceNote::Reapplied {
            proposal_id: refine.proposal_id.clone(),
            paths: entry_paths(refine),
        });
        settled = SettledState::Collected;
        proposal_id = Some(refine.proposal_id.clone());
    } else if let Some(pending) = pending {
        match reapplied(&specification_files, pending) {
            Ok(files) => {
                target = files;
                notes.push(WorkspaceNote::Reapplied {
                    proposal_id: pending.proposal_id.clone(),
                    paths: entry_paths(pending),
                });
                settled = SettledState::Collected;
                proposal_id = Some(pending.proposal_id.clone());
            }
            Err(refusal) => notes.push(WorkspaceNote::NotReapplied {
                proposal_id: pending.proposal_id.clone(),
                blocking: refusal.blocking,
                skipped: refusal.skipped,
            }),
        }
    }

    let mut reset = None;
    if let (Some(root), Some(observed)) = (&workspace, &observed)
        && observed.addressable()
    {
        let discarded = observed.discarded(
            root,
            uncollected.as_ref().unwrap_or(&differences),
            &target,
            cancellation,
        )?;
        match observed.reset(
            root,
            &context,
            &target,
            &mut trash,
            &source,
            objects,
            cancellation,
        ) {
            Ok(copy) => {
                if !discarded.is_empty() {
                    notes.push(WorkspaceNote::Discarded { paths: discarded });
                }
                reset = Some(copy);
            }
            // An entry the copy cannot change in place (a folder without the owner's write
            // permission, a file the platform refuses to move): the copy is replaced whole.
            Err(WorkbenchError::Io(_)) => {}
            Err(error) => return Err(error),
        }
    }
    let copy = match reset {
        Some(copy) => copy,
        None => {
            if let Some(root) = workspace {
                drop(root);
                set_copy_aside(&context, &working_directory, &mut trash)?;
            }
            if record.is_some() {
                notes.push(WorkspaceNote::Recreated);
            }
            platform::create_child_directory(
                &context,
                SPECIFICATION_FOLDER.as_ref(),
                AccessMode::SHARED_DIRECTORY,
            )?;
            let root = files::open_child(&context, SPECIFICATION_FOLDER, true)?;
            write_target(
                &root,
                &target,
                &HashMap::new(),
                &source,
                objects,
                cancellation,
            )?
        }
    };
    let carried = settled == SettledState::Collected;
    Ok(Preparation {
        record: WorkspaceRecord {
            context_id: context_id.into(),
            owner: owner.clone(),
            specification_id: specification.specification_id.clone(),
            settled,
            running_run_id: record.and_then(|record| record.running_run_id),
            carried,
            root_identity: specification.identity.clone(),
            base_revision: crate::review::base_revision(&current),
            base: current,
            base_stamps: current_stamps,
            proposal_id,
            notes: Vec::new(),
            synced_at: now(),
            copy,
        },
        notes,
        working_directory: session_working_directory(data_directory, context_id)?,
        trash: trash.created(),
    })
}

/// Removes what the preparation moved out of the copy, after its record was written. A failure
/// leaves the folder for the next preparation of the context, which removes leftover trash first.
pub(crate) fn finish_preparation(preparation: &Preparation) -> Result<(), WorkbenchError> {
    match &preparation.trash {
        Some(trash) => files::remove_owned_tree(trash),
        None => Ok(()),
    }
}

/// Moves the copy, or whatever folder is in its place, into the trash. The owner's access to it is
/// restored first: on Unix a folder moves to another parent only while the owner may write it.
fn set_copy_aside(
    context: &File,
    working_directory: &Path,
    trash: &mut Trash,
) -> Result<(), WorkbenchError> {
    platform::allow_owner_removal(working_directory)?;
    trash.take(context, context, SPECIFICATION_FOLDER)
}

/// Compares the context's copy with its base after a completed turn (DD-03), on the run's thread
/// without the writer. Every changed path becomes one entry; links, non-text and oversized files,
/// skipped folders and unreadable entries are excluded with their reasons and never fail the
/// derivation. After objects of a proposal within the bounds are installed.
///
/// The record must be held by `run_id` (its `running_run_id`): only the turn's own preparation
/// synchronizes a held workspace and decisions never change its base, so the record's base is the
/// base the turn started from.
///
/// Errors: the workspace is not held by this run (`RecoveryRequired`), the copy is missing
/// (`NotFound`), resource limits of the walk (`Limit`), cancellation (`Cancelled`).
pub(crate) fn derive(
    data_directory: &Path,
    record: &WorkspaceRecord,
    run_id: &str,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<Derivation, WorkbenchError> {
    if record.running_run_id.as_deref() != Some(run_id) {
        return Err(WorkbenchError::RecoveryRequired(
            "The agent workspace is not held by this turn, so its edits cannot be attributed to it.".into(),
        ));
    }
    let root = files::open_root(
        &working_directory(data_directory, &record.context_id)?,
        None,
    )?;
    let walk = files::derivation_walk(&root, cancellation)?;
    let base: HashMap<&str, &BaseEntry> = record
        .base
        .iter()
        .map(|entry| (entry.relative_path.as_str(), entry))
        .collect();
    let copy: HashMap<&str, &CopyFile> = record
        .copy
        .iter()
        .map(|file| (file.relative_path.as_str(), file))
        .collect();
    let mut excluded: Vec<ExcludedFile> = walk
        .excluded
        .iter()
        .map(|(path, reason)| ExcludedFile {
            relative_path: path.clone(),
            reason: match reason {
                WalkExclusion::Link => ExcludedReason::Link,
                WalkExclusion::SkippedFolder => ExcludedReason::SkippedFolder,
                WalkExclusion::InvalidPath => ExcludedReason::InvalidPath,
                WalkExclusion::Unreadable => ExcludedReason::Unreadable,
            },
        })
        .collect();
    let excluded_labels: HashSet<&str> = walk
        .excluded
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    let mut present: HashSet<&str> = HashSet::new();
    let mut entries = Vec::new();
    let mut after_text_bytes = 0_u64;
    for file in &walk.files {
        let path = file.relative.as_str();
        present.insert(path);
        let before = base.get(path).copied();
        let size = file.metadata.len();
        let mut bytes = None;
        if let Some(before) = before
            && before.size as u64 == size
        {
            // Untouched since the synchronization that wrote the base bytes: not read again.
            if copy.get(path).is_some_and(|copy| {
                copy.digest == before.digest && copy.stamp == stamp(&file.metadata, file.index)
            }) {
                continue;
            }
            if size > files::ASSET_LIMIT {
                match workspace_digest(&root, &file.relative, cancellation)? {
                    Some(digest) if digest == before.digest => continue,
                    Some(_) => {}
                    None => {
                        excluded.push(excluded_file(path, ExcludedReason::Unreadable));
                        continue;
                    }
                }
            } else {
                match read_workspace_file(&root, &file.relative, files::ASSET_LIMIT, cancellation)?
                {
                    Some(read) if files::digest(&read) == before.digest => continue,
                    Some(read) => bytes = Some(read),
                    None => {
                        excluded.push(excluded_file(path, ExcludedReason::Unreadable));
                        continue;
                    }
                }
            }
        }
        if !files::is_editable_text(path) {
            excluded.push(excluded_file(path, ExcludedReason::NotText));
            continue;
        }
        // A large base was streamed without a review object. Even a small replacement cannot
        // be reviewed or undone against missing before bytes; leave that file out explicitly.
        if size > files::TEXT_LIMIT
            || before.is_some_and(|before| before.size as u64 > files::ASSET_LIMIT)
        {
            excluded.push(excluded_file(path, ExcludedReason::TooLarge));
            continue;
        }
        let bytes = match bytes {
            Some(bytes) => bytes,
            None => {
                match read_workspace_file(&root, &file.relative, files::TEXT_LIMIT, cancellation)? {
                    Some(bytes) => bytes,
                    None => {
                        excluded.push(excluded_file(path, ExcludedReason::Unreadable));
                        continue;
                    }
                }
            }
        };
        if std::str::from_utf8(&bytes).is_err() || bytes.contains(&0) {
            excluded.push(excluded_file(path, ExcludedReason::NotText));
            continue;
        }
        let after_digest = files::digest(&bytes);
        after_text_bytes += bytes.len() as u64;
        if entries.len() < PROPOSAL_ENTRY_LIMIT && after_text_bytes <= PROPOSAL_TEXT_LIMIT {
            objects.install(&after_digest, &bytes)?;
        }
        entries.push(Entry {
            relative_path: path.into(),
            kind: if before.is_some() {
                EntryKind::Modified
            } else {
                EntryKind::Added
            },
            before_digest: before.map(|before| before.digest.clone()),
            after_digest: Some(after_digest),
        });
    }
    // A base file that is now a link or otherwise excluded, or that lies below an excluded folder
    // (a link, a skipped or an unreadable folder), is reported, not deleted. A proposal changes
    // only text files, so a missing base file that is not one (an image, an oversized file) is
    // reported as excluded and never deleted (REQ-101.2, REQ-101.3).
    for entry in &record.base {
        let path = entry.relative_path.as_str();
        let left_out = excluded_labels.contains(path)
            || path
                .match_indices('/')
                .any(|(end, _)| excluded_labels.contains(&path[..end]));
        if present.contains(path) || left_out {
            continue;
        }
        if !files::is_editable_text(path) {
            excluded.push(excluded_file(path, ExcludedReason::NotText));
        } else if entry.size as u64 > files::TEXT_LIMIT {
            excluded.push(excluded_file(path, ExcludedReason::TooLarge));
        } else {
            entries.push(Entry {
                relative_path: entry.relative_path.clone(),
                kind: EntryKind::Deleted,
                before_digest: Some(entry.digest.clone()),
                after_digest: None,
            });
        }
    }
    let swapped = file_folder_swaps(&entries);
    if !swapped.is_empty() {
        entries.retain(|entry| !swapped.contains(entry.relative_path.as_str()));
        excluded.extend(
            swapped
                .iter()
                .map(|path| excluded_file(path, ExcludedReason::FileFolderSwap)),
        );
    }
    entries.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    let proposal = if entries.len() > PROPOSAL_ENTRY_LIMIT || after_text_bytes > PROPOSAL_TEXT_LIMIT
    {
        DerivedProposal::TooLarge {
            entry_count: entries.len(),
            after_text_bytes,
        }
    } else {
        DerivedProposal::Entries(entries)
    };
    Ok(Derivation { proposal, excluded })
}

/// The paths of entries that replace a file by a folder of the same name (`Deleted` `adrs` with
/// `Added` `adrs/x.md`) or a folder by a file (the reverse): both sides of each, sorted. A
/// proposal cannot install either; installation, verification and recovery address a path as
/// one kind of entry throughout.
pub(crate) fn file_folder_swaps(entries: &[Entry]) -> std::collections::BTreeSet<String> {
    let paths: HashMap<&str, EntryKind> = entries
        .iter()
        .map(|entry| (entry.relative_path.as_str(), entry.kind))
        .collect();
    let mut swapped = std::collections::BTreeSet::new();
    for entry in entries {
        let path = entry.relative_path.as_str();
        for (end, _) in path.match_indices('/') {
            let folder = &path[..end];
            let replaced = match (paths.get(folder), entry.kind) {
                // A file deleted where an added file needs its folder.
                (Some(EntryKind::Deleted), EntryKind::Added) => true,
                // A file added where a deleted file's folder was.
                (Some(EntryKind::Added), EntryKind::Deleted) => true,
                _ => false,
            };
            if replaced {
                swapped.insert(folder.to_owned());
                swapped.insert(path.to_owned());
            }
        }
    }
    swapped
}

fn excluded_file(path: &str, reason: ExcludedReason) -> ExcludedFile {
    ExcludedFile {
        relative_path: path.into(),
        reason,
    }
}

/// What a completed turn's derivation publishes, decided in the output commit transaction
/// against the decisions recorded until then (DD-03 steps 5 and 6, D17).
#[derive(Debug)]
pub(crate) struct DerivationPlan {
    /// The record as the commit transaction read it, still held by the turn.
    record: WorkspaceRecord,
    /// The workspace carried the record's proposal and that proposal is still pending.
    carried_pending: bool,
    pub publication: PlannedPublication,
}

/// The publication a derivation leads to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PlannedPublication {
    /// A new proposal of `entries` against the turn's base.
    Publish {
        entries: Vec<Entry>,
        /// The base entries of the `Modified` and `Deleted` targets.
        inventory: Vec<BaseEntry>,
        root_identity: String,
        /// The carried proposal, while it is pending and in the turn's own discussion.
        predecessor_id: Option<String>,
        /// The carried proposal, when it was rejected while the turn ran (REQ-102.6).
        may_contain_rejected: Option<String>,
    },
    /// The entries equal the carried pending proposal's: no duplicate (REQ-102.4).
    Unchanged,
    /// No proposal: nothing changed, or the change exceeded the bounds (`changed`).
    Nothing { changed: bool },
}

/// Decides what the turn `run` publishes from its derived `proposal` (DD-03 step 5): nothing for
/// no entries or a change over the bounds; nothing new when the entries equal the carried pending
/// proposal's; otherwise a proposal that names the carried proposal as predecessor only while it
/// is pending, in the turn's discussion and carried (D17), and notes a carried proposal rejected
/// meanwhile. A turn whose admission `selected` a proposal of its discussion (a refinement, whose
/// workspace carries it) names that proposal as predecessor whatever its
/// state (REQ-102.9, REQ-102.10). `None` when the context's record is gone or no longer held by
/// the turn (the context was closed while it ran): the turn publishes nothing.
pub(crate) fn plan(
    connection: &Connection,
    run: &super::AgentRun,
    proposal: DerivedProposal,
    selected: Option<&str>,
) -> Result<Option<DerivationPlan>, WorkbenchError> {
    let Some(record) = load(connection, &run.context_id)?
        .filter(|record| record.running_run_id.as_deref() == Some(run.run_id.as_str()))
    else {
        return Ok(None);
    };
    let carried = match (&record.proposal_id, record.carried) {
        (Some(id), true) => Some((id.clone(), crate::review::carried_proposal(connection, id)?)),
        _ => None,
    };
    let carried_pending = carried.as_ref().is_some_and(|(_, carried)| carried.pending);
    let publication = match proposal {
        DerivedProposal::TooLarge { .. } => PlannedPublication::Nothing { changed: true },
        DerivedProposal::Entries(entries) if entries.is_empty() => {
            PlannedPublication::Nothing { changed: false }
        }
        DerivedProposal::Entries(entries)
            if carried
                .as_ref()
                .is_some_and(|(_, carried)| carried.pending && carried.entries == entries) =>
        {
            PlannedPublication::Unchanged
        }
        DerivedProposal::Entries(entries) => {
            let targets: HashSet<&str> = entries
                .iter()
                .filter(|entry| entry.kind != EntryKind::Added)
                .map(|entry| entry.relative_path.as_str())
                .collect();
            let inventory = record
                .base
                .iter()
                .filter(|entry| targets.contains(entry.relative_path.as_str()))
                .cloned()
                .collect();
            let predecessor_id = match selected {
                Some(selected) => Some(selected.to_owned()),
                None => carried.as_ref().and_then(|(id, carried)| {
                    (carried.pending && carried.conversation_id == run.conversation_id)
                        .then(|| id.clone())
                }),
            };
            // A refined proposal was chosen as it is, rejected or not.
            let may_contain_rejected = carried.as_ref().and_then(|(id, carried)| {
                (carried.rejected && selected != Some(id.as_str())).then(|| id.clone())
            });
            PlannedPublication::Publish {
                entries,
                inventory,
                root_identity: record.root_identity.clone(),
                predecessor_id,
                may_contain_rejected,
            }
        }
    };
    Ok(Some(DerivationPlan {
        record,
        carried_pending,
        publication,
    }))
}

/// Records the settled state a derivation leaves (DD-03 step 6), in the output commit
/// transaction: `Collected` with the new proposal when `published`; `Collected` kept when the
/// entries were unchanged; otherwise `Collected` only while the carried proposal is still pending,
/// a `Synced` copy stays `Synced` when nothing changed, and every other case needs
/// synchronization before the next turn. The running turn is left to the run's terminal save
/// ([`release`]).
pub(crate) fn record_derivation(
    connection: &Connection,
    plan: &DerivationPlan,
    published: Option<&str>,
) -> Result<(), WorkbenchError> {
    let record = &plan.record;
    let (settled, proposal_id) = match (published, &plan.publication) {
        (Some(id), _) => (SettledState::Collected, Some(id)),
        (None, PlannedPublication::Unchanged) => {
            (SettledState::Collected, record.proposal_id.as_deref())
        }
        (None, publication) => {
            let changed = !matches!(publication, PlannedPublication::Nothing { changed: false });
            let settled = match record.settled {
                SettledState::Collected if plan.carried_pending => SettledState::Collected,
                SettledState::Synced if !changed => SettledState::Synced,
                SettledState::Unverifiable => SettledState::Unverifiable,
                SettledState::Collected | SettledState::Synced | SettledState::NeedsSync => {
                    SettledState::NeedsSync
                }
            };
            (settled, record.proposal_id.as_deref())
        }
    };
    connection.execute(
        "UPDATE agent_workspaces SET settled_state=?2,proposal_id=?3,last_used_at=?4
         WHERE context_id=?1",
        params![record.context_id, settled.as_str(), proposal_id, now()],
    )?;
    Ok(())
}

/// Releases the workspace `run_id` holds, from the run's terminal save (DD-02 step 5), so
/// recovery and owner loss release it too. The settled state is left as derivation or the
/// decisions set it; an unheld workspace is unchanged.
pub(crate) fn release(connection: &Connection, run_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE agent_workspaces SET running_run_id=NULL,last_used_at=?2 WHERE running_run_id=?1",
        params![run_id, now()],
    )?;
    Ok(())
}

/// Replaces one file of a settled context's copy outside a turn (SPEC-024 D36, Keep this): the
/// copy's `path` must still hold the bytes of digest `expected` (the pending proposal's after
/// side); `bytes` are written through a fresh stage renamed over it. Returns the copy file as
/// [`record_revision`] records it. The caller holds the writer and has checked
/// [`require_carries`] in the transaction that records the revision, so no turn is admitted to the
/// copy while it changes; a turn's preparation verifies the copy against whatever record it finds,
/// so a revision that is never recorded leaves no trusted state behind.
///
/// Errors: the copy no longer holds `expected` (`Conflict`), file-system failures (`Io`).
pub(crate) fn replace_copy_file(
    data_directory: &Path,
    context_id: &str,
    path: &SpecPath,
    expected: &str,
    bytes: &[u8],
) -> Result<CopyFile, WorkbenchError> {
    let root = files::open_root(&working_directory(data_directory, context_id)?, None)?;
    let held = read_workspace_file(&root, path, files::TEXT_LIMIT, &Cancellation::new())?;
    if held.as_deref().map(files::digest).as_deref() != Some(expected) {
        return Err(WorkbenchError::Conflict(
            "The agent’s copy no longer holds this result.".into(),
        ));
    }
    let parent = files::create_folders(&root, path.parent().as_ref())?;
    files::replace_file(&parent, path.file_name(), bytes)?;
    let written = files::open_child(&parent, path.file_name(), false)?;
    Ok(CopyFile {
        relative_path: path.as_str().to_owned(),
        digest: files::digest(bytes),
        stamp: stamp(&written.metadata()?, platform::file_index(&written)?),
    })
}

/// The record of the settled context `context_id`, read in the caller's transaction, when it is
/// `Collected` with its pending proposal `revised` and no running turn: the state Keep this may
/// rewrite the copy in (SPEC-024 D36).
///
/// Errors: `Conflict` when a turn holds the workspace ("still cooking") or the record no longer
/// carries `revised`.
pub(crate) fn require_carries(
    connection: &Connection,
    context_id: &str,
    revised: &str,
) -> Result<WorkspaceRecord, WorkbenchError> {
    let Some(record) = load(connection, context_id)? else {
        return Err(WorkbenchError::Conflict(
            "The agent’s copy no longer holds this result.".into(),
        ));
    };
    if record.running_run_id.is_some() {
        return Err(WorkbenchError::Conflict(
            "Your agent is still cooking. Try again when it’s done.".into(),
        ));
    }
    if record.settled != SettledState::Collected || record.proposal_id.as_deref() != Some(revised) {
        return Err(WorkbenchError::Conflict(
            "The agent’s copy no longer holds this result.".into(),
        ));
    }
    Ok(record)
}

/// Records, in the caller's transaction, that the settled context `context_id` now carries
/// `revision`, a version of its pending proposal `revised` whose copy file `written` was replaced
/// by [`replace_copy_file`] (SPEC-024 D36). The record must still pass [`require_carries`].
///
/// Errors: those of [`require_carries`].
pub(crate) fn record_revision(
    connection: &Connection,
    context_id: &str,
    revised: &str,
    revision: &str,
    written: CopyFile,
) -> Result<(), WorkbenchError> {
    let mut record = require_carries(connection, context_id, revised)?;
    record.proposal_id = Some(revision.to_owned());
    match record
        .copy
        .iter_mut()
        .find(|file| file.relative_path == written.relative_path)
    {
        Some(file) => *file = written,
        None => {
            record.copy.push(written);
            record
                .copy
                .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        }
    }
    store(connection, &record)
}

/// Reads one workspace file for derivation. A file that changed, vanished or failed to read
/// while being read is `None`, reported by the caller as excluded; cancellation still fails.
fn read_workspace_file(
    root: &File,
    relative: &SpecPath,
    limit: u64,
    cancellation: &Cancellation,
) -> Result<Option<Vec<u8>>, WorkbenchError> {
    match files::read_verified_with_cancellation(root, relative, limit, cancellation) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        Err(_) => Ok(None),
    }
}

/// Hashes a workspace file without retaining its contents. Like a derivation read, an unstable
/// or unreadable file is excluded by its caller; cancellation still stops the operation.
fn workspace_digest(
    root: &File,
    relative: &SpecPath,
    cancellation: &Cancellation,
) -> Result<Option<String>, WorkbenchError> {
    match files::stream_verified_with_cancellation(
        root,
        relative,
        &mut std::io::sink(),
        cancellation,
    ) {
        Ok(file) => Ok(Some(file.digest)),
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        Err(_) => Ok(None),
    }
}

/// The live specification files: the new base (REQ-100.6), with each file's [`live_stamp`]. The
/// inventory must be complete. A file whose stamp equals the one `previous` recorded keeps its
/// verified entry without being read. Large files are hashed in bounded chunks; their bytes
/// remain on disk and are not installed as review objects.
fn specification_entries(
    root: &File,
    previous: Option<&WorkspaceRecord>,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<(Vec<BaseEntry>, BTreeMap<String, String>), WorkbenchError> {
    let recorded: HashMap<&str, &BaseEntry> = previous
        .map(|record| {
            record
                .base
                .iter()
                .map(|entry| (entry.relative_path.as_str(), entry))
                .collect()
        })
        .unwrap_or_default();
    let inventory = files::inventory_with_cancellation(root, cancellation)?.into_complete()?;
    let mut entries = Vec::with_capacity(inventory.len());
    let mut stamps = BTreeMap::new();
    for file in inventory {
        cancellation.check()?;
        let path = file.relative.as_str().to_owned();
        let opened = files::open_relative(root, &file.relative, false)?;
        let identity = files::identity(&opened)?;
        let stamp = live_stamp(&opened.metadata()?, &identity);
        drop(opened);
        let unchanged = previous
            .and_then(|record| record.base_stamps.get(&path))
            .is_some_and(|recorded| recorded == &stamp);
        let entry = match recorded.get(path.as_str()) {
            Some(entry) if unchanged => (*entry).clone(),
            _ if file.metadata.len() > files::ASSET_LIMIT => {
                let streamed = files::stream_verified_with_cancellation(
                    root,
                    &file.relative,
                    &mut std::io::sink(),
                    cancellation,
                )?;
                BaseEntry {
                    relative_path: path.clone(),
                    digest: streamed.digest,
                    identity: streamed.identity,
                    size: usize::try_from(streamed.size).map_err(|_| {
                        WorkbenchError::Limit(
                            "The file size cannot be represented on this host.".into(),
                        )
                    })?,
                }
            }
            _ => {
                let verified = files::read_verified_file_with_cancellation(
                    root,
                    &file.relative,
                    files::ASSET_LIMIT,
                    cancellation,
                )?;
                let digest = files::digest(&verified.bytes);
                objects.install(&digest, &verified.bytes)?;
                BaseEntry {
                    relative_path: path.clone(),
                    digest,
                    identity: verified.identity,
                    size: verified.bytes.len(),
                }
            }
        };
        stamps.insert(path, stamp);
        entries.push(entry);
    }
    Ok((entries, stamps))
}

/// Where the bytes of one file the copy must hold come from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TargetSource {
    /// The live specification file, verified against the digest again when copied.
    Specification,
    /// A retained object: a carried entry's after text.
    Object,
}

/// One file the copy must hold: its digest, its size when known, and where its bytes come from.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TargetFile {
    digest: String,
    size: Option<u64>,
    source: TargetSource,
}

type TargetFiles = BTreeMap<SpecPath, TargetFile>;

fn from_base(base: &[BaseEntry]) -> Result<TargetFiles, WorkbenchError> {
    base.iter()
        .map(|entry| {
            Ok((
                SpecPath::parse(&entry.relative_path)?,
                TargetFile {
                    digest: entry.digest.clone(),
                    size: Some(entry.size as u64),
                    source: TargetSource::Specification,
                },
            ))
        })
        .collect()
}

fn entry_paths(entries: &PendingEntries) -> Vec<String> {
    entries
        .entries
        .iter()
        .map(|entry| entry.relative_path.clone())
        .collect()
}

/// Why carried entries were not re-applied: the entries that could not be, and the rest.
struct ReapplyRefusal {
    blocking: Vec<String>,
    skipped: Vec<String>,
}

/// `files` with every entry applied, or none (REQ-102.5): `Added` where the path is absent,
/// `Modified` and `Deleted` where the file is still at the entry's before digest, and no written
/// file where the result has a folder of that name or a file in place of one of its folders (an
/// added `adrs/x.md` while `adrs` is a file). Shared by the `Collected` reset and refinement
/// (REQ-102.9).
fn reapplied(files: &TargetFiles, entries: &PendingEntries) -> Result<TargetFiles, ReapplyRefusal> {
    let mut result = files.clone();
    let mut blocking = Vec::new();
    let mut applied = Vec::new();
    let mut written = Vec::new();
    for entry in &entries.entries {
        let Ok(path) = SpecPath::parse(&entry.relative_path) else {
            blocking.push(entry.relative_path.clone());
            continue;
        };
        let current = files.get(&path).map(|file| file.digest.as_str());
        let applies = match entry.kind {
            EntryKind::Added => current.is_none() && entry.after_digest.is_some(),
            EntryKind::Modified => {
                current.is_some()
                    && current == entry.before_digest.as_deref()
                    && entry.after_digest.is_some()
            }
            EntryKind::Deleted => current.is_some() && current == entry.before_digest.as_deref(),
        };
        if !applies {
            blocking.push(entry.relative_path.clone());
            continue;
        }
        applied.push(entry.relative_path.clone());
        match &entry.after_digest {
            Some(digest) if entry.kind != EntryKind::Deleted => {
                result.insert(
                    path.clone(),
                    TargetFile {
                        digest: digest.clone(),
                        size: None,
                        source: TargetSource::Object,
                    },
                );
                written.push((entry.relative_path.clone(), path));
            }
            _ => {
                result.remove(&path);
            }
        }
    }
    let folders: HashSet<SpecPath> = result
        .keys()
        .flat_map(|path| std::iter::successors(path.parent(), SpecPath::parent))
        .collect();
    for (label, path) in written {
        if folders.contains(&path)
            || std::iter::successors(path.parent(), SpecPath::parent)
                .any(|folder| result.contains_key(&folder))
        {
            applied.retain(|applied| applied != &label);
            blocking.push(label);
        }
    }
    if blocking.is_empty() {
        Ok(result)
    } else {
        Err(ReapplyRefusal {
            blocking,
            skipped: applied,
        })
    }
}

/// The copy as one walk saw it. A file's digest is read only where its size matches, only when
/// its stamp differs from the one the last synchronization recorded, and at most once.
struct Observed {
    walk: files::DerivationWalk,
    /// Each walked file's size and stamp.
    seen: HashMap<SpecPath, (u64, String)>,
    /// The copy files the last synchronization recorded, by path.
    recorded: HashMap<String, CopyFile>,
    /// Digests read so far; `None` for a file that could not be read.
    read: RefCell<HashMap<SpecPath, Option<String>>>,
}

impl Observed {
    fn walk(
        root: &File,
        recorded: &[CopyFile],
        cancellation: &Cancellation,
    ) -> Result<Self, WorkbenchError> {
        let walk = files::derivation_walk(root, cancellation)?;
        let seen = walk
            .files
            .iter()
            .map(|file| {
                (
                    file.relative.clone(),
                    (file.metadata.len(), stamp(&file.metadata, file.index)),
                )
            })
            .collect();
        let recorded = recorded
            .iter()
            .map(|file| (file.relative_path.clone(), file.clone()))
            .collect();
        Ok(Self {
            walk,
            seen,
            recorded,
            read: RefCell::default(),
        })
    }

    /// The digest of the copy file at `path`, whose current stamp is `stamp`: the recorded digest
    /// while the stamp is unchanged, otherwise its bytes hashed.
    fn digest(
        &self,
        root: &File,
        path: &SpecPath,
        stamp: &str,
        cancellation: &Cancellation,
    ) -> Result<Option<String>, WorkbenchError> {
        if let Some(recorded) = self.recorded.get(path.as_str())
            && recorded.stamp == stamp
        {
            return Ok(Some(recorded.digest.clone()));
        }
        if let Some(digest) = self.read.borrow().get(path) {
            return Ok(digest.clone());
        }
        let digest = workspace_digest(root, path, cancellation)?;
        self.read.borrow_mut().insert(path.clone(), digest.clone());
        Ok(digest)
    }

    /// The copy files of `target`, every one of which the copy holds, with their current stamps.
    fn copy_files(&self, target: &TargetFiles) -> Vec<CopyFile> {
        target
            .iter()
            .filter_map(|(path, file)| {
                self.seen.get(path).map(|(_, stamp)| CopyFile {
                    relative_path: path.as_str().to_owned(),
                    digest: file.digest.clone(),
                    stamp: stamp.clone(),
                })
            })
            .collect()
    }

    /// Every excluded entry can be moved by its name. A name that is not Unicode, collides by
    /// case or cannot be opened makes the copy unverifiable: it is replaced whole.
    fn addressable(&self) -> bool {
        self.walk.excluded.iter().all(|(label, reason)| {
            matches!(reason, WalkExclusion::Link | WalkExclusion::SkippedFolder)
                && SpecPath::parse(label).is_ok()
        })
    }

    /// Whether the copy holds `file` at `path`: a regular single-link file of the same size
    /// (when known) and digest.
    fn holds(
        &self,
        root: &File,
        path: &SpecPath,
        file: &TargetFile,
        cancellation: &Cancellation,
    ) -> Result<bool, WorkbenchError> {
        let Some((size, stamp)) = self.seen.get(path) else {
            return Ok(false);
        };
        if file.size.is_some_and(|expected| expected != *size) {
            return Ok(false);
        }
        Ok(self.digest(root, path, stamp, cancellation)?.as_deref() == Some(file.digest.as_str()))
    }

    /// Makes the copy hold exactly `target` (DD-02): everything else moves into the trash,
    /// including a target file the copy holds with other bytes (a read-only file cannot be
    /// replaced by a rename on Windows), then every missing target file is written under its
    /// free name. Returns the copy files as they are now.
    #[allow(clippy::too_many_arguments)]
    fn reset(
        &self,
        root: &File,
        context: &File,
        target: &TargetFiles,
        trash: &mut Trash,
        source: &File,
        objects: &ObjectStore,
        cancellation: &Cancellation,
    ) -> Result<Vec<CopyFile>, WorkbenchError> {
        let mut kept = HashMap::new();
        for (path, file) in target {
            if self.holds(root, path, file, cancellation)?
                && let Some((_, stamp)) = self.seen.get(path)
            {
                kept.insert(path.clone(), stamp.clone());
            }
        }
        self.clear(root, context, &kept, target, trash, cancellation)?;
        write_target(root, target, &kept, source, objects, cancellation)
    }

    /// The paths at which the copy differs from `expected`, sorted: changed or missing expected
    /// files, files `expected` lacks, and every excluded entry.
    fn differences(
        &self,
        root: &File,
        expected: &TargetFiles,
        cancellation: &Cancellation,
    ) -> Result<Vec<String>, WorkbenchError> {
        let mut differences = Vec::new();
        for (path, file) in expected {
            if !self.holds(root, path, file, cancellation)? {
                differences.push(path.as_str().to_owned());
            }
        }
        for file in &self.walk.files {
            if !expected.contains_key(&file.relative) {
                differences.push(file.relative.as_str().to_owned());
            }
        }
        differences.extend(self.walk.excluded.iter().map(|(label, _)| label.clone()));
        differences.sort();
        differences.dedup();
        Ok(differences)
    }

    /// The differences the reset undoes: every one except a path the copy already holds as the
    /// reset's target (a synchronization that ran before, for example, without its record).
    fn discarded(
        &self,
        root: &File,
        differences: &[String],
        target: &TargetFiles,
        cancellation: &Cancellation,
    ) -> Result<Vec<String>, WorkbenchError> {
        let mut discarded = Vec::new();
        for label in differences {
            let kept = match SpecPath::parse(label) {
                Ok(path) => match target.get(&path) {
                    Some(file) => self.holds(root, &path, file, cancellation)?,
                    None => false,
                },
                Err(_) => false,
            };
            if !kept {
                discarded.push(label.clone());
            }
        }
        Ok(discarded)
    }

    /// Moves everything except the `kept` target files into the trash: folders no target file
    /// lies below (shallowest first, with their contents), excluded entries, and every other
    /// file. Never writes into, follows or removes a workspace entry in place (REQ-100.4).
    fn clear(
        &self,
        root: &File,
        context: &File,
        kept: &HashMap<SpecPath, String>,
        target: &TargetFiles,
        trash: &mut Trash,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let required: HashSet<SpecPath> = target
            .keys()
            .flat_map(|path| std::iter::successors(path.parent(), SpecPath::parent))
            .collect();
        let mut moved: Vec<SpecPath> = Vec::new();
        let under_moved = |path: &SpecPath, moved: &[SpecPath]| {
            moved.iter().any(|folder| path.starts_with(folder))
        };
        let mut extra: Vec<SpecPath> = self
            .walk
            .folders
            .iter()
            .filter(|folder| !required.contains(*folder))
            .cloned()
            .collect();
        extra.extend(
            self.walk
                .excluded
                .iter()
                .filter_map(|(label, _)| SpecPath::parse(label).ok()),
        );
        extra.extend(
            self.walk
                .files
                .iter()
                .filter(|file| !kept.contains_key(&file.relative))
                .map(|file| file.relative.clone()),
        );
        extra.sort_by_key(SpecPath::depth);
        for path in extra {
            cancellation.check()?;
            if under_moved(&path, &moved) {
                continue;
            }
            let parent = match path.parent() {
                Some(parent) => files::open_relative(root, &parent, true)?,
                None => root.try_clone()?,
            };
            trash.take(context, &parent, path.file_name())?;
            moved.push(path);
        }
        Ok(())
    }
}

/// Writes every target file not `kept` as a fresh file renamed onto its free name (REQ-100.4),
/// creating missing folders; the caller has moved whatever held the name aside. Specification
/// bytes are verified against the target digest when read again. Returns every target file with
/// its stamp: the observed one when kept, otherwise the written file's.
fn write_target(
    root: &File,
    target: &TargetFiles,
    kept: &HashMap<SpecPath, String>,
    source: &File,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<Vec<CopyFile>, WorkbenchError> {
    let mut copy = Vec::with_capacity(target.len());
    for (path, file) in target {
        cancellation.check()?;
        let stamp = match kept.get(path) {
            Some(stamp) => stamp.clone(),
            None => write_file(root, path, file, source, objects, cancellation)?,
        };
        copy.push(CopyFile {
            relative_path: path.as_str().to_owned(),
            digest: file.digest.clone(),
            stamp,
        });
    }
    Ok(copy)
}

/// Writes one target file through a fresh stage renamed onto its free name and returns the
/// written file's stamp.
fn write_file(
    root: &File,
    path: &SpecPath,
    file: &TargetFile,
    source: &File,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    let parent = files::create_folders(root, path.parent().as_ref())?;
    let stage = format!("{SYNC_STAGE_PREFIX}{}", uuid::Uuid::new_v4());
    let mut staged =
        platform::create_new_child_file(&parent, stage.as_ref(), AccessMode::SHARED_FILE)?;
    let copied = (|| {
        match file.source {
            TargetSource::Specification => {
                let streamed = files::stream_verified_with_cancellation(
                    source,
                    path,
                    &mut staged,
                    cancellation,
                )?;
                if streamed.digest != file.digest {
                    return Err(WorkbenchError::Conflict(
                    "The specification changed while its agent workspace was prepared. Try again."
                        .into(),
                ));
                }
            }
            TargetSource::Object => {
                let bytes = crate::review::creation::object(objects.directory(), &file.digest)?;
                staged.write_all(&bytes)?;
            }
        }
        staged.sync_all()?;
        Ok::<_, WorkbenchError>(())
    })();
    drop(staged);
    if let Err(error) = copied {
        let _removed = files::remove_entry(&parent, &stage, false);
        return Err(error);
    }
    platform::rename_no_replace(&parent, stage.as_ref(), &parent, path.file_name().as_ref())?;
    let written = files::open_child(&parent, path.file_name(), false)?;
    Ok(stamp(&written.metadata()?, platform::file_index(&written)?))
}

/// The trash folder of one synchronization, created when the first entry is moved into it.
struct Trash {
    path: PathBuf,
    folder: Option<File>,
    moved: u64,
}

impl Trash {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            folder: None,
            moved: 0,
        }
    }

    /// Moves the entry `name` of `parent` into the trash by one rename that neither follows nor
    /// opens it. An entry that is already gone needs no move.
    fn take(&mut self, context: &File, parent: &File, name: &str) -> Result<(), WorkbenchError> {
        let folder = match self.folder.take() {
            Some(folder) => folder,
            None => {
                let folder_name = self.path.file_name().ok_or_else(|| {
                    WorkbenchError::InvalidInput("The trash folder has no name.".into())
                })?;
                platform::create_child_directory(
                    context,
                    folder_name,
                    AccessMode::OWNER_ONLY_DIRECTORY,
                )?;
                platform::open_child(context, folder_name, true)?
            }
        };
        let slot = self.moved.to_string();
        self.moved += 1;
        let moved = platform::rename_no_replace(parent, name.as_ref(), &folder, slot.as_ref());
        self.folder = Some(folder);
        match moved {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        }
    }

    fn created(self) -> Option<PathBuf> {
        self.folder.map(|_| self.path)
    }
}

/// Opens the context's workspace folder, creating it owner-only when missing (REQ-100.1).
fn open_context(path: &Path) -> Result<File, WorkbenchError> {
    let parent = path.parent().ok_or_else(|| {
        WorkbenchError::InvalidInput("The agent workspace path has no parent.".into())
    })?;
    std::fs::create_dir_all(parent)?;
    match std::fs::create_dir(path) {
        Ok(()) => platform::set_access_mode(path, AccessMode::OWNER_ONLY_DIRECTORY)?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    files::open_root(path, None).map_err(|error| match error {
        WorkbenchError::Io(_) => WorkbenchError::RecoveryRequired(
            "An agent workspace folder was replaced by a link or another file type.".into(),
        ),
        other => other,
    })
}

/// Removes trash folders an earlier preparation of this context left behind. A folder that
/// cannot be removed yet (a file another program still holds open) is left for a later
/// preparation and never holds up this one.
fn remove_leftover_trash(
    context: &File,
    context_path: &Path,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    for name in files::names_with_cancellation(context, cancellation)? {
        if name.starts_with(TRASH_PREFIX)
            && let Err(error) = files::remove_owned_tree(&context_path.join(name))
        {
            crate::diagnostics_log::warning(
                "agent workspace",
                format_args!("A leftover synchronization folder is kept for now: {error}"),
            );
        }
    }
    Ok(())
}

/// One workspace as storage maintenance judges it (DD-12, Q3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetentionRecord {
    pub settled: SettledState,
    pub running: bool,
    /// When the record was last written; orders the storage budget.
    pub last_used_at: String,
    /// The context is still its owner's current one (see [`retention_record`]).
    pub current: bool,
}

/// Every workspace record by context, for storage maintenance.
pub(crate) fn retention_records(
    connection: &Connection,
) -> Result<HashMap<String, RetentionRecord>, WorkbenchError> {
    let mut query = connection.prepare("SELECT context_id FROM agent_workspaces")?;
    let ids = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut records = HashMap::with_capacity(ids.len());
    for id in ids {
        if let Some(record) = retention_record(connection, &id)? {
            records.insert(id, record);
        }
    }
    Ok(records)
}

/// One context's workspace as storage maintenance judges it. Its context is current while the
/// owner still uses it: the discussion's open agent context, or the specification's worker
/// context. A recorded reconciliation context is never current.
pub(crate) fn retention_record(
    connection: &Connection,
    context_id: &str,
) -> Result<Option<RetentionRecord>, WorkbenchError> {
    let Some((owner, settled, running, last_used_at)) = connection
        .query_row(
            "SELECT owner,settled_state,running_run_id IS NOT NULL,last_used_at
             FROM agent_workspaces WHERE context_id=?1",
            [context_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let current = match WorkspaceOwner::parse(&owner)? {
        WorkspaceOwner::Conversation(conversation_id) => connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_contexts WHERE conversation_id=?1
                 AND context_id=?2 AND closed_reason IS NULL)",
            params![conversation_id, context_id],
            |row| row.get(0),
        )?,
        WorkspaceOwner::Worker(specification_id) => connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM editing_specs WHERE specification_id=?1
                 AND worker_context_id=?2)",
            params![specification_id, context_id],
            |row| row.get(0),
        )?,
        WorkspaceOwner::Reconciliation(_) => false,
    };
    Ok(Some(RetentionRecord {
        settled: SettledState::parse(&settled)?,
        running,
        last_used_at,
        current,
    }))
}

/// Runs a turn start's workspace steps for a test-made `run`, or one whose provider never ran: [`reserve`], [`prepare_turn`], [`record_preparation`] and
/// [`finish_preparation`]. Returns the working directory.
#[cfg(test)]
pub(crate) fn prepare_held_for_test(core: &crate::CoreState, run: &super::AgentRun) -> PathBuf {
    let specification_id = run.require_specification().unwrap().to_owned();
    let row = crate::specification(&core.catalog(), &specification_id).unwrap();
    let identity =
        crate::storage::spec_identity(&*core.reads().unwrap(), &specification_id).unwrap();
    reserve(
        &core.writer().unwrap().store.connection,
        &run.context_id,
        &run.run_id,
    )
    .unwrap();
    // A context that already has a record (a worker's) keeps its owner.
    let owner = load(&*core.reads().unwrap(), &run.context_id)
        .unwrap()
        .map_or_else(
            || WorkspaceOwner::Conversation(run.conversation_id.clone()),
            |record| record.owner,
        );
    let preparation = prepare_turn(
        core,
        run,
        &owner,
        &SpecificationRoot {
            specification_id,
            path: PathBuf::from(&row.path),
            identity,
        },
        None,
        &Cancellation::new(),
    )
    .unwrap();
    record_preparation(
        &core.writer().unwrap().store.connection,
        &run.run_id,
        &preparation,
    )
    .unwrap();
    finish_preparation(&preparation).unwrap();
    preparation.working_directory
}

#[cfg(test)]
#[path = "workspace_lifecycle_tests.rs"]
mod lifecycle;

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod tests;

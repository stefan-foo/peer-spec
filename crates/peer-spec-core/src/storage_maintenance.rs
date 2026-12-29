//! Measures app-owned storage and removes disposable files and unreferenced objects without
//! deleting durable domain records (design §2.5, REQ-052).
//!
//! Measurement and deletion run without the writer and outside any transaction: record checks
//! use the read pool, run folders are fenced by their OS run leases, temporary files by the
//! temporary-files lease, and objects by the object store's sweep fence and grace period. Only
//! the orphan captured-asset rows, the page reclamation and the log checkpoint are short writer
//! sections.
use crate::platform::{self, AccessMode, FileCreation, OpenGuard, OpenRefusal};
use crate::{Cancellation, CoreState, Workbench, WorkbenchError};
use rusqlite::Connection;
use std::collections::HashSet;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const TEMPORARY_DIRECTORIES: [&str; 4] = [
    "agent-setup",
    "skill-discovery",
    "prompt-refinements",
    crate::agent::COMPACTIONS_DIRECTORY,
];
/// An unreferenced object is removed only after this long, so evidence installed just before
/// its record commits is never swept (design §2.5).
pub(crate) const OBJECT_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// An object staging file older than this belongs to an interrupted install.
const STAGE_GRACE: Duration = Duration::from_secs(60 * 60);
/// Directory depth guard for measurement; there is no entry-count cap (REQ-052.3).
const MAXIMUM_DEPTH: usize = 128;
/// How many idle `Synced` agent workspaces maintenance keeps, newest first (SPEC-016 Q3).
const WORKSPACE_BUDGET: WorkspaceBudget = WorkspaceBudget {
    bytes: 2 * 1024 * 1024 * 1024,
    count: 20,
};

/// Finite storage groups; run working files, provider temporary files, unreferenced saved
/// objects and agent workspaces beyond their budget are disposable. Variants are in display
/// order, which is also the order of [`StorageUsage::rows`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StorageCategory {
    AgentRuns,
    /// Private specification copies that agent contexts edit (SPEC-016 DD-12).
    AgentWorkspaces,
    TemporaryFiles,
    SavedHistory,
    Database,
    Worktrees,
    Other,
}

/// Summed file lengths in one group, including the subset eligible for explicit cleanup.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StorageUsageRow {
    pub category: StorageCategory,
    pub bytes: u64,
    pub reclaimable_bytes: u64,
    pub removable_items: u64,
    pub retained_items: u64,
}

/// A point-in-time inventory; new activity may reduce eligibility before cleanup begins.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StorageUsage {
    pub rows: Vec<StorageUsageRow>,
    pub total_bytes: u64,
    pub reclaimable_bytes: u64,
    pub temporary_files_busy: bool,
}

/// Confirmed removed file lengths and an independently refreshed inventory after cleanup.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StorageCleanupResult {
    pub removed_bytes: u64,
    pub removed_items: u64,
    pub usage: StorageUsage,
}

/// Held by metadata discovery and refinement until their providers and scratch users have stopped.
/// The stable lock file lives outside disposable directories and is never unlinked.
pub(crate) struct TemporaryFilesLease {
    _file: File,
}
impl TemporaryFilesLease {
    fn acquire(directory: &Path, exclusive: bool) -> Result<Option<Self>, WorkbenchError> {
        let file = platform::create_file(
            &directory.join("temporary-files.lock"),
            FileCreation::Lease,
            AccessMode::OWNER_READ_WRITE,
        )?;
        if !file.metadata()?.is_file() {
            return Err(WorkbenchError::RecoveryRequired(
                "The temporary storage lease is not a regular file.".into(),
            ));
        }
        // This guard owns the open file throughout the advisory lock's lifetime. Closing it
        // releases the lock; the lease handle is never inherited by provider processes
        // (close-on-exec on Unix, non-inheritable handles on Windows).
        let locked = if exclusive {
            file.try_lock()
        } else {
            file.try_lock_shared()
        };
        match locked {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        Ok(Some(Self { _file: file }))
    }
}

/// The objects retained records reference, computed from committed rows at one moment.
///
/// Sources (each a text column scanned for 64-hex-digit digests): discussion anchors and
/// reattachments, proposals, proposal conflicts, source-operation and own-change journals and
/// local history entries (SPEC-024 §26); agent admissions
/// and captures of runs that are active, queued or reserved; inputs of editing jobs that are
/// not finally settled; the source manifests of shared-specification event logs; and the
/// attachments of messages, follow-ups and draft head revisions. Captured-asset rows are not references: no record refers to them.
/// The sweep is skipped entirely while a source operation or a capture preparation is active.
struct ObjectSweep {
    referenced: HashSet<String>,
    allowed: bool,
    object_cutoff: SystemTime,
    stage_cutoff: SystemTime,
}

impl ObjectSweep {
    fn plan(connection: &Connection, grace: Duration) -> Result<Self, WorkbenchError> {
        let now = SystemTime::now();
        let allowed = !operation_active(connection)?;
        Ok(Self {
            referenced: if allowed {
                referenced_objects(connection)?
            } else {
                HashSet::new()
            },
            allowed,
            object_cutoff: now.checked_sub(grace).unwrap_or(SystemTime::UNIX_EPOCH),
            stage_cutoff: now
                .checked_sub(STAGE_GRACE)
                .unwrap_or(SystemTime::UNIX_EPOCH),
        })
    }

    fn removable_object(&self, digest: &str, modified: SystemTime) -> bool {
        self.allowed && modified < self.object_cutoff && !self.referenced.contains(digest)
    }

    fn removable_stage(&self, modified: SystemTime) -> bool {
        self.allowed && modified < self.stage_cutoff
    }
}

/// A source operation owns a reservation, or a run is still preparing its capture.
fn operation_active(connection: &Connection) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations)
            OR EXISTS(SELECT 1 FROM agent_reservations r JOIN agent_runs a ON a.id=r.run_id
                WHERE json_extract(a.snapshot,'$.capture')='Pending'
                   OR json_extract(a.snapshot,'$.status')='Preparing')",
        [],
        |row| row.get(0),
    )?)
}

/// Every text column that can name an object, as described on [`ObjectSweep`].
const REFERENCE_QUERIES: [&str; 12] = [
    "SELECT source_revision || ' ' || original_evidence FROM discussion_anchors",
    "SELECT source_revision || ' ' || evidence FROM discussion_reattachments",
    "SELECT evidence FROM proposals",
    "SELECT evidence FROM creation_proposals",
    "SELECT manifest FROM creation_operations",
    "SELECT inventory FROM proposal_conflicts",
    "SELECT journal FROM source_operations",
    // Shared source manifests: guests fetch their objects from the host (SPEC-009).
    "SELECT CAST(record AS TEXT) FROM share_events",
    "SELECT input FROM editing_jobs
        WHERE state NOT IN ('Applied','AlreadySatisfied','NoChanges','Skipped','Superseded')",
    // The base files an agent workspace was last made equal to (SPEC-016 DD-12).
    "SELECT base FROM agent_workspaces",
    // The design revision and element anchor of each design place, drafted or sent (SPEC-024 §8);
    // its pictures are attachments (`REFERENCED_ATTACHMENTS`).
    "SELECT source_revision || ' ' || evidence FROM design_places",
    // The before and after objects of an own change that is being written or waits for recovery
    // (SPEC-024 §22); a settled own change keeps them only through local history.
    "SELECT journal FROM own_change_operations",
];
/// The before and after objects of each local history entry (SPEC-024 §26), apart from the other
/// references so local history can tell which objects only it keeps.
const LOCAL_HISTORY_QUERY: &str =
    "SELECT COALESCE(before_digest,'') || ' ' || COALESCE(after_digest,'') FROM local_history";
/// Admissions and captures of runs whose provider work is active, queued or still reserved.
const RUN_REFERENCE_QUERY: &str = "
    SELECT COALESCE(m.input,'') || ' ' || COALESCE(c.manifest,'')
    FROM agent_runs a
    LEFT JOIN agent_admissions m ON m.run_id=a.id
    LEFT JOIN agent_captures c ON c.run_id=a.id
    WHERE json_extract(a.snapshot,'$.status')
            IN ('Preparing','Running','WaitingForAnswers','Applying','Queued')
       OR EXISTS(SELECT 1 FROM agent_reservations r WHERE r.run_id=a.id)";

fn referenced_objects(connection: &Connection) -> Result<HashSet<String>, WorkbenchError> {
    let mut referenced = referenced_outside_local_history(connection)?;
    collect_query(connection, LOCAL_HISTORY_QUERY, &mut referenced)?;
    Ok(referenced)
}

/// Every object a retained record other than local history references: what clearing or
/// limiting local history cannot free.
pub(crate) fn referenced_outside_local_history(
    connection: &Connection,
) -> Result<HashSet<String>, WorkbenchError> {
    let mut referenced = HashSet::new();
    // Attachments of messages, follow-ups and draft heads (`attachments`); superseded draft
    // revisions protect nothing.
    for sql in REFERENCE_QUERIES.iter().chain([
        &RUN_REFERENCE_QUERY,
        &crate::attachments::REFERENCED_ATTACHMENTS,
    ]) {
        collect_query(connection, sql, &mut referenced)?;
    }
    Ok(referenced)
}

/// Adds the digests named by the first column of every row of `sql`.
fn collect_query(
    connection: &Connection,
    sql: &str,
    into: &mut HashSet<String>,
) -> Result<(), WorkbenchError> {
    let mut query = connection.prepare(sql)?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        if let Some(text) = row.get::<_, Option<String>>(0)? {
            collect_digests(&text, into);
        }
    }
    Ok(())
}

/// Adds every maximal run of exactly 64 hexadecimal digits. Over-matching only retains more.
fn collect_digests(text: &str, into: &mut HashSet<String>) {
    let bytes = text.as_bytes();
    let mut start = None;
    for index in 0..=bytes.len() {
        let hex = bytes.get(index).is_some_and(u8::is_ascii_hexdigit);
        match (hex, start) {
            (true, None) => start = Some(index),
            (false, Some(begin)) => {
                if index - begin == 64 {
                    into.insert(text[begin..index].to_owned());
                }
                start = None;
            }
            _ => {}
        }
    }
}

impl Workbench {
    pub(crate) fn temporary_files_lease(&self) -> Result<TemporaryFilesLease, WorkbenchError> {
        TemporaryFilesLease::acquire(self.core.directory(), false)?.ok_or_else(|| {
            WorkbenchError::Conflict(
                "Temporary storage is being cleared. Try again afterward.".into(),
            )
        })
    }

    /// Measures only the selected data directory, without following links or scanning project
    /// source. Unreferenced objects older than the grace period are reported as reclaimable.
    /// Holds no lock while walking.
    pub fn storage_usage(
        &self,
        cancellation: &Cancellation,
    ) -> Result<StorageUsage, WorkbenchError> {
        let temporary = TemporaryFilesLease::acquire(self.core.directory(), true)?;
        let sweep = ObjectSweep::plan(&*self.core.reads()?, OBJECT_GRACE)?;
        inventory(&self.core, temporary.is_some(), &sweep, cancellation).map(|(usage, _)| usage)
    }

    /// Removes terminal/orphan run directories, idle provider scratch and objects that no
    /// retained record references (older than 24 hours), then reclaims free database pages and
    /// truncates the write-ahead log. Active leases, records and referenced objects remain
    /// protected. No discussion, run record, proposal, setting or worktree is deleted. Missing
    /// files are legitimate after cleanup. A partial IO failure is reported; retry is safe.
    ///
    /// Cancellation is checked before each removal and before each database change, so a
    /// cancelled cleanup returns [`WorkbenchError::Cancelled`] and changes nothing further;
    /// items removed before the cancellation stay removed.
    pub fn clear_temporary_storage(
        &self,
        cancellation: &Cancellation,
    ) -> Result<StorageCleanupResult, WorkbenchError> {
        self.clear_storage(cancellation, OBJECT_GRACE)
    }

    /// [`Self::clear_temporary_storage`] with an explicit object grace period (tests use zero).
    pub(crate) fn clear_storage(
        &self,
        cancellation: &Cancellation,
        grace: Duration,
    ) -> Result<StorageCleanupResult, WorkbenchError> {
        let core = &self.core;
        let temporary = TemporaryFilesLease::acquire(core.directory(), true)?;
        let sweep = ObjectSweep::plan(&*core.reads()?, grace)?;
        let (_, candidates) = inventory(core, temporary.is_some(), &sweep, cancellation)?;
        if sweep.allowed {
            // No record refers to a captured asset; its object is swept with other orphans.
            let state = core.writer()?;
            cancellation.check()?;
            state
                .store
                .connection
                .execute("DELETE FROM captured_assets", [])?;
        }
        let mut removed_bytes = 0;
        let mut removed_items = 0;
        let git_before = crate::repository::checkpoints::usage(core.directory(), cancellation)?;
        for candidate in candidates {
            cancellation.check()?;
            let removed = candidate
                .remove(core, &sweep)
                .map_err(|error| {
                    WorkbenchError::Storage(format!(
                        "Cleanup stopped after removing {removed_items} items ({removed_bytes} bytes): {error}. Refresh storage and retry; saved history is retained."
                    ))
                })?;
            if let Some(bytes) = removed {
                removed_bytes += bytes;
                removed_items += 1;
            }
        }
        if sweep.allowed {
            core.objects().prune_checkpoints(cancellation)?;
        }
        removed_bytes += git_before.saturating_sub(crate::repository::checkpoints::usage(
            core.directory(),
            cancellation,
        )?);
        {
            let state = core.writer()?;
            cancellation.check()?;
            state.store.reclaim_free_pages()?;
            state.store.checkpoint_wal()?;
        }
        let sweep = ObjectSweep::plan(&*core.reads()?, grace)?;
        let (usage, _) = inventory(core, temporary.is_some(), &sweep, cancellation)?;
        Ok(StorageCleanupResult {
            removed_bytes,
            removed_items,
            usage,
        })
    }
}

/// A point-in-time cleanup candidate; eligibility is rechecked immediately before removal.
enum Candidate {
    /// A run folder or temporary directory. A run is rechecked under its lease.
    Directory {
        path: PathBuf,
        bytes: u64,
        run_id: Option<String>,
    },
    Object {
        digest: String,
    },
    Stage {
        path: PathBuf,
    },
    /// A context's agent workspace folder, removable for `removal`.
    Workspace {
        path: PathBuf,
        bytes: u64,
        context_id: String,
        removal: WorkspaceRemoval,
    },
}

/// Why maintenance may remove an agent workspace folder (SPEC-016 DD-12); rechecked under the
/// writer immediately before removal.
#[derive(Clone, Debug, PartialEq, Eq)]
enum WorkspaceRemoval {
    /// A folder with neither a record nor an active run.
    Unrecorded,
    /// An idle `Synced` workspace beyond the budget, last used at this time.
    OverBudget { last_used_at: String },
    /// A record whose context is no longer its owner's current one (a closed or replaced
    /// context, a deleted discussion), with no live run.
    Orphaned,
}

impl Candidate {
    /// Removes the candidate if it is still eligible and returns the removed length. A run that
    /// acquired a live owner after inventory is skipped; its lease spans removal. Temporary
    /// directories require the caller's temporary-files lease.
    fn remove(&self, core: &CoreState, sweep: &ObjectSweep) -> Result<Option<u64>, WorkbenchError> {
        match self {
            Self::Directory {
                path,
                bytes,
                run_id,
            } => {
                let _run_lease = if let Some(id) = run_id {
                    let Some(lease) = removable_run_lease(core, id)? else {
                        return Ok(None);
                    };
                    Some(lease)
                } else {
                    None
                };
                crate::files::remove_owned_tree(path)?;
                Ok(Some(*bytes))
            }
            Self::Object { digest } => core
                .objects()
                .remove_unreferenced(digest, sweep.object_cutoff),
            Self::Stage { path } => core.objects().remove_stale_stage(path, sweep.stage_cutoff),
            Self::Workspace {
                path,
                bytes,
                context_id,
                removal,
            } => Ok(remove_workspace(core, path, context_id, removal)?.then_some(*bytes)),
        }
    }
}

/// Rechecks the workspace under the writer, deletes its record and moves its folder aside before
/// committing: an admission after the commit finds neither and starts a fresh workspace, and a
/// workspace that a turn reserved or whose state changed since inventory is kept. The context's
/// idle Claude Code process is ended first. The moved folder is removed after the writer is
/// released; a crash leaves it for the next cleanup.
fn remove_workspace(
    core: &CoreState,
    path: &Path,
    context_id: &str,
    removal: &WorkspaceRemoval,
) -> Result<bool, WorkbenchError> {
    let removed = path.with_file_name(format!(".removed-{}", uuid::Uuid::new_v4()));
    {
        let state = core.writer()?;
        let transaction = state.store.connection.unchecked_transaction()?;
        let eligible = match removal {
            WorkspaceRemoval::OverBudget { last_used_at } => {
                // A queued or admitted turn of the context that has not reserved the record
                // yet keeps it, as for every other removal.
                !context_run_live(&transaction, context_id)?
                    && transaction.execute(
                        "DELETE FROM agent_workspaces WHERE context_id=?1
                                AND settled_state='Synced' AND running_run_id IS NULL
                                AND last_used_at=?2",
                        rusqlite::params![context_id, last_used_at],
                    )? == 1
            }
            WorkspaceRemoval::Unrecorded => !workspace_in_use(&transaction, context_id)?,
            WorkspaceRemoval::Orphaned => {
                let orphaned = orphaned_workspace(&transaction, context_id)?;
                if orphaned {
                    crate::agent::workspace::forget(&transaction, context_id)?;
                }
                orphaned
            }
        };
        if !eligible {
            return Ok(false);
        }
        // An idle provider must not keep using the old folder or block its move on Windows.
        core.stop_context_processes(context_id);
        require_directory(path)?;
        match std::fs::rename(path, &removed) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            // A lingering provider process still holds a file inside: keep the workspace for now.
            Err(error) if platform::is_sharing_violation(&error) => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        transaction.commit()?;
    }
    crate::files::remove_owned_tree(&removed)?;
    Ok(true)
}

/// A context's workspace folder has a record, a second agent keeps it, or a run of that context
/// is live: the context's
/// first preparation creates the folder before its record is written.
fn workspace_in_use(connection: &Connection, context_id: &str) -> Result<bool, WorkbenchError> {
    let recorded: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_workspaces WHERE context_id=?1)",
        [context_id],
        |row| row.get(0),
    )?;
    Ok(recorded
        || crate::agent::companion::keeps_context(connection, context_id)?
        || context_run_live(connection, context_id)?)
}

/// A run of the context is active, queued or reserved.
fn context_run_live(connection: &Connection, context_id: &str) -> Result<bool, WorkbenchError> {
    Ok(connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_runs a
            WHERE json_extract(a.snapshot,'$.context_id')=?1
              AND (json_extract(a.snapshot,'$.status')
                      IN ('Preparing','Running','WaitingForAnswers','Applying','Queued')
                   OR EXISTS(SELECT 1 FROM agent_reservations r WHERE r.run_id=a.id)))",
        [context_id],
        |row| row.get(0),
    )?)
}

/// The workspace's record outlived its context: the context is no longer its owner's current one
/// and neither the record nor a live run holds it.
fn orphaned_workspace(connection: &Connection, context_id: &str) -> Result<bool, WorkbenchError> {
    Ok(
        crate::agent::workspace::retention_record(connection, context_id)?
            .is_some_and(|record| !record.current && !record.running)
            && !context_run_live(connection, context_id)?,
    )
}

/// The most idle `Synced` agent workspaces maintenance keeps (SPEC-016 Q3).
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorkspaceBudget {
    pub bytes: u64,
    pub count: usize,
}

/// One measured idle `Synced` workspace that the budget may remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BudgetedWorkspace {
    pub context_id: String,
    pub last_used_at: String,
    pub bytes: u64,
}

/// The workspaces beyond `budget`, removed least recently used first: the most recently used are
/// kept while both the count and the summed size stay within the budget; the first that does not
/// fit and every one used before it are returned. Callers pass only idle `Synced` workspaces, so a
/// running, `Collected`, `NeedsSync` or `Unverifiable` one is never removed by the budget.
pub(crate) fn over_budget(
    mut workspaces: Vec<BudgetedWorkspace>,
    budget: WorkspaceBudget,
) -> Vec<BudgetedWorkspace> {
    workspaces.sort_by(|a, b| b.last_used_at.cmp(&a.last_used_at));
    let mut kept_bytes = 0_u64;
    let mut kept = 0;
    for workspace in &workspaces {
        match kept_bytes.checked_add(workspace.bytes) {
            Some(total) if total <= budget.bytes && kept < budget.count => {
                kept_bytes = total;
                kept += 1;
            }
            _ => break,
        }
    }
    workspaces.split_off(kept)
}

/// Measures each context's workspace folder and lists the removable ones: records whose context
/// is no longer its owner's current one, idle `Synced` workspaces beyond [`WORKSPACE_BUDGET`],
/// folders with neither a record nor an active run, and folders an interrupted removal moved
/// aside. Records are read only when the folder exists, that is once a workspace was prepared.
fn inventory_workspaces(
    core: &CoreState,
    directory: &Path,
    row: &mut StorageUsageRow,
    candidates: &mut Vec<Candidate>,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    let records = crate::agent::workspace::retention_records(&*core.reads()?)?;
    let mut budgeted = Vec::new();
    let mut paths = std::collections::HashMap::new();
    for entry in std::fs::read_dir(directory)? {
        cancellation.check()?;
        let entry = entry?;
        let path = entry.path();
        let bytes = measure(&path, 0, cancellation)?;
        row.bytes += bytes;
        if !entry.file_type()?.is_dir() {
            row.retained_items += 1;
            continue;
        }
        let context_id = entry
            .file_name()
            .to_str()
            .filter(|name| uuid::Uuid::parse_str(name).is_ok())
            .map(str::to_owned);
        let candidate = match context_id {
            Some(context_id) => match records.get(&context_id) {
                Some(record)
                    if !record.current
                        && !record.running
                        && !context_run_live(&*core.reads()?, &context_id)? =>
                {
                    Some(Candidate::Workspace {
                        path,
                        bytes,
                        context_id,
                        removal: WorkspaceRemoval::Orphaned,
                    })
                }
                Some(record)
                    if record.settled == crate::agent::workspace::SettledState::Synced
                        && !record.running =>
                {
                    paths.insert(context_id.clone(), path);
                    budgeted.push(BudgetedWorkspace {
                        context_id,
                        last_used_at: record.last_used_at.clone(),
                        bytes,
                    });
                    continue;
                }
                Some(_) => None,
                None if workspace_in_use(&*core.reads()?, &context_id)? => None,
                None => Some(Candidate::Workspace {
                    path,
                    bytes,
                    context_id,
                    removal: WorkspaceRemoval::Unrecorded,
                }),
            },
            // What an interrupted removal moved aside.
            None => Some(Candidate::Directory {
                path,
                bytes,
                run_id: None,
            }),
        };
        match candidate {
            Some(candidate) => {
                row.reclaimable_bytes += bytes;
                row.removable_items += 1;
                candidates.push(candidate);
            }
            None => row.retained_items += 1,
        }
    }
    for workspace in over_budget(budgeted, WORKSPACE_BUDGET) {
        let Some(path) = paths.remove(&workspace.context_id) else {
            continue;
        };
        row.reclaimable_bytes += workspace.bytes;
        row.removable_items += 1;
        candidates.push(Candidate::Workspace {
            path,
            bytes: workspace.bytes,
            context_id: workspace.context_id,
            removal: WorkspaceRemoval::OverBudget {
                last_used_at: workspace.last_used_at,
            },
        });
    }
    // The budgeted workspaces that are kept.
    row.retained_items += paths.len() as u64;
    Ok(())
}

fn inventory(
    core: &CoreState,
    temporary_available: bool,
    sweep: &ObjectSweep,
    cancellation: &Cancellation,
) -> Result<(StorageUsage, Vec<Candidate>), WorkbenchError> {
    let mut rows: Vec<_> = [
        StorageCategory::AgentRuns,
        StorageCategory::AgentWorkspaces,
        StorageCategory::TemporaryFiles,
        StorageCategory::SavedHistory,
        StorageCategory::Database,
        StorageCategory::Worktrees,
        StorageCategory::Other,
    ]
    .into_iter()
    .map(|category| StorageUsageRow {
        category,
        bytes: 0,
        reclaimable_bytes: 0,
        removable_items: 0,
        retained_items: 0,
    })
    .collect();
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(core.directory())? {
        cancellation.check()?;
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_str();
        // Count the Git store through ObjectStore::visit together with native history, once.
        if name == Some(crate::repository::checkpoints::DIRECTORY) {
            continue;
        }
        let category = match name {
            Some("agent-runs") => StorageCategory::AgentRuns,
            Some(crate::agent::workspace::WORKSPACES_DIRECTORY) => StorageCategory::AgentWorkspaces,
            Some(name) if TEMPORARY_DIRECTORIES.contains(&name) => StorageCategory::TemporaryFiles,
            Some(crate::storage::OBJECTS_DIRECTORY) => StorageCategory::SavedHistory,
            Some("workbench.sqlite" | "workbench.sqlite-wal" | "workbench.sqlite-shm") => {
                StorageCategory::Database
            }
            Some("worktrees") => StorageCategory::Worktrees,
            _ => StorageCategory::Other,
        };
        // Rows are built in the enum's declaration order.
        let row = &mut rows[category as usize];
        if category == StorageCategory::AgentWorkspaces {
            require_directory(&path)?;
            inventory_workspaces(core, &path, row, &mut candidates, cancellation)?;
        } else if category == StorageCategory::AgentRuns {
            require_directory(&path)?;
            for run_entry in std::fs::read_dir(&path)? {
                cancellation.check()?;
                let run_entry = run_entry?;
                let run_path = run_entry.path();
                let bytes = measure(&run_path, 0, cancellation)?;
                row.bytes += bytes;
                let id = run_entry.file_name();
                let lease = match id.to_str() {
                    Some(id)
                        if uuid::Uuid::parse_str(id).is_ok() && run_entry.file_type()?.is_dir() =>
                    {
                        removable_run_lease(core, id)?
                    }
                    _ => None,
                };
                if lease.is_some() {
                    row.reclaimable_bytes += bytes;
                    row.removable_items += 1;
                    candidates.push(Candidate::Directory {
                        path: run_path,
                        bytes,
                        run_id: id.to_str().map(str::to_owned),
                    });
                } else {
                    row.retained_items += 1;
                }
            }
        } else if category == StorageCategory::SavedHistory {
            require_directory(&path)?;
            core.objects().visit(cancellation, |object| {
                match object {
                    crate::storage::ObjectEntry::Object {
                        digest,
                        bytes,
                        modified,
                    } => {
                        row.bytes += bytes;
                        if sweep.removable_object(&digest, modified) {
                            row.reclaimable_bytes += bytes;
                            row.removable_items += 1;
                            candidates.push(Candidate::Object { digest });
                        } else {
                            row.retained_items += 1;
                        }
                    }
                    crate::storage::ObjectEntry::Stage {
                        path,
                        bytes,
                        modified,
                    } => {
                        row.bytes += bytes;
                        if sweep.removable_stage(modified) {
                            row.reclaimable_bytes += bytes;
                            row.removable_items += 1;
                            candidates.push(Candidate::Stage { path });
                        } else {
                            row.retained_items += 1;
                        }
                    }
                    crate::storage::ObjectEntry::Other { bytes } => {
                        row.bytes += bytes;
                        row.retained_items += 1;
                    }
                }
                Ok(())
            })?;
        } else {
            let bytes = measure(&path, 0, cancellation)?;
            row.bytes += bytes;
            if category == StorageCategory::TemporaryFiles && temporary_available {
                require_directory(&path)?;
                row.reclaimable_bytes += bytes;
                row.removable_items += 1;
                candidates.push(Candidate::Directory {
                    path,
                    bytes,
                    run_id: None,
                });
            } else {
                row.retained_items += 1;
            }
        }
    }
    Ok((
        StorageUsage {
            total_bytes: rows.iter().map(|row| row.bytes).sum(),
            reclaimable_bytes: rows.iter().map(|row| row.reclaimable_bytes).sum(),
            rows,
            temporary_files_busy: !temporary_available,
        },
        candidates,
    ))
}

/// Checks the run's records through the read pool, then takes its OS lease. A run admitted
/// meanwhile holds its own lease or reservation, so it is never removed.
fn removable_run_lease(
    core: &CoreState,
    id: &str,
) -> Result<Option<crate::agent::RunLease>, WorkbenchError> {
    {
        let reads = core.reads()?;
        if let Some(run) = crate::agent::load_run(&reads, id)? {
            if run.run_id != id {
                return Err(WorkbenchError::RecoveryRequired(
                    "Run storage identity differs from its record.".into(),
                ));
            }
            if run.status.is_active() {
                return Ok(None);
            }
        }
        let reserved: bool = reads.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_reservations WHERE run_id=?1)",
            [id],
            |row| row.get(0),
        )?;
        if reserved {
            return Ok(None);
        }
    }
    crate::agent::RunLease::acquire(core.directory(), id)
}

fn require_directory(path: &Path) -> Result<(), WorkbenchError> {
    if !std::fs::symlink_metadata(path)?.is_dir() {
        return Err(WorkbenchError::RecoveryRequired(
            "A managed storage directory was replaced by a link or another file type. Cleanup was refused.".into(),
        ));
    }
    Ok(())
}

/// Streams a directory tree's file lengths without following links. Only depth is bounded.
fn measure(path: &Path, depth: usize, cancellation: &Cancellation) -> Result<u64, WorkbenchError> {
    let file = match platform::open_guarded(
        OpenOptions::new().read(true),
        path,
        OpenGuard::NoFollowNonBlocking,
    ) {
        Ok(file) => file,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || platform::open_refusal(&error) == Some(OpenRefusal::Link) =>
        {
            return Ok(0);
        }
        Err(error) => return Err(error.into()),
    };
    measure_opened(&file, depth, cancellation)
}

fn measure_opened(
    file: &File,
    depth: usize,
    cancellation: &Cancellation,
) -> Result<u64, WorkbenchError> {
    cancellation.check()?;
    if depth > MAXIMUM_DEPTH {
        return Err(WorkbenchError::Limit(
            "Storage inventory exceeds 128 directory levels.".into(),
        ));
    }
    let metadata = file.metadata()?;
    if metadata.is_file() {
        return Ok(metadata.len());
    }
    if !metadata.is_dir() {
        return Ok(0);
    }
    let mut bytes: u64 = 0;
    for name in crate::files::names_with_cancellation(file, cancellation)? {
        let skipped = |error: &std::io::Error| {
            error.kind() == std::io::ErrorKind::NotFound
                || platform::open_refusal(error) == Some(OpenRefusal::Link)
        };
        // Metadata first: files that another process holds exclusively (the web view keeps its
        // profile in the data directory) refuse a read open on Windows but not this one.
        let child = match platform::open_child_metadata(file, name.as_ref()) {
            Ok(child) => child,
            Err(error) if skipped(&error) => continue,
            Err(error) => return Err(error.into()),
        };
        let metadata = child.metadata()?;
        if !metadata.is_dir() {
            bytes = bytes
                .checked_add(if metadata.is_file() {
                    metadata.len()
                } else {
                    0
                })
                .ok_or_else(|| WorkbenchError::Limit("Storage size overflow.".into()))?;
            continue;
        }
        let child = match crate::files::open_child(file, &name, true) {
            Ok(child) => child,
            Err(error) if skipped(&error) => continue,
            Err(error) => return Err(error.into()),
        };
        let size = measure_opened(&child, depth + 1, cancellation)?;
        bytes = bytes
            .checked_add(size)
            .ok_or_else(|| WorkbenchError::Limit("Storage size overflow.".into()))?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;

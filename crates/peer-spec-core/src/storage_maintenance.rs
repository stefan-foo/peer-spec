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

const TEMPORARY_DIRECTORIES: [&str; 3] = ["agent-setup", "skill-discovery", "prompt-refinements"];
/// An unreferenced object is removed only after this long, so evidence installed just before
/// its record commits is never swept (design §2.5).
pub(crate) const OBJECT_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// An object staging file older than this belongs to an interrupted install.
const STAGE_GRACE: Duration = Duration::from_secs(60 * 60);
/// Directory depth guard for measurement; there is no entry-count cap (REQ-052.3).
const MAXIMUM_DEPTH: usize = 128;

/// Finite storage groups; run working files, provider temporary files and unreferenced saved
/// objects are disposable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StorageCategory {
    AgentRuns,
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
/// reattachments, proposals, proposal conflicts and source-operation journals; agent admissions
/// and captures of runs that are active, queued or reserved; inputs of editing jobs that are
/// not finally settled; and the source manifests of shared-specification event logs. Captured-asset rows are not references: no record refers to them.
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
const REFERENCE_QUERIES: [&str; 9] = [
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
        WHERE state NOT IN ('Applied','AlreadySatisfied','NoChanges','Skipped')",
];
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
    let mut referenced = HashSet::new();
    for sql in REFERENCE_QUERIES.iter().chain([&RUN_REFERENCE_QUERY]) {
        let mut query = connection.prepare(sql)?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            if let Some(text) = row.get::<_, Option<String>>(0)? {
                collect_digests(&text, &mut referenced);
            }
        }
    }
    Ok(referenced)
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
                remove_directory(path)?;
                Ok(Some(*bytes))
            }
            Self::Object { digest } => core
                .objects()
                .remove_unreferenced(digest, sweep.object_cutoff),
            Self::Stage { path } => core.objects().remove_stale_stage(path, sweep.stage_cutoff),
        }
    }
}

fn inventory(
    core: &CoreState,
    temporary_available: bool,
    sweep: &ObjectSweep,
    cancellation: &Cancellation,
) -> Result<(StorageUsage, Vec<Candidate>), WorkbenchError> {
    let mut rows: Vec<_> = [
        StorageCategory::AgentRuns,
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
        let index = match name {
            Some("agent-runs") => 0,
            Some(name) if TEMPORARY_DIRECTORIES.contains(&name) => 1,
            Some(crate::storage::OBJECTS_DIRECTORY) => 2,
            Some("workbench.sqlite" | "workbench.sqlite-wal" | "workbench.sqlite-shm") => 3,
            Some("worktrees") => 4,
            _ => 5,
        };
        let row = &mut rows[index];
        if index == 0 {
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
        } else if index == 2 {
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
            if index == 1 && temporary_available {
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

fn remove_directory(path: &Path) -> Result<(), WorkbenchError> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
        Ok(_) => require_directory(path)?,
    }
    // Rust's remove_dir_all does not follow symbolic links (nor, on Windows, junctions),
    // including links inside scratch.
    std::fs::remove_dir_all(path)?;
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

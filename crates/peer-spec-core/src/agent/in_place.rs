//! In-place turns (SPEC-035 D5): when specification changes are applied directly (always at Full
//! access), a specification discussion's agent edits the real specification folder instead of a
//! private copy, and every turn's change can be undone.
//!
//! - **One at a time.** In-place turns that change the same specification run one after another
//!   ([`InPlaceTurns`]); a waiting turn stays `Preparing` until the turn before it recorded its
//!   change. Isolated design alternatives and joined specifications keep their own copies.
//! - **Snapshot.** Before the turn, every regular source file within the byte and traversal
//!   bounds is retained in the private Git store, including binary assets and unknown extensions.
//!   The capture keeps its source digests while the turn runs. Git compares immutable before
//!   and after trees; project branches, attributes and the person's index are never used.
//! - **Turn change.** For an admitted edit (completed, stopped or failed), [`record`]
//!   compares the folder with the snapshot, which also catches changes made by commands, and
//!   records one turn change: an `Accepted` proposal with `applied_in_place`
//!   (`review::publish_turn_change`), with its local history entries. A turn that changed nothing
//!   records nothing. Answer-only turns and worker handoffs never claim observed changes. Undo is `review`'s (`Workbench::undo_turn_change`).
//! - **Other writes meanwhile.** PeerSpec's own writes of the specification while the turn runs
//!   (an accepted suggestion, a guest's edit, the person's own change) go through
//!   [`InPlaceTurns::write_beside_turn`], which reads each written file again into the turn's
//!   snapshot ([`TurnBaseline`]), so they are never credited to the agent and its Undo keeps them.
//! - **Outside the specification.** The project's other files (the Git working tree without
//!   ignored files, or a non-Git project's folder) are stamped by size and modification time before
//!   the turn ([`Outside`]); a file that changed by the end is listed on the run as
//!   [`ExcludedReason::OutsideSpecification`] with how it changed, and the turn change's card
//!   shows it as a row, without lines and without Undo. A turn that changed only such files
//!   records a turn change without entries, so its card lists them. Past [`OUTSIDE_FILE_LIMIT`] files, or
//!   when the listing fails, the run says they were not checked.
//! - **Joined specifications** never edit in place: they are their host's (`FrozenInput::edits_in_place`).
//!
//! Dependency direction: uses `files` (walks and verified reads), the object store, `workspace`
//! (the specification root and the shared derivation rules), `repository` (the Git working tree's
//! files) and `review` (the turn change record); `agent`'s run preparation calls it.
use super::workspace::{
    ExcludedFile, ExcludedReason, OutsideChange, PROPOSAL_ENTRY_LIMIT, SpecificationRoot,
    file_folder_swaps,
};
use super::{AgentRun, AgentRunStatus, persistence};
use crate::files::{self, WalkExclusion};
use crate::review::{Entry, EntryKind, SourceEntry};
use crate::spec_path::SpecPath;
use crate::storage::ObjectStore;
use crate::{Cancellation, CoreState, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// The existing asset-read bound also bounds each checkpoint file.
pub(crate) const SNAPSHOT_FILE_LIMIT: u64 = files::ASSET_LIMIT;
/// Outside-specification inventory skips crowded generated folders; source snapshots do not.
pub(crate) const CROWDED_FOLDER_FILES: usize = 200;
/// How often a turn waiting for another in-place turn of its specification checks for a stop.
const WAIT_CHECK: Duration = Duration::from_millis(250);
/// The most files [`Outside`] stamps; a larger project is not checked. Large monorepos hold tens of
/// thousands of files, and stamping one is a single metadata read.
pub(crate) const OUTSIDE_FILE_LIMIT: usize = 50_000;

/// Why a path was left out of a turn's snapshot; a change below it is not recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SnapshotSkip {
    /// A file larger than [`SNAPSHOT_FILE_LIMIT`].
    TooLarge,
    /// A folder holding [`CROWDED_FOLDER_FILES`] files or more.
    CrowdedFolder,
    Link,
    /// A name the source rules always skip (`.git`, `node_modules`, OS metadata, build folders).
    SkippedFolder,
    InvalidPath,
    Unreadable,
}

/// One path left out of a snapshot, with its reason.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SkippedPath {
    pub relative_path: String,
    pub reason: SnapshotSkip,
}

/// What a capture freezes of an in-place turn's start beside its `sources` (the snapshot's
/// files): the folder identity the snapshot was read under and what it left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct InPlaceStart {
    pub root_identity: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedPath>,
}

/// The working folder before an in-place turn: every file within the bounds, sorted by path, with
/// its source digest. Every retained file has exact bytes in the private Git store.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub start: InPlaceStart,
    pub files: Vec<SourceEntry>,
}

/// The in-place turns that hold their specification now (D5: one at a time per specification).
/// Process-wide and in memory: a turn holds its specification from its preparation until its
/// turn change is recorded, and a restart ends every turn. A held specification names the
/// running turn's [`TurnBaseline`] once its snapshot is taken (an Undo holds none). The lock is a
/// leaf: it is never held while a baseline is locked or waited for.
#[derive(Default)]
pub(crate) struct InPlaceTurns {
    held: Mutex<HashMap<String, Option<Arc<TurnBaseline>>>>,
    released: Condvar,
}

/// What a running in-place turn's change is compared with: its specification folder and the
/// snapshot taken before the turn, kept current for PeerSpec's own writes meanwhile
/// ([`InPlaceTurns::write_beside_turn`]), so the turn change holds only what the agent changed.
/// The snapshot's lock serializes those writes with the snapshot itself and with the end of the
/// comparison ([`record`]); it is taken before the writer, and [`InPlaceTurns`]' own lock is
/// taken only inside it (that lock is a leaf).
pub(crate) struct TurnBaseline {
    root: SpecificationRoot,
    snapshot: Mutex<Snapshot>,
    /// Advances with every write beside the turn (under the snapshot's lock), so [`record`] knows
    /// whether the snapshot it compared with is still current.
    generation: AtomicU64,
    /// A write beside the turn could not be kept apart from the agent's change (its file could
    /// not be stored): the turn change may include it, and the run says so.
    incomplete: AtomicBool,
    /// The project's files outside the specification folder before the turn.
    outside: Outside,
}

/// One specification held by an in-place turn (or an Undo), released when dropped.
pub(crate) struct InPlaceHold<'a> {
    turns: &'a InPlaceTurns,
    specification_id: String,
}

impl Drop for InPlaceHold<'_> {
    fn drop(&mut self) {
        crate::execution::recover_lock(&self.turns.held).remove(&self.specification_id);
        self.turns.released.notify_all();
    }
}

impl InPlaceHold<'_> {
    /// Takes the turn's snapshot of `root` ([`take_snapshot`]) and names it as the
    /// specification's baseline until the hold is released. The baseline is named before the
    /// folder is read, with its lock held until the snapshot is complete, so PeerSpec's own
    /// writes of the specification meanwhile wait for the snapshot and are then kept apart like
    /// every later one.
    ///
    /// Errors: [`take_snapshot`]'s.
    pub(crate) fn snapshot_and_track(
        &self,
        root: SpecificationRoot,
        outside: Outside,
        objects: &ObjectStore,
        cancellation: &Cancellation,
    ) -> Result<(Arc<TurnBaseline>, Snapshot), WorkbenchError> {
        let baseline = Arc::new(TurnBaseline {
            snapshot: Mutex::new(Snapshot {
                start: InPlaceStart {
                    root_identity: root.identity.clone(),
                    skipped: Vec::new(),
                },
                files: Vec::new(),
            }),
            root,
            generation: AtomicU64::new(0),
            incomplete: AtomicBool::new(false),
            outside,
        });
        let mut snapshot = crate::execution::recover_lock(&baseline.snapshot);
        self.name(baseline.clone());
        *snapshot = take_snapshot(&baseline.root, objects, cancellation)?;
        let taken = snapshot.clone();
        drop(snapshot);
        Ok((baseline, taken))
    }

    /// Names `baseline` as the held specification's, which PeerSpec's own writes keep current.
    fn name(&self, baseline: Arc<TurnBaseline>) {
        crate::execution::recover_lock(&self.turns.held)
            .insert(self.specification_id.clone(), Some(baseline));
    }
}

/// A file PeerSpec itself writes in a specification: its path, the digests the write may
/// replace (`None` for an absent file: the one it was based on, or, for the recovery of an
/// interrupted write, either side of that write, whichever the file holds now) and the digest it
/// leaves when it is done (`None` when it removes the file), whose object is in the store.
pub(crate) struct WrittenFile<'a> {
    pub relative_path: &'a str,
    pub replaces: Vec<Option<&'a str>>,
    pub after: Option<&'a str>,
}

impl InPlaceTurns {
    /// Waits until no other in-place turn holds `specification_id`, then holds it. `checkpoint`
    /// is called while waiting, so a stopped turn stops waiting with its error.
    pub(crate) fn acquire(
        &self,
        specification_id: &str,
        checkpoint: &dyn Fn() -> Result<(), WorkbenchError>,
    ) -> Result<InPlaceHold<'_>, WorkbenchError> {
        let mut held = crate::execution::recover_lock(&self.held);
        loop {
            if !held.contains_key(specification_id) {
                held.insert(specification_id.to_owned(), None);
                return Ok(InPlaceHold {
                    turns: self,
                    specification_id: specification_id.to_owned(),
                });
            }
            drop(held);
            checkpoint()?;
            held = crate::execution::recover_lock(&self.held);
            held = match self.released.wait_timeout(held, WAIT_CHECK) {
                Ok((held, _)) => held,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// Refuses a write of `specification_id`'s folder that cannot be kept apart from a running
    /// in-place turn (a Git switch of its checkout): the turn change would credit it to the
    /// agent and its Undo would revert it.
    ///
    /// Errors: `Conflict` while an in-place turn (or its Undo) holds the specification.
    pub(crate) fn require_free(&self, specification_id: &str) -> Result<(), WorkbenchError> {
        if crate::execution::recover_lock(&self.held).contains_key(specification_id) {
            return Err(WorkbenchError::Conflict(
                "Your agent is editing this specification. Wait for the agent’s turn to finish."
                    .into(),
            ));
        }
        Ok(())
    }

    /// Holds `specification_id` when no in-place turn holds it now.
    ///
    /// Errors: `Conflict` while an in-place turn of the specification runs.
    pub(crate) fn hold_now(
        &self,
        specification_id: &str,
    ) -> Result<InPlaceHold<'_>, WorkbenchError> {
        let mut held = crate::execution::recover_lock(&self.held);
        if held.contains_key(specification_id) {
            return Err(WorkbenchError::Conflict(
                "Your agent is still editing this specification. Try again when it’s done.".into(),
            ));
        }
        held.insert(specification_id.to_owned(), None);
        Ok(InPlaceHold {
            turns: self,
            specification_id: specification_id.to_owned(),
        })
    }

    /// Runs `write`, PeerSpec's own write of `written` in `specification_id` (an accepted or
    /// automatically applied suggestion, a guest's edit, an Undo or Revert, the person's own
    /// change, the recovery of an interrupted one), beside the specification's running in-place
    /// turn, if any. The turn's snapshot and the end of its comparison wait meanwhile. Afterwards
    /// each written file the agent had not changed yet (its snapshot entry is one of the file's
    /// `replaces`) takes its new state in the snapshot, so the turn change never credits the
    /// write to the agent and its Undo restores the newly written text: the written `after` when
    /// `wrote` says the write is done (never what the agent may have written over it since),
    /// else what the file holds when that is one side of the write (an interrupted write). A file
    /// the agent changed first keeps the snapshot's text: the write's own base check refused it,
    /// or it overlaps and the turn change shows it.
    ///
    /// Returns `write`'s outcome. A file that cannot be kept apart (its bytes could not be
    /// stored) does not fail the write: it is logged, and the run's turn change says it may
    /// include PeerSpec's write.
    pub(crate) fn write_beside_turn<T>(
        &self,
        specification_id: &str,
        written: &[WrittenFile<'_>],
        objects: &ObjectStore,
        write: impl FnOnce() -> Result<T, WorkbenchError>,
        wrote: impl FnOnce(&Result<T, WorkbenchError>) -> bool,
    ) -> Result<T, WorkbenchError> {
        let baseline = crate::execution::recover_lock(&self.held)
            .get(specification_id)
            .cloned()
            .flatten();
        let Some(baseline) = baseline else {
            return write();
        };
        let mut snapshot = crate::execution::recover_lock(&baseline.snapshot);
        let outcome = write();
        let refreshed = baseline.refresh(&mut snapshot, written, objects, wrote(&outcome));
        baseline.generation.fetch_add(1, Ordering::SeqCst);
        if let Err(error) = refreshed {
            baseline.incomplete.store(true, Ordering::SeqCst);
            crate::diagnostics_log::warning(
                "agent.in_place",
                format_args!(
                    "a write beside an in-place turn was not kept apart from it ({}).",
                    error.code()
                ),
            );
        }
        outcome
    }
}

impl TurnBaseline {
    /// Gives each of `written` that still matches the snapshot its state after the write (see
    /// [`InPlaceTurns::write_beside_turn`]; `wrote` says the write is done). A file whose state
    /// cannot be known is left out of the snapshot and named, like one the snapshot could not
    /// read, so the turn does not record it.
    fn refresh(
        &self,
        snapshot: &mut Snapshot,
        written: &[WrittenFile<'_>],
        objects: &ObjectStore,
        wrote: bool,
    ) -> Result<(), WorkbenchError> {
        let folder = files::open_root(&self.root.path, Some(&snapshot.start.root_identity));
        let left_out: HashSet<String> = snapshot
            .start
            .skipped
            .iter()
            .map(|skipped| skipped.relative_path.clone())
            .collect();
        for file in written {
            if below_any(file.relative_path, &left_out) {
                continue;
            }
            let position = snapshot
                .files
                .iter()
                .position(|entry| entry.relative_path == file.relative_path);
            let before = position.map(|index| snapshot.files[index].digest.as_str());
            if !file.replaces.contains(&before) {
                continue;
            }
            let current = match &folder {
                Ok(folder) => read_entry(folder, file.relative_path, objects)?,
                Err(_) => Err(SnapshotSkip::Unreadable),
            };
            let holds = |digest: Option<&str>| match &current {
                Ok(entry) => entry.as_ref().map(|entry| entry.digest.as_str()) == digest,
                Err(_) => false,
            };
            let current = if wrote {
                if holds(file.after) {
                    current
                } else {
                    // The agent wrote over it since: the snapshot takes what PeerSpec wrote.
                    known_entry(file, &current, objects)
                }
            } else if file.replaces.iter().any(|side| holds(*side)) || holds(file.after) {
                current
            } else {
                // Not written, and the agent changed it since: the snapshot keeps its entry.
                continue;
            };
            if let Some(index) = position {
                snapshot.files.remove(index);
            }
            match current {
                Ok(Some(entry)) => snapshot.files.push(entry),
                Ok(None) => {}
                Err(reason) => snapshot.start.skipped.push(SkippedPath {
                    relative_path: file.relative_path.to_owned(),
                    reason,
                }),
            }
        }
        snapshot
            .files
            .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
        Ok(())
    }
}

/// The snapshot entry of `file` as PeerSpec wrote it (its `after`, whose object is in the store),
/// with the identity the file has now (`read`); the reason it is left out when the written
/// object cannot be found.
fn known_entry(
    file: &WrittenFile<'_>,
    read: &Result<Option<SourceEntry>, SnapshotSkip>,
    objects: &ObjectStore,
) -> Result<Option<SourceEntry>, SnapshotSkip> {
    let Some(digest) = file.after else {
        return Ok(None);
    };
    let bytes = crate::review::captured_object(objects.directory(), digest)
        .map_err(|_| SnapshotSkip::Unreadable)?;
    objects
        .install_checkpoint(digest, &bytes, &Cancellation::new())
        .map_err(|_| SnapshotSkip::Unreadable)?;
    let size = bytes.len();
    Ok(Some(SourceEntry {
        relative_path: file.relative_path.to_owned(),
        digest: digest.to_owned(),
        identity: match read {
            Ok(Some(entry)) => entry.identity.clone(),
            _ => String::new(),
        },
        size: size as usize,
    }))
}

/// The snapshot entry of the file at `relative_path` of `folder` now, under the snapshot's bounds:
/// `Ok(None)` when it is absent, the reason it is left out when it cannot be kept. The bytes of a
/// ordinary file are retained in Git.
///
/// Errors: storing the bytes.
fn read_entry(
    folder: &std::fs::File,
    relative_path: &str,
    objects: &ObjectStore,
) -> Result<Result<Option<SourceEntry>, SnapshotSkip>, WorkbenchError> {
    let Ok(path) = SpecPath::parse(relative_path) else {
        return Ok(Err(SnapshotSkip::InvalidPath));
    };
    let read = match files::read_verified_file_with_cancellation(
        folder,
        &path,
        SNAPSHOT_FILE_LIMIT,
        &Cancellation::new(),
    ) {
        Ok(read) => read,
        Err(WorkbenchError::NotFound(_)) => return Ok(Ok(None)),
        Err(WorkbenchError::Limit(_)) => return Ok(Err(SnapshotSkip::TooLarge)),
        Err(_) => return Ok(Err(SnapshotSkip::Unreadable)),
    };
    let digest = files::digest(&read.bytes);
    objects.install_checkpoint(&digest, &read.bytes, &Cancellation::new())?;
    Ok(Ok(Some(SourceEntry {
        relative_path: relative_path.to_owned(),
        digest,
        identity: read.identity,
        size: read.bytes.len(),
    })))
}

fn skipped_reason(exclusion: WalkExclusion) -> SnapshotSkip {
    match exclusion {
        WalkExclusion::Link => SnapshotSkip::Link,
        WalkExclusion::SkippedFolder => SnapshotSkip::SkippedFolder,
        WalkExclusion::InvalidPath => SnapshotSkip::InvalidPath,
        WalkExclusion::Unreadable => SnapshotSkip::Unreadable,
    }
}

fn below_any(path: &str, left_out: &HashSet<String>) -> bool {
    left_out.contains(path)
        || left_out.contains("")
        || path
            .match_indices('/')
            .any(|(end, _)| left_out.contains(&path[..end]))
}

/// Reads the specification folder `root` before an in-place turn (see the module
/// documentation), on the run's thread without the writer.
///
/// Errors: the folder was replaced (`Conflict`), the walk's resource limits (`Limit`),
/// cancellation (`Cancelled`), file-system failures (`Io`).
pub(crate) fn take_snapshot(
    root: &SpecificationRoot,
    objects: &ObjectStore,
    cancellation: &Cancellation,
) -> Result<Snapshot, WorkbenchError> {
    objects.prepare_checkpoints(cancellation)?;
    let folder = files::open_root(&root.path, Some(&root.identity))?;
    let walk = files::derivation_walk(&folder, cancellation)?;
    let mut skipped: Vec<SkippedPath> = walk
        .excluded
        .iter()
        .map(|(path, exclusion)| SkippedPath {
            relative_path: path.clone(),
            reason: skipped_reason(*exclusion),
        })
        .collect();
    let mut snapshot = Vec::with_capacity(walk.files.len());
    let mut retained = HashSet::new();
    for file in &walk.files {
        cancellation.check()?;
        let path = file.relative.as_str();
        if file.metadata.len() > SNAPSHOT_FILE_LIMIT {
            skipped.push(SkippedPath {
                relative_path: path.to_owned(),
                reason: SnapshotSkip::TooLarge,
            });
            continue;
        }
        let read = match files::read_verified_file_with_cancellation(
            &folder,
            &file.relative,
            SNAPSHOT_FILE_LIMIT,
            cancellation,
        ) {
            Ok(read) => read,
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(_) => {
                skipped.push(SkippedPath {
                    relative_path: path.to_owned(),
                    reason: SnapshotSkip::Unreadable,
                });
                continue;
            }
        };
        let digest = files::digest(&read.bytes);
        if retained.insert(digest.clone()) {
            objects.install_checkpoint(&digest, &read.bytes, cancellation)?;
        }
        snapshot.push(SourceEntry {
            relative_path: path.to_owned(),
            digest,
            identity: read.identity,
            size: read.bytes.len(),
        });
    }
    skipped.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(Snapshot {
        start: InPlaceStart {
            root_identity: root.identity.clone(),
            skipped,
        },
        files: snapshot,
    })
}

/// A file's stamp outside the specification: a change of either counts as a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    size: u64,
    modified: Option<SystemTime>,
}

/// Where an in-place turn's project lies around its specification folder: the repository root
/// (or a non-Git project's folder), canonical, and the specification folder's path below it.
pub(crate) struct OutsideScope {
    root: PathBuf,
    specification: String,
}

impl OutsideScope {
    /// The scope of the specification folder `specification` (canonical) in the turn's
    /// repository or project root `root`; `None` when the folder is the root or not below it, so
    /// nothing of the project lies outside it.
    pub(crate) fn of(root: &Path, specification: &Path) -> Option<Self> {
        let relative = specification.strip_prefix(root).ok()?;
        let names: Vec<&str> = relative
            .components()
            .map(|component| component.as_os_str().to_str())
            .collect::<Option<_>>()?;
        (!names.is_empty()).then(|| Self {
            root: root.to_owned(),
            specification: names.join("/"),
        })
    }
}

/// The project's files outside an in-place turn's specification folder, stamped before the turn
/// (SPEC-035 D5, see the module documentation). A Git project lists its working tree without
/// ignored files; any other project is walked with the source rules' skipped names. PeerSpec's
/// data folder, files over [`SNAPSHOT_FILE_LIMIT`] and folders directly holding
/// [`CROWDED_FOLDER_FILES`] files or more are left out, like the snapshot's.
pub(crate) enum Outside {
    /// Nothing of the project lies outside the specification folder.
    Nothing,
    /// Not checked: more than [`OUTSIDE_FILE_LIMIT`] files, a listing that failed, or a turn
    /// recorded after a restart (its stamps are not kept).
    Unchecked,
    Stamped {
        scope: OutsideScope,
        files: BTreeMap<String, FileStamp>,
        left_out: HashSet<String>,
    },
}

impl Outside {
    /// Stamps `scope`'s files before a turn (`None`: nothing lies outside). A listing that fails
    /// or exceeds the bound is [`Outside::Unchecked`], logged.
    pub(crate) fn before_turn(
        scope: Option<OutsideScope>,
        data_directory: &Path,
        cancellation: &Cancellation,
    ) -> Result<Self, WorkbenchError> {
        let Some(scope) = scope else {
            return Ok(Self::Nothing);
        };
        match stamp_outside(&scope, data_directory, cancellation) {
            Ok(Some((files, left_out))) => Ok(Self::Stamped {
                scope,
                files,
                left_out,
            }),
            Ok(None) => Ok(Self::Unchecked),
            Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
            Err(error) => {
                crate::diagnostics_log::warning(
                    "agent.in_place",
                    format_args!(
                        "files outside the specification were not stamped ({}).",
                        error.code()
                    ),
                );
                Ok(Self::Unchecked)
            }
        }
    }

    /// The root-relative paths of the files that changed (written, added or removed) since the
    /// stamps with how each changed, sorted by path; `None` when they cannot be checked (see
    /// [`Outside::Unchecked`]). A file left out before or now is not compared.
    fn changed(&self, data_directory: &Path) -> Option<Vec<(String, OutsideChange)>> {
        let (scope, before, before_left_out) = match self {
            Self::Nothing => return Some(Vec::new()),
            Self::Unchecked => return None,
            Self::Stamped {
                scope,
                files,
                left_out,
            } => (scope, files, left_out),
        };
        let (after, after_left_out) =
            match stamp_outside(scope, data_directory, &Cancellation::new()) {
                Ok(Some(stamped)) => stamped,
                Ok(None) => return None,
                Err(error) => {
                    crate::diagnostics_log::warning(
                        "agent.in_place",
                        format_args!(
                            "files outside the specification were not compared ({}).",
                            error.code()
                        ),
                    );
                    return None;
                }
            };
        let left_out: HashSet<String> = before_left_out.union(&after_left_out).cloned().collect();
        let paths: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        Some(
            paths
                .into_iter()
                .filter(|path| !below_any(path, &left_out))
                .filter_map(|path| {
                    let change = match (before.get(path), after.get(path)) {
                        (None, Some(_)) => OutsideChange::Added,
                        (Some(_), None) => OutsideChange::Deleted,
                        (Some(was), Some(is)) if was != is => OutsideChange::Modified,
                        _ => return None,
                    };
                    Some((path.clone(), change))
                })
                .collect(),
        )
    }
}

/// The stamps of `scope`'s files and the paths left out (see [`Outside`]); `None` past
/// [`OUTSIDE_FILE_LIMIT`].
///
/// Errors: the Git listing's, the walk's (its own entry and depth limits included), cancellation.
fn stamp_outside(
    scope: &OutsideScope,
    data_directory: &Path,
    cancellation: &Cancellation,
) -> Result<Option<(BTreeMap<String, FileStamp>, HashSet<String>)>, WorkbenchError> {
    let mut inside = HashSet::from([scope.specification.clone()]);
    // PeerSpec's own records change during every turn.
    inside.extend(
        crate::platform::canonicalize(data_directory)
            .ok()
            .and_then(|data| OutsideScope::of(&scope.root, &data))
            .map(|data| data.specification),
    );
    let outside = |path: &str| !below_any(path, &inside);
    let mut found: Vec<(String, FileStamp)> = Vec::new();
    let mut add = |path: String, metadata: &std::fs::Metadata| -> bool {
        found.push((
            path,
            FileStamp {
                size: metadata.len(),
                modified: metadata.modified().ok(),
            },
        ));
        found.len() <= OUTSIDE_FILE_LIMIT
    };
    match crate::repository::working_tree_files(data_directory, &scope.root, cancellation)? {
        Some(paths) => {
            for path in paths.into_iter().filter(|path| outside(path)) {
                cancellation.check()?;
                // A tracked file removed from the working tree, or a submodule, has no stamp.
                let Ok(metadata) = std::fs::symlink_metadata(scope.root.join(&path)) else {
                    continue;
                };
                if metadata.is_file() && !add(path, &metadata) {
                    return Ok(None);
                }
            }
        }
        None => {
            let folder = files::open_root(&scope.root, None)?;
            let walk = files::derivation_walk(&folder, cancellation)?;
            for file in &walk.files {
                let path = file.relative.as_str();
                if outside(path) && !add(path.to_owned(), &file.metadata) {
                    return Ok(None);
                }
            }
        }
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (path, _) in &found {
        *counts
            .entry(path.rsplit_once('/').map_or("", |(folder, _)| folder))
            .or_default() += 1;
    }
    let mut left_out: HashSet<String> = counts
        .into_iter()
        .filter(|(_, count)| *count >= CROWDED_FOLDER_FILES)
        .map(|(folder, _)| folder.to_owned())
        .collect();
    left_out.extend(
        found
            .iter()
            .filter(|(_, stamp)| stamp.size > SNAPSHOT_FILE_LIMIT)
            .map(|(path, _)| path.clone()),
    );
    let files = found
        .into_iter()
        .filter(|(path, _)| !below_any(path, &left_out))
        .collect();
    Ok(Some((files, left_out)))
}

/// What a turn changed in its folder, compared with its snapshot.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TurnDiff {
    /// Sorted by path; their after objects are installed (unless `too_large`).
    pub entries: Vec<Entry>,
    /// The snapshot entries of the `Modified` and `Deleted` targets, sorted by path.
    pub inventory: Vec<SourceEntry>,
    /// Changed entries outside the source or safety bounds, with an explicit reason.
    pub excluded: Vec<ExcludedFile>,
    /// More than 2,000 entries: nothing can be recorded.
    pub too_large: bool,
}

/// Compares the folder `root` (opened under the snapshot's identity) with `snapshot` after the
/// turn, without the writer. Git compares retained byte trees; unsupported paths never become
/// false deletions. A binary file participates exactly like text, without a text diff.
///
/// Errors: the folder was replaced (`Conflict`), the walk's limits (`Limit`), `Io`.
pub(crate) fn compare(
    root: &SpecificationRoot,
    snapshot: &Snapshot,
    objects: &ObjectStore,
) -> Result<TurnDiff, WorkbenchError> {
    let after = take_snapshot(root, objects, &Cancellation::new())?;
    let checkpoints = crate::repository::checkpoints::Checkpoints::open(
        objects.directory(),
        &Cancellation::new(),
    )?;
    let left_out: HashSet<String> = snapshot
        .start
        .skipped
        .iter()
        .chain(&after.start.skipped)
        .map(|entry| entry.relative_path.clone())
        .collect();
    let mut before_files = Vec::new();
    let mut excluded = Vec::new();
    for skipped in &after.start.skipped {
        if matches!(
            skipped.reason,
            SnapshotSkip::SkippedFolder | SnapshotSkip::CrowdedFolder
        ) || snapshot
            .start
            .skipped
            .iter()
            .any(|before| before == skipped)
        {
            continue;
        }
        excluded.push(ExcludedFile {
            relative_path: skipped.relative_path.clone(),
            reason: match skipped.reason {
                SnapshotSkip::TooLarge => ExcludedReason::TooLarge,
                SnapshotSkip::Link => ExcludedReason::Link,
                SnapshotSkip::InvalidPath => ExcludedReason::InvalidPath,
                _ => ExcludedReason::Unreadable,
            },
        });
    }
    for skipped in &snapshot.start.skipped {
        if after
            .files
            .iter()
            .any(|file| file.relative_path == skipped.relative_path)
        {
            excluded.push(ExcludedFile {
                relative_path: skipped.relative_path.clone(),
                reason: if skipped.reason == SnapshotSkip::TooLarge {
                    ExcludedReason::TooLarge
                } else {
                    ExcludedReason::Unreadable
                },
            });
        }
    }
    for file in &snapshot.files {
        if below_any(&file.relative_path, &left_out) {
            continue;
        }
        // Captures from before Git checkpoints kept only reviewable text. Preserve that
        // historical boundary rather than inventing missing binary before bytes.
        if !crate::repository::checkpoints::exists(objects.directory(), &file.digest)? {
            match crate::review::captured_object(objects.directory(), &file.digest) {
                Ok(bytes) => {
                    objects.install_checkpoint(&file.digest, &bytes, &Cancellation::new())?
                }
                Err(_) if !crate::storage::contains_object(objects.directory(), &file.digest)? => {
                    excluded.push(ExcludedFile {
                        relative_path: file.relative_path.clone(),
                        reason: ExcludedReason::Unreadable,
                    });
                    continue;
                }
                Err(error) => return Err(error),
            }
        }
        before_files.push(file.clone());
    }
    let excluded_paths: HashSet<&str> = excluded
        .iter()
        .map(|file| file.relative_path.as_str())
        .collect();
    let after_files: Vec<SourceEntry> = after
        .files
        .into_iter()
        .filter(|file| {
            !below_any(&file.relative_path, &left_out)
                && !excluded_paths.contains(file.relative_path.as_str())
        })
        .collect();
    let before_tree = checkpoints.tree(&before_files)?;
    let after_tree = checkpoints.tree(&after_files)?;
    let before: BTreeMap<&str, &SourceEntry> = before_files
        .iter()
        .map(|file| (file.relative_path.as_str(), file))
        .collect();
    let after: BTreeMap<&str, &SourceEntry> = after_files
        .iter()
        .map(|file| (file.relative_path.as_str(), file))
        .collect();
    let mut diff = TurnDiff {
        excluded,
        ..TurnDiff::default()
    };
    for path in checkpoints.changed(&before_tree, &after_tree)? {
        let previous = before.get(path.as_str()).copied();
        let current = after.get(path.as_str()).copied();
        let kind = match (previous, current) {
            (None, Some(_)) => EntryKind::Added,
            (Some(_), None) => EntryKind::Deleted,
            (Some(_), Some(_)) => EntryKind::Modified,
            (None, None) => {
                return Err(WorkbenchError::RecoveryRequired(
                    "A Git diff named a file outside its checkpoint.".into(),
                ));
            }
        };
        if let Some(previous) = previous {
            diff.inventory.push(previous.clone());
        }
        diff.entries.push(Entry {
            relative_path: path,
            kind,
            before_digest: previous.map(|file| file.digest.clone()),
            after_digest: current.map(|file| file.digest.clone()),
        });
    }
    let swapped = file_folder_swaps(&diff.entries);
    diff.entries
        .retain(|entry| !swapped.contains(&entry.relative_path));
    diff.inventory
        .retain(|entry| !swapped.contains(&entry.relative_path));
    diff.excluded
        .extend(swapped.into_iter().map(|relative_path| ExcludedFile {
            relative_path,
            reason: ExcludedReason::FileFolderSwap,
        }));
    diff.entries
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    diff.inventory
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    diff.excluded
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    diff.too_large = diff.entries.len() > PROPOSAL_ENTRY_LIMIT;
    Ok(diff)
}

/// The snapshot key of an in-place run whose turn change is settled: recorded, found empty, or
/// flagged as not recordable. Written in the same transaction as the outcome, so a run without it
/// that has ended still has its change to record (the app stopped first), which start-up and a
/// resolved source recovery do ([`record_unsettled`]). Kept by every snapshot save
/// (`persistence::RECORDED_KEYS`).
pub(crate) const SETTLED_KEY: &str = "$.in_place_settled";

/// Marks run `run_id`'s turn change settled ([`SETTLED_KEY`]) in the caller's transaction.
fn mark_settled(connection: &rusqlite::Connection, run_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        &format!("UPDATE agent_runs SET snapshot=json_set(snapshot,'{SETTLED_KEY}',json('true')) WHERE id=?1"),
        [run_id],
    )?;
    Ok(())
}

/// Schema 49: every in-place run that had ended is settled (its turn change was recorded or
/// flagged by the build that ran it), inside the upgrade transaction. A run still active is left
/// for start-up recovery, which interrupts it and records its change.
pub(crate) fn settle_ended_runs(connection: &rusqlite::Connection) -> Result<(), WorkbenchError> {
    connection.execute(
        &format!(
            "UPDATE agent_runs SET snapshot=json_set(snapshot,'{SETTLED_KEY}',json('true'))
             WHERE json_valid(snapshot)
               AND json_extract(snapshot,'$.status') NOT IN ('Preparing','Running','WaitingForAnswers','Applying','Queued')
               AND id IN (SELECT run_id FROM agent_captures
                          WHERE json_valid(manifest) AND json_type(manifest,'$.in_place') IS NOT NULL)"
        ),
        [],
    )?;
    Ok(())
}

/// The rationale of a turn change: the agent's answer, or what ended the turn.
fn rationale(run: &AgentRun) -> String {
    let answer = run.provisional_text.trim();
    let text = match run.status {
        AgentRunStatus::Completed if !answer.is_empty() => answer,
        AgentRunStatus::Completed => "The agent changed these files.",
        AgentRunStatus::Stopped => {
            "The agent was stopped before it finished; these are the changes it had made."
        }
        _ => "The agent’s turn ended early; these are the changes it had made.",
    };
    let mut end = text.len().min(crate::review::RATIONALE_LIMIT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// Records the turn change of in-place run `run_id` once its turn ended, whatever its outcome
/// (see the module documentation): compares the folder with the `baseline`'s snapshot and, when
/// the turn changed a file, publishes the turn change and the run's excluded files in one
/// transaction, then the notices, among them `DocumentChanged` for each changed document, so
/// readers and a shared specification's guests get the turn's final text without waiting for the
/// file watcher. PeerSpec's own writes of the specification wait meanwhile. Returns the turn
/// change's identity; `None` when nothing changed or the change was too large to record (the run
/// then says so).
///
/// Errors: the comparison's, and storage.
pub(super) fn record(
    core: &CoreState,
    run_id: &str,
    baseline: &TurnBaseline,
) -> Result<Option<String>, WorkbenchError> {
    // A folder diff has no author. Only an admitted edit may claim it, including when recovery
    // compares a retained baseline long after the provider has exited.
    let (action, output_id): (String, String) = core.reads()?.query_row(
        "SELECT json_extract(manifest,'$.action'), json_extract(manifest,'$.proposal_id')
         FROM agent_captures WHERE run_id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let action: super::AgentAction = serde_json::from_str(&action)?;
    if action.intent != super::AgentActionIntent::RequestEdit {
        mark_settled(&core.writer()?.store.connection, run_id)?;
        return Ok(None);
    }
    let root = &baseline.root;
    // Compared without the lock, so PeerSpec's writes meanwhile do not wait for the walk; when
    // one wrote meanwhile, the comparison is made again under the lock, which is then kept until
    // the turn change is published.
    let (taken, generation) = {
        let snapshot = crate::execution::recover_lock(&baseline.snapshot);
        (snapshot.clone(), baseline.generation.load(Ordering::SeqCst))
    };
    let outside = baseline.outside.changed(core.directory());
    let mut diff = compare(root, &taken, core.objects())?;
    let snapshot = crate::execution::recover_lock(&baseline.snapshot);
    if baseline.generation.load(Ordering::SeqCst) != generation {
        diff = compare(root, &snapshot, core.objects())?;
    }
    let outside_unchecked = outside.is_none();
    let outside_changed = outside.as_ref().is_some_and(|files| !files.is_empty());
    diff.excluded.extend(
        outside
            .into_iter()
            .flatten()
            .map(|(relative_path, change)| ExcludedFile {
                relative_path,
                reason: ExcludedReason::OutsideSpecification(change),
            }),
    );
    if diff.entries.is_empty() && diff.excluded.is_empty() && !outside_unchecked {
        let state = core.writer()?;
        mark_settled(&state.store.connection, run_id)?;
        return Ok(None);
    }
    let state = core.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let mut run = persistence::load(&transaction, run_id)?
        .ok_or_else(|| super::unavailable("The in-place turn has no admitted provider run."))?;
    let mut recorded = None;
    // Every changed text document; a deleted one has no revision. A change too large to record
    // did not store its texts, so it announces no revision at all.
    let documents: Vec<(String, Option<String>)> = if diff.too_large {
        Vec::new()
    } else {
        diff.entries
            .iter()
            .map(|entry| (entry.relative_path.clone(), entry.after_digest.clone()))
            .collect()
    };
    let resync = diff.too_large;
    if diff.too_large {
        run.error = Some(format!(
            "The agent’s {} changed files are too large to record, so they cannot be undone here; use Version history.",
            diff.entries.len()
        ));
    } else if !diff.entries.is_empty() || outside_changed {
        let summary = crate::review::publish_turn_change(
            &transaction,
            core.directory(),
            crate::review::TurnChangePublication {
                run_id: run_id.to_owned(),
                proposal_id: output_id,
                rationale: rationale(&run),
                root_identity: snapshot.start.root_identity.clone(),
                inventory: diff.inventory,
                entries: diff.entries,
                outside_changed,
            },
        )?;
        recorded = Some(summary.proposal_id);
        // The turn change is part of its discussion, recorded after the turn's end was announced:
        // a new discussion version makes `publish_run` below announce the discussion again, so
        // readers that saw the ended turn without its change (a viewer's ask state) read it.
        transaction.execute(
            "UPDATE conversations SET version=version+1 WHERE id=?1",
            [&run.conversation_id],
        )?;
        if baseline.incomplete.load(Ordering::SeqCst) {
            run.error = Some(INCOMPLETE.to_owned());
        }
    }
    if outside_unchecked {
        run.error = Some(match run.error.take() {
            Some(error) => format!("{error} {OUTSIDE_UNCHECKED}"),
            None => OUTSIDE_UNCHECKED.to_owned(),
        });
    }
    run.excluded_files.extend(diff.excluded);
    persistence::save(&transaction, &run)?;
    mark_settled(&transaction, run_id)?;
    transaction.commit()?;
    let mut deleted = resync;
    for (relative_path, revision) in documents {
        match revision {
            Some(revision) => {
                state.publish(crate::ChangeKind::DocumentChanged {
                    specification_id: root.specification_id.clone(),
                    relative_path,
                    revision,
                })?;
            }
            None => deleted = true,
        }
    }
    if deleted {
        // A deleted document has no revision to announce, as for an applied suggestion; nor
        // has a change too large to record.
        state.publish(crate::ChangeKind::Resync)?;
    }
    crate::review::publish_decision(&state, &root.specification_id)?;
    persistence::publish_run(&state, run_id)?;
    Ok(recorded)
}

#[cfg(test)]
#[path = "in_place_tests.rs"]
mod tests;

/// [`record`] for a turn that has ended: when the change cannot be recorded (the folder was
/// replaced, grew past the walk limits, or storage failed) the run says so, because the folder
/// keeps the edits with no turn change and no Undo; Version history still has them. The failure
/// is also logged; a failure to save the run's error is logged and nothing more can be done.
pub(super) fn record_or_flag(core: &CoreState, run_id: &str, baseline: &TurnBaseline) {
    let Err(error) = record(core, run_id, baseline) else {
        return;
    };
    crate::diagnostics_log::warning(
        "agent.in_place",
        format_args!(
            "the change of an in-place turn was not recorded ({}).",
            error.code()
        ),
    );
    if let Err(error) = flag_unrecorded(core, run_id) {
        crate::diagnostics_log::warning(
            "agent.in_place",
            format_args!(
                "the unrecorded turn was not flagged on its run ({}).",
                error.code()
            ),
        );
    }
}

/// Records the turn change of every in-place run that ended without one ([`SETTLED_KEY`] absent):
/// the app stopped while the turn ran (start-up recovery marked it interrupted) or after the run
/// ended and before its change was recorded. Its edits stay in the folder, so they are compared
/// with the capture's snapshot like a turn that ended ([`record_or_flag`]) and get their turn
/// change and Undo; the run's result receipt names it, as a stopped turn's names its suggestion.
/// A run whose specification still has a source operation waiting for a decision waits for that
/// decision (its files may hold either side of it): resolving it calls this again. Called at
/// start-up, before any turn can hold a specification, and after a resolved source recovery,
/// while that specification's turns are refused by its reservation until now. A change or capture
/// that cannot be recorded or read flags the run.
pub(crate) fn record_unsettled(core: &CoreState) {
    let unsettled = core.reads().and_then(|reads| unsettled_runs(&reads));
    let run_ids = match unsettled {
        Ok(run_ids) => run_ids,
        Err(error) => {
            crate::diagnostics_log::warning(
                "agent.in_place",
                format_args!(
                    "unsettled in-place turns could not be listed ({}).",
                    error.code()
                ),
            );
            return;
        }
    };
    for (run_id, specification_id) in &run_ids {
        // A turn of the specification still holds it (its worker records its own change), or
        // an Undo runs: this run is recorded when the specification is next free.
        let Ok(hold) = core.in_place_turns().hold_now(specification_id) else {
            continue;
        };
        let found = core
            .reads()
            .and_then(|reads| super::capture::in_place_baseline(&reads, run_id))
            .and_then(|found| {
                let Some((root, snapshot)) = found else {
                    return Ok(());
                };
                let baseline = Arc::new(TurnBaseline {
                    root,
                    snapshot: Mutex::new(snapshot),
                    generation: AtomicU64::new(0),
                    incomplete: AtomicBool::new(false),
                    // The stamps taken before the turn were not kept across the restart.
                    outside: Outside::Unchecked,
                });
                // PeerSpec's own writes meanwhile are kept apart as beside a running turn.
                hold.name(baseline.clone());
                match record(core, run_id, &baseline)? {
                    Some(proposal_id) => name_in_receipt(core, run_id, &proposal_id),
                    None => Ok(()),
                }
            });
        match found {
            Ok(()) => {}
            Err(error) => {
                crate::diagnostics_log::warning(
                    "agent.in_place",
                    format_args!(
                        "the change of an interrupted in-place turn was not recorded ({}).",
                        error.code()
                    ),
                );
                if let Err(error) = flag_unrecorded(core, run_id) {
                    crate::diagnostics_log::warning(
                        "agent.in_place",
                        format_args!(
                            "the unrecorded turn was not flagged on its run ({}).",
                            error.code()
                        ),
                    );
                }
            }
        }
    }
}

/// The ended in-place runs without a settled turn change ([`SETTLED_KEY`]) whose specification
/// no source operation holds, oldest first.
fn unsettled_runs(
    connection: &rusqlite::Connection,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    let mut query = connection.prepare(&format!(
        "SELECT r.id,d.specification_id FROM agent_runs r
         JOIN agent_captures c ON c.run_id=r.id
         JOIN conversations d ON d.id=r.conversation_id
         WHERE json_valid(r.snapshot) AND json_type(r.snapshot,'{SETTLED_KEY}') IS NULL
           AND json_extract(r.snapshot,'$.status') NOT IN ('Preparing','Running','WaitingForAnswers','Applying','Queued')
           AND json_valid(c.manifest) AND json_type(c.manifest,'$.in_place') IS NOT NULL
           AND NOT EXISTS(SELECT 1 FROM source_reservations s WHERE s.specification_id=d.specification_id)
         ORDER BY r.ordinal"
    ))?;
    Ok(query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// Gives the interrupted run `run_id` a result receipt naming its turn change `proposal_id`, so
/// the run shows it; its digest says it was interrupted, so a late result for the run is refused
/// as a different one.
fn name_in_receipt(
    core: &CoreState,
    run_id: &str,
    proposal_id: &str,
) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    state.store.connection.execute(
        "INSERT OR IGNORE INTO agent_result_receipts(run_id,digest,proposal_id) VALUES(?1,?2,?3)",
        rusqlite::params![
            run_id,
            crate::digest::DigestEncoder::new("agent-interrupted-in-place").finish(),
            proposal_id
        ],
    )?;
    persistence::publish_run(&state, run_id)
}

fn flag_unrecorded(core: &CoreState, run_id: &str) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    let mut run = persistence::load(&state.store.connection, run_id)?
        .ok_or_else(|| super::unavailable("The in-place turn has no admitted provider run."))?;
    run.error = Some(UNRECORDED.to_owned());
    let transaction = state.store.connection.unchecked_transaction()?;
    persistence::save(&transaction, &run)?;
    // Decided: recording it again later would credit later edits of the folder to the agent.
    mark_settled(&transaction, run_id)?;
    transaction.commit()?;
    persistence::publish_run(&state, run_id)
}

const INCOMPLETE: &str = "The agent’s turn change may include a change PeerSpec wrote while the turn ran; check it before you undo it.";

const OUTSIDE_UNCHECKED: &str = "Changes outside the specification were not checked.";
const UNRECORDED: &str = "The agent’s changes could not be recorded, so they cannot be undone here; use Version history.";

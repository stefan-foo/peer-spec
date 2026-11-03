//! In-place turns (SPEC-035 D5): at Edit automatically and Full access, a specification
//! discussion's agent edits the real specification folder instead of a private copy, and every
//! turn's change can be undone.
//!
//! - **One at a time.** In-place turns that change the same specification run one after another
//!   ([`InPlaceTurns`]); a waiting turn stays `Preparing` until the turn before it recorded its
//!   change. Review changes keeps its private copies, which run side by side.
//! - **Snapshot.** Before the turn, [`take_snapshot`] reads the working folder (the
//!   specification folder) into the object store, bounded like Codex's ghost snapshots: files over
//!   [`SNAPSHOT_FILE_LIMIT`] and folders holding [`CROWDED_FOLDER_FILES`] files or more are left
//!   out and named ([`SkippedPath`]), as are the names the source rules always skip. Only text
//!   files a change may record have their bytes kept; every other file is hashed, so a change to
//!   it is reported. The snapshot's files are the capture's `sources` and its start
//!   ([`InPlaceStart`]) is frozen in the capture, so the run's capture keeps its objects while the
//!   turn runs.
//! - **Turn change.** Whatever the turn's outcome (completed, stopped or failed), [`record`]
//!   compares the folder with the snapshot, which also catches changes made by commands, and
//!   records one turn change: an `Accepted` proposal with `applied_in_place`
//!   (`review::publish_turn_change`), with its local history entries. A turn that changed nothing
//!   records nothing. Undo is `review`'s (`Workbench::undo_turn_change`).
//!
//! Dependency direction: uses `files` (walks and verified reads), the object store, `workspace`
//! (the specification root and the shared derivation rules) and `review` (the turn change record);
//! `agent`'s run preparation calls it.
use super::workspace::{
    ExcludedFile, ExcludedReason, PROPOSAL_ENTRY_LIMIT, PROPOSAL_TEXT_LIMIT, SpecificationRoot,
    file_folder_swaps,
};
use super::{AgentRun, AgentRunStatus, persistence};
use crate::files::{self, WalkExclusion};
use crate::review::{Entry, EntryKind, SourceEntry};
use crate::spec_path::SpecPath;
use crate::storage::ObjectStore;
use crate::{Cancellation, CoreState, WorkbenchError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Files larger than this are left out of a snapshot (Codex's ghost snapshot bound).
pub(crate) const SNAPSHOT_FILE_LIMIT: u64 = 10 * 1024 * 1024;
/// A folder that directly holds this many files or more is left out of a snapshot (Codex's ghost
/// snapshot bound for untracked folders: dependency and build output).
pub(crate) const CROWDED_FOLDER_FILES: usize = 200;
/// How often a turn waiting for another in-place turn of its specification checks for a stop.
const WAIT_CHECK: Duration = Duration::from_millis(250);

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
/// its digest. The objects of [`recordable`] files are in the object store.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub start: InPlaceStart,
    pub files: Vec<SourceEntry>,
}

/// Whether a change of the file at `path` of `size` bytes can be recorded and undone: a text file
/// that proposals, own changes and local history change, within the text limit.
fn recordable(path: &str, size: u64) -> bool {
    files::is_editable_text(path) && size <= files::TEXT_LIMIT
}

/// The in-place turns that hold their specification now (D5: one at a time per specification).
/// Process-wide and in memory: a turn holds its specification from its preparation until its
/// turn change is recorded, and a restart ends every turn. The lock is a leaf.
#[derive(Default)]
pub(crate) struct InPlaceTurns {
    held: Mutex<HashSet<String>>,
    released: Condvar,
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
            if held.insert(specification_id.to_owned()) {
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

    /// Holds `specification_id` when no in-place turn holds it now.
    ///
    /// Errors: `Conflict` while an in-place turn of the specification runs.
    pub(crate) fn hold_now(&self, specification_id: &str) -> Result<InPlaceHold<'_>, WorkbenchError> {
        if crate::execution::recover_lock(&self.held).insert(specification_id.to_owned()) {
            Ok(InPlaceHold {
                turns: self,
                specification_id: specification_id.to_owned(),
            })
        } else {
            Err(WorkbenchError::Conflict(
                "Your agent is still editing this specification. Try again when it’s done.".into(),
            ))
        }
    }
}

fn skipped_reason(exclusion: WalkExclusion) -> SnapshotSkip {
    match exclusion {
        WalkExclusion::Link => SnapshotSkip::Link,
        WalkExclusion::SkippedFolder => SnapshotSkip::SkippedFolder,
        WalkExclusion::InvalidPath => SnapshotSkip::InvalidPath,
        WalkExclusion::Unreadable => SnapshotSkip::Unreadable,
    }
}

/// The folders of `walk` that directly hold [`CROWDED_FOLDER_FILES`] files or more, by path (the
/// root is `""`).
fn crowded_folders(walk: &files::DerivationWalk) -> HashSet<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for file in &walk.files {
        let folder = file
            .relative
            .parent()
            .map(|parent| parent.as_str().to_owned())
            .unwrap_or_default();
        *counts.entry(folder).or_default() += 1;
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count >= CROWDED_FOLDER_FILES)
        .map(|(folder, _)| folder)
        .collect()
}

/// The folder of `path`, `""` for a file of the root.
fn folder_of(path: &SpecPath) -> String {
    path.parent()
        .map(|parent| parent.as_str().to_owned())
        .unwrap_or_default()
}

/// Whether `path` is `left_out` itself or lies below one of its folders.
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
    let folder = files::open_root(&root.path, Some(&root.identity))?;
    let walk = files::derivation_walk(&folder, cancellation)?;
    let crowded = crowded_folders(&walk);
    let mut skipped: Vec<SkippedPath> = walk
        .excluded
        .iter()
        .map(|(path, exclusion)| SkippedPath {
            relative_path: path.clone(),
            reason: skipped_reason(*exclusion),
        })
        .collect();
    skipped.extend(crowded.iter().map(|folder| SkippedPath {
        relative_path: folder.clone(),
        reason: SnapshotSkip::CrowdedFolder,
    }));
    let mut snapshot = Vec::with_capacity(walk.files.len());
    for file in &walk.files {
        cancellation.check()?;
        let path = file.relative.as_str();
        if crowded.contains(&folder_of(&file.relative)) {
            continue;
        }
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
        if recordable(path, read.bytes.len() as u64) {
            objects.install(&digest, &read.bytes)?;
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

/// What a turn changed in its folder, compared with its snapshot.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TurnDiff {
    /// Sorted by path; their after objects are installed (unless `too_large`).
    pub entries: Vec<Entry>,
    /// The snapshot entries of the `Modified` and `Deleted` targets, sorted by path.
    pub inventory: Vec<SourceEntry>,
    /// Changed files no turn change can record: not text, too large, or swapped with a folder.
    pub excluded: Vec<ExcludedFile>,
    /// More than 2,000 entries or 4 MiB of after text: nothing can be recorded.
    pub too_large: bool,
}

/// Compares the folder `root` (opened under the snapshot's identity) with `snapshot` after the
/// turn, without the writer. A file left out of the snapshot, or below a folder it left out, is
/// not compared; neither is a file below a folder that is crowded now. A recordable file that
/// changed is an entry with its after object installed; any other changed file is excluded.
///
/// Errors: the folder was replaced (`Conflict`), the walk's limits (`Limit`), `Io`.
pub(crate) fn compare(
    root: &SpecificationRoot,
    snapshot: &Snapshot,
    objects: &ObjectStore,
) -> Result<TurnDiff, WorkbenchError> {
    let cancellation = Cancellation::new();
    let folder = files::open_root(&root.path, Some(&snapshot.start.root_identity))?;
    let walk = files::derivation_walk(&folder, &cancellation)?;
    let mut left_out: HashSet<String> = snapshot
        .start
        .skipped
        .iter()
        .map(|skipped| skipped.relative_path.clone())
        .collect();
    left_out.extend(crowded_folders(&walk));
    left_out.extend(walk.excluded.iter().map(|(path, _)| path.clone()));
    let before: BTreeMap<&str, &SourceEntry> = snapshot
        .files
        .iter()
        .map(|entry| (entry.relative_path.as_str(), entry))
        .collect();
    let mut diff = TurnDiff::default();
    let mut present: HashSet<&str> = HashSet::new();
    let mut after_text_bytes = 0_u64;
    let excluded = |path: &str, reason| ExcludedFile {
        relative_path: path.to_owned(),
        reason,
    };
    for file in &walk.files {
        let path = file.relative.as_str();
        if below_any(path, &left_out) {
            continue;
        }
        present.insert(path);
        let size = file.metadata.len();
        let earlier = before.get(path).copied();
        if size > SNAPSHOT_FILE_LIMIT {
            diff.excluded
                .push(excluded(path, ExcludedReason::TooLarge));
            continue;
        }
        let bytes = match files::read_verified_with_cancellation(
            &folder,
            &file.relative,
            SNAPSHOT_FILE_LIMIT,
            &cancellation,
        ) {
            Ok(bytes) => bytes,
            Err(_) => {
                diff.excluded
                    .push(excluded(path, ExcludedReason::Unreadable));
                continue;
            }
        };
        let after_digest = files::digest(&bytes);
        if earlier.is_some_and(|earlier| earlier.digest == after_digest) {
            continue;
        }
        let was_recordable = earlier.is_none_or(|earlier| recordable(path, earlier.size as u64));
        if !files::is_editable_text(path) {
            diff.excluded.push(excluded(path, ExcludedReason::NotText));
            continue;
        }
        if size > files::TEXT_LIMIT || !was_recordable {
            diff.excluded
                .push(excluded(path, ExcludedReason::TooLarge));
            continue;
        }
        if std::str::from_utf8(&bytes).is_err() || bytes.contains(&0) {
            diff.excluded.push(excluded(path, ExcludedReason::NotText));
            continue;
        }
        after_text_bytes += bytes.len() as u64;
        if diff.entries.len() < PROPOSAL_ENTRY_LIMIT && after_text_bytes <= PROPOSAL_TEXT_LIMIT {
            objects.install(&after_digest, &bytes)?;
        }
        diff.entries.push(Entry {
            relative_path: path.to_owned(),
            kind: if earlier.is_some() {
                EntryKind::Modified
            } else {
                EntryKind::Added
            },
            before_digest: earlier.map(|earlier| earlier.digest.clone()),
            after_digest: Some(after_digest),
        });
    }
    for (path, earlier) in &before {
        if present.contains(path) || below_any(path, &left_out) {
            continue;
        }
        if recordable(path, earlier.size as u64) {
            diff.entries.push(Entry {
                relative_path: (*path).to_owned(),
                kind: EntryKind::Deleted,
                before_digest: Some(earlier.digest.clone()),
                after_digest: None,
            });
        } else {
            diff.excluded.push(excluded(
                path,
                if files::is_editable_text(path) {
                    ExcludedReason::TooLarge
                } else {
                    ExcludedReason::NotText
                },
            ));
        }
    }
    let swapped = file_folder_swaps(&diff.entries);
    if !swapped.is_empty() {
        diff.entries
            .retain(|entry| !swapped.contains(entry.relative_path.as_str()));
        diff.excluded.extend(
            swapped
                .iter()
                .map(|path| excluded(path, ExcludedReason::FileFolderSwap)),
        );
    }
    diff.entries
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    diff.excluded
        .sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    diff.too_large =
        diff.entries.len() > PROPOSAL_ENTRY_LIMIT || after_text_bytes > PROPOSAL_TEXT_LIMIT;
    let targets: HashSet<&str> = diff
        .entries
        .iter()
        .filter(|entry| entry.kind != EntryKind::Added)
        .map(|entry| entry.relative_path.as_str())
        .collect();
    diff.inventory = snapshot
        .files
        .iter()
        .filter(|entry| targets.contains(entry.relative_path.as_str()))
        .cloned()
        .collect();
    Ok(diff)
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
/// (see the module documentation): compares the folder with `snapshot` and, when the turn changed
/// a file, publishes the turn change and the run's excluded files in one transaction, then the
/// notices. Returns the turn change's identity; `None` when nothing changed or the change was too
/// large to record (the run then says so).
///
/// Errors: the comparison's, and storage.
pub(super) fn record(
    core: &CoreState,
    run_id: &str,
    root: &SpecificationRoot,
    snapshot: &Snapshot,
) -> Result<Option<String>, WorkbenchError> {
    let diff = compare(root, snapshot, core.objects())?;
    if diff.entries.is_empty() && diff.excluded.is_empty() {
        return Ok(None);
    }
    let state = core.writer()?;
    let transaction = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let mut run = persistence::load(&transaction, run_id)?
        .ok_or_else(|| super::unavailable("The in-place turn has no admitted provider run."))?;
    let output_id: String = transaction.query_row(
        "SELECT json_extract(manifest,'$.proposal_id') FROM agent_captures WHERE run_id=?1",
        [run_id],
        |row| row.get(0),
    )?;
    let mut recorded = None;
    if diff.too_large {
        run.error = Some(format!(
            "The agent’s {} changed files are too large to record, so they cannot be undone here; use Version history.",
            diff.entries.len()
        ));
    } else if !diff.entries.is_empty() {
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
            },
        )?;
        recorded = Some(summary.proposal_id);
    }
    run.excluded_files.extend(diff.excluded);
    persistence::save(&transaction, &run)?;
    transaction.commit()?;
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
pub(super) fn record_or_flag(
    core: &CoreState,
    run_id: &str,
    root: &SpecificationRoot,
    snapshot: &Snapshot,
) {
    let Err(error) = record(core, run_id, root, snapshot) else {
        return;
    };
    crate::diagnostics_log::warning(
        "agent.in_place",
        format_args!("the change of an in-place turn was not recorded ({}).", error.code()),
    );
    if let Err(error) = flag_unrecorded(core, run_id) {
        crate::diagnostics_log::warning(
            "agent.in_place",
            format_args!("the unrecorded turn was not flagged on its run ({}).", error.code()),
        );
    }
}

fn flag_unrecorded(core: &CoreState, run_id: &str) -> Result<(), WorkbenchError> {
    let state = core.writer()?;
    let mut run = persistence::load(&state.store.connection, run_id)?
        .ok_or_else(|| super::unavailable("The in-place turn has no admitted provider run."))?;
    run.error = Some(UNRECORDED.to_owned());
    persistence::save(&state.store.connection, &run)?;
    persistence::publish_run(&state, run_id)
}

const UNRECORDED: &str = "The agent’s changes could not be recorded, so they cannot be undone here; use Version history.";

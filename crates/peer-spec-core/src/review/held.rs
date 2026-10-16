//! Which agent changes wait for review even when auto-accept is on (SPEC-020 D9, Q2).
//!
//! Auto-accept applies a change without asking; a few kinds of change are too consequential for
//! that. They stay `Pending` for a person to accept. Auto-accept records the reason with the
//! proposal when it holds one ([`record`]), and the card reads that record
//! ([`super::ProposalPresentation::held`]): only a change that auto-accept actually held says so,
//! never one whose run did not choose auto-accept or whose reconciliation withdrew it.
use super::{
    persistence,
    types::{EntryKind, LineChanges, Proposal, line_count},
};
use crate::{WorkbenchError, source_diff, storage::ObjectStore};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// A document is "largely changed" when this share of its lines (one in `LARGE_CHANGE_DIVISOR`)
/// was removed from the before text or added to the after text, and at least
/// [`LARGE_CHANGE_MINIMUM_LINES`] lines were.
const LARGE_CHANGE_DIVISOR: u64 = 4;
/// The fewest changed lines that make a change large, so editing a small file is not held.
const LARGE_CHANGE_MINIMUM_LINES: u64 = 10;

/// Why a change is held for review although auto-accept is on. The first rule that applies wins,
/// in the order of the variants. Stored by its serialized name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum HeldReason {
    /// A file is deleted or renamed.
    DeletesFile,
    /// A design document is touched: `design.md`, or a file under the specification's `design/`
    /// folder.
    DesignDocument,
    /// At least a quarter of a document's lines, and at least ten lines, changed, or the
    /// comparison is too large to tell.
    LargeChange,
}

/// One file of a change as the held rule reads it. `before` and `after` name a modified file's
/// two texts for the rule's reader; they are absent for an added or deleted file.
struct ChangedFile<'a> {
    pub relative_path: &'a str,
    pub kind: EntryKind,
    pub before: Option<&'a str>,
    pub after: Option<&'a str>,
}

/// Whether `relative_path` names a design document of a specification.
fn is_design_document(relative_path: &str) -> bool {
    let path = relative_path.to_ascii_lowercase();
    path == "design.md" || path.starts_with("design/")
}

/// Whether a quarter of the lines of a modified document, and at least
/// [`LARGE_CHANGE_MINIMUM_LINES`], changed. A comparison the core cannot
/// compute (a file beyond the diff limit) cannot show the change is small, so it counts as large.
fn changes_large_share(before: &str, after: &str) -> bool {
    let Some(rows) = source_diff::proposal_diff(before, after).rows else {
        return true;
    };
    let changes = LineChanges::of_rows(&rows);
    let share = |changed: u64, lines: u64| {
        changed >= LARGE_CHANGE_MINIMUM_LINES && changed * LARGE_CHANGE_DIVISOR >= lines
    };
    share(changes.removed, line_count(before)) || share(changes.added, line_count(after))
}

/// The reason a change of `files` is held for review, or `None` when auto-accept may apply it.
/// The rules that need no text come first; only then are modified files' texts read through
/// `read`, one file at a time, until one is largely changed.
fn held_reason(
    files: &[ChangedFile<'_>],
    mut read: impl FnMut(&str) -> Result<String, WorkbenchError>,
) -> Result<Option<HeldReason>, WorkbenchError> {
    if files.iter().any(|file| file.kind == EntryKind::Deleted) {
        return Ok(Some(HeldReason::DeletesFile));
    }
    if files
        .iter()
        .any(|file| is_design_document(file.relative_path))
    {
        return Ok(Some(HeldReason::DesignDocument));
    }
    for file in files {
        if let (EntryKind::Modified, Some(before), Some(after)) =
            (file.kind, file.before, file.after)
            && changes_large_share(&read(before)?, &read(after)?)
        {
            return Ok(Some(HeldReason::LargeChange));
        }
    }
    Ok(None)
}

/// The reason the stored `proposal` is held, reading the retained text of its modified files only
/// as far as the rule needs.
pub(super) fn for_proposal(
    objects: &ObjectStore,
    proposal: &Proposal,
) -> Result<Option<HeldReason>, WorkbenchError> {
    let files: Vec<ChangedFile<'_>> = proposal
        .entries
        .iter()
        .map(|entry| ChangedFile {
            relative_path: &entry.relative_path,
            kind: entry.kind,
            before: entry.before_digest.as_deref(),
            after: entry.after_digest.as_deref(),
        })
        .collect();
    held_reason(&files, |digest| {
        String::from_utf8(persistence::object(objects.directory(), digest)?).map_err(|_| {
            WorkbenchError::RecoveryRequired("Retained proposal source is not UTF-8.".into())
        })
    })
}

/// Schema 32 → 33 (SPEC-020 D9): the proposals auto-accept held for review, with the reason. A
/// new table only; a schema 32 build refuses the upgraded store as newer.
pub(crate) fn upgrade_to_33(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE held_proposals (
            proposal_id TEXT PRIMARY KEY REFERENCES proposals(id),
            reason TEXT NOT NULL CHECK(reason IN ('DeletesFile','DesignDocument','LargeChange'))
         );",
    )?;
    Ok(())
}

/// Records that auto-accept held `proposal_id` for review. Written once, at the auto-accept point.
pub(super) fn record(
    connection: &Connection,
    proposal_id: &str,
    reason: HeldReason,
) -> Result<(), WorkbenchError> {
    let serde_json::Value::String(stored) = serde_json::to_value(reason)? else {
        return Err(WorkbenchError::RecoveryRequired(
            "A held reason is stored by its name.".into(),
        ));
    };
    connection.execute(
        "INSERT INTO held_proposals(proposal_id,reason) VALUES(?1,?2)",
        [proposal_id, stored.as_str()],
    )?;
    Ok(())
}

/// Why auto-accept held `proposal_id`, or `None` when it did not hold it (it applied the change,
/// or the run never chose auto-accept).
pub(super) fn recorded(
    connection: &Connection,
    proposal_id: &str,
) -> Result<Option<HeldReason>, WorkbenchError> {
    connection
        .query_row(
            "SELECT reason FROM held_proposals WHERE proposal_id=?1",
            [proposal_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .map(|reason| Ok(serde_json::from_value(serde_json::Value::String(reason))?))
        .transpose()
}

#[cfg(test)]
mod tests;

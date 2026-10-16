//! Which agent changes wait for review even when auto-accept is on (SPEC-020 D9, Q2).
//!
//! Auto-accept applies a change without asking; a few kinds of change are too consequential for
//! that. They stay `Pending` for a person to accept. Auto-accept records the reason with the
//! proposal when it holds one ([`record`]), and the card reads that record
//! ([`super::ProposalPresentation::held`]): only a change that auto-accept actually held says so,
//! never one whose run did not choose auto-accept or whose reconciliation withdrew it.
use super::{
    persistence,
    types::{EntryKind, Proposal},
};
use crate::{
    WorkbenchError,
    source_diff::{self, ProposalDiffRowKind},
    storage::ObjectStore,
};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;

/// A document is "largely changed" when this share of its lines (one in `LARGE_CHANGE_DIVISOR`)
/// was removed from the before text or added to the after text, and at least
/// [`LARGE_CHANGE_MINIMUM_LINES`] lines were.
const LARGE_CHANGE_DIVISOR: u64 = 4;
/// The fewest changed lines that make a change large, so editing a small file is not held.
const LARGE_CHANGE_MINIMUM_LINES: u64 = 10;

/// Why a change is held for review although auto-accept is on. The first rule that applies wins,
/// in the order of the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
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

impl HeldReason {
    /// The stored spelling, the variant's name.
    fn as_str(self) -> &'static str {
        match self {
            Self::DeletesFile => "DeletesFile",
            Self::DesignDocument => "DesignDocument",
            Self::LargeChange => "LargeChange",
        }
    }

    fn parse(stored: &str) -> Result<Self, WorkbenchError> {
        match stored {
            "DeletesFile" => Ok(Self::DeletesFile),
            "DesignDocument" => Ok(Self::DesignDocument),
            "LargeChange" => Ok(Self::LargeChange),
            other => Err(WorkbenchError::RecoveryRequired(format!(
                "A held change records an unknown reason: {other}."
            ))),
        }
    }
}

/// One file of a change as the held rule reads it.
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

/// The lines of `source`, a final line without a newline counted.
fn line_count(source: &str) -> u64 {
    source.split_inclusive('\n').count() as u64
}

/// Whether a quarter of the lines of a modified document, and at least
/// [`LARGE_CHANGE_MINIMUM_LINES`], changed. A comparison the core cannot
/// compute (a file beyond the diff limit) cannot show the change is small, so it counts as large.
fn changes_large_share(before: &str, after: &str) -> bool {
    let Some(rows) = source_diff::proposal_diff(before, after).rows else {
        return true;
    };
    let count = |kind| rows.iter().filter(|row| row.kind == kind).count() as u64;
    let (removed, added) = (
        count(ProposalDiffRowKind::Removed),
        count(ProposalDiffRowKind::Added),
    );
    let share = |changed: u64, lines: u64| {
        changed >= LARGE_CHANGE_MINIMUM_LINES && changed * LARGE_CHANGE_DIVISOR >= lines
    };
    share(removed, line_count(before)) || share(added, line_count(after))
}

/// The reason a change of `files` is held for review, or `None` when auto-accept may apply it.
fn held_reason(files: &[ChangedFile<'_>]) -> Option<HeldReason> {
    if files.iter().any(|file| file.kind == EntryKind::Deleted) {
        return Some(HeldReason::DeletesFile);
    }
    if files
        .iter()
        .any(|file| is_design_document(file.relative_path))
    {
        return Some(HeldReason::DesignDocument);
    }
    files
        .iter()
        .any(|file| match (file.kind, file.before, file.after) {
            (EntryKind::Modified, Some(before), Some(after)) => changes_large_share(before, after),
            _ => false,
        })
        .then_some(HeldReason::LargeChange)
}

/// The reason the stored `proposal` is held, reading the retained text of its modified files.
pub(super) fn for_proposal(
    objects: &ObjectStore,
    proposal: &Proposal,
) -> Result<Option<HeldReason>, WorkbenchError> {
    let text = |digest: Option<&str>| -> Result<Option<String>, WorkbenchError> {
        digest
            .map(|digest| {
                String::from_utf8(persistence::object(objects.directory(), digest)?).map_err(|_| {
                    WorkbenchError::RecoveryRequired(
                        "Retained proposal source is not UTF-8.".into(),
                    )
                })
            })
            .transpose()
    };
    let mut sources = Vec::with_capacity(proposal.entries.len());
    for entry in &proposal.entries {
        // Only a modified file's text is compared; added and deleted files are judged by kind.
        let (before, after) = match entry.kind {
            EntryKind::Modified => (
                text(entry.before_digest.as_deref())?,
                text(entry.after_digest.as_deref())?,
            ),
            EntryKind::Added | EntryKind::Deleted => (None, None),
        };
        sources.push((entry, before, after));
    }
    let files: Vec<ChangedFile<'_>> = sources
        .iter()
        .map(|(entry, before, after)| ChangedFile {
            relative_path: &entry.relative_path,
            kind: entry.kind,
            before: before.as_deref(),
            after: after.as_deref(),
        })
        .collect();
    Ok(held_reason(&files))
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
    connection.execute(
        "INSERT INTO held_proposals(proposal_id,reason) VALUES(?1,?2)",
        [proposal_id, reason.as_str()],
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
        .map(|reason| HeldReason::parse(&reason))
        .transpose()
}

#[cfg(test)]
mod tests;

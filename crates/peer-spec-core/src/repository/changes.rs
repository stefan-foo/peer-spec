//! The uncommitted changes of a checkout: which files differ from HEAD, and one file's changed
//! passages. Passive inspection only ([`GitAccess::Inspection`]): Git compares the files itself,
//! so line-ending and filter settings apply as they do for `git diff`; nothing is written.
use super::checkout::{RepositoryReader, inspect_repository};
use super::{non_git, project};
use crate::source_diff::{
    ProposalDiffLineEnding, ProposalDiffRow, ProposalDiffRowKind, proposal_diff,
};
use crate::{Cancellation, Workbench, WorkbenchError, files, storage};
use std::path::Path;

/// The most files one listing returns; `RepositoryChanges::total` still counts them all.
const LISTED_CHANGES: usize = 2_000;
/// The most lines one file's comparison returns.
const SHOWN_LINES: usize = 5_000;

/// How an uncommitted file differs from HEAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RepositoryChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    /// Not in Git yet; ignored files are never listed.
    Untracked,
    /// A merge or rebase left the file unresolved.
    Conflicted,
}

/// One uncommitted file, by its repository-relative, `/`-separated path. An untracked folder that
/// is a repository of its own is one entry whose path ends with `/`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryChange {
    pub path: String,
    /// Where a renamed file was in HEAD.
    pub previous_path: Option<String>,
    pub kind: RepositoryChangeKind,
}

/// The checkout's uncommitted files in path order, at most [`LISTED_CHANGES`] of `total`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryChanges {
    pub changes: Vec<RepositoryChange>,
    pub total: u32,
}

/// One changed passage with the unchanged lines around it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryChangeHunk {
    pub rows: Vec<ProposalDiffRow>,
}

/// One uncommitted file compared with HEAD.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepositoryChangeDiff {
    pub hunks: Vec<RepositoryChangeHunk>,
    /// Why there are no lines to show, or that only the first ones are shown.
    pub note: Option<String>,
}

impl RepositoryChangeDiff {
    fn unshown(note: &str) -> Self {
        Self {
            hunks: Vec::new(),
            note: Some(note.into()),
        }
    }
}

impl Workbench {
    /// The uncommitted files of the checkout that holds the project, wherever they are in it.
    /// `Unavailable` outside Git.
    pub fn repository_changes(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
    ) -> Result<RepositoryChanges, WorkbenchError> {
        self.inspect_project_checkout(project_id, cancellation, |reader| {
            let mut changes = reader.changes(cancellation)?;
            changes.sort_by(|left, right| left.path.cmp(&right.path));
            let total = u32::try_from(changes.len()).unwrap_or(u32::MAX);
            changes.truncate(LISTED_CHANGES);
            Ok(RepositoryChanges { changes, total })
        })
    }

    /// What changed in the uncommitted file `path` of the checkout that holds the project,
    /// compared with HEAD. `path` must be one Git reports as changed now, else `Conflict`; so it
    /// can never name a file outside the checkout.
    pub fn repository_change_diff(
        &self,
        project_id: &str,
        path: &str,
        cancellation: &Cancellation,
    ) -> Result<RepositoryChangeDiff, WorkbenchError> {
        self.inspect_project_checkout(project_id, cancellation, |reader| {
            let change = reader
                .changes(cancellation)?
                .into_iter()
                .find(|change| change.path == path)
                .ok_or_else(|| {
                    WorkbenchError::Conflict("This file has no uncommitted changes anymore.".into())
                })?;
            reader.change_diff(&change, cancellation)
        })
    }

    fn inspect_project_checkout<T>(
        &self,
        project_id: &str,
        cancellation: &Cancellation,
        read: impl FnOnce(&RepositoryReader<'_>) -> Result<T, WorkbenchError>,
    ) -> Result<T, WorkbenchError> {
        let row = project(&self.core.catalog(), project_id)?;
        let identity = storage::project_identity(&*self.core.reads()?, project_id)?;
        let path = Path::new(&row.path);
        files::open_root(path, Some(&identity))?;
        inspect_repository(self.core.directory(), path, cancellation, read)?.ok_or_else(non_git)
    }
}

impl RepositoryReader<'_> {
    /// Every uncommitted change, untracked files included, in Git's order.
    pub(super) fn changes(
        &self,
        cancellation: &Cancellation,
    ) -> Result<Vec<RepositoryChange>, WorkbenchError> {
        parse_status(&self.repository.run(
            &[
                "status".into(),
                "--porcelain=v1".into(),
                "-z".into(),
                "--untracked-files=all".into(),
            ],
            cancellation,
        )?)
    }

    fn change_diff(
        &self,
        change: &RepositoryChange,
        cancellation: &Cancellation,
    ) -> Result<RepositoryChangeDiff, WorkbenchError> {
        let committed = self
            .repository
            .optional_text(&["rev-parse", "--verify", "--quiet", "HEAD"], cancellation)?
            .is_some();
        if change.kind == RepositoryChangeKind::Untracked || !committed {
            return new_file(&self.root.join(&change.path));
        }
        let mut args = vec![
            "diff".to_owned(),
            "--no-color".into(),
            "--no-ext-diff".into(),
            "--no-textconv".into(),
            "--find-renames".into(),
            "--unified=3".into(),
            "HEAD".into(),
            "--".into(),
            literal(&change.path),
        ];
        args.extend(change.previous_path.as_deref().map(literal));
        match self.repository.run(&args, cancellation) {
            Ok(patch) => parse_patch(&patch),
            Err(WorkbenchError::Limit(_)) => Ok(RepositoryChangeDiff::unshown(TOO_LARGE)),
            Err(error) => Err(error),
        }
    }
}

const TOO_LARGE: &str = "This change is too large to show here.";
const NOT_TEXT: &str = "This file isn't text.";

/// A pathspec that names exactly `path`: never a pattern or a magic signature.
pub(super) fn literal(path: &str) -> String {
    format!(":(literal){path}")
}

/// A file HEAD does not have: every line is new.
fn new_file(path: &Path) -> Result<RepositoryChangeDiff, WorkbenchError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RepositoryChangeDiff::unshown(
                "This file is no longer there.",
            ));
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.is_dir() {
        return Ok(RepositoryChangeDiff::unshown(
            "This folder is a Git repository or worktree of its own.",
        ));
    }
    if !metadata.is_file() {
        return Ok(RepositoryChangeDiff::unshown(NOT_TEXT));
    }
    if metadata.len() > files::TEXT_LIMIT {
        return Ok(RepositoryChangeDiff::unshown(TOO_LARGE));
    }
    let bytes = std::fs::read(path)?;
    let Some(text) = files::review_text(&bytes) else {
        return Ok(RepositoryChangeDiff::unshown(NOT_TEXT));
    };
    let hunks = proposal_diff("", text)
        .hunks
        .unwrap_or_default()
        .into_iter()
        .map(|hunk| RepositoryChangeHunk { rows: hunk.rows })
        .collect::<Vec<_>>();
    if hunks.is_empty() {
        return Ok(RepositoryChangeDiff::unshown("This file is empty."));
    }
    Ok(bounded(hunks))
}

/// Keeps the first [`SHOWN_LINES`] lines and says so when there were more.
fn bounded(mut hunks: Vec<RepositoryChangeHunk>) -> RepositoryChangeDiff {
    let mut room = SHOWN_LINES;
    let mut cut = false;
    hunks.retain_mut(|hunk| {
        cut |= hunk.rows.len() > room;
        hunk.rows.truncate(room);
        room -= hunk.rows.len();
        !hunk.rows.is_empty()
    });
    RepositoryChangeDiff {
        hunks,
        note: cut.then(|| "Only the first 5,000 lines are shown.".into()),
    }
}

/// Reads `git status --porcelain=v1 -z`: each entry is `XY path`, and a rename or copy is
/// followed by its source path. A path that is not UTF-8 is kept lossily.
fn parse_status(status: &[u8]) -> Result<Vec<RepositoryChange>, WorkbenchError> {
    let invalid =
        || WorkbenchError::InvalidEncoding("Git returned an invalid status entry.".into());
    let mut fields = status
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    let mut changes = Vec::new();
    while let Some(entry) = fields.next() {
        if entry.len() < 4 || entry[2] != b' ' {
            return Err(invalid());
        }
        let code = [entry[0], entry[1]];
        let moved = code.iter().any(|byte| matches!(byte, b'R' | b'C'));
        let previous_path = if moved {
            let source = fields.next().ok_or_else(invalid)?;
            Some(String::from_utf8_lossy(source).into_owned())
        } else {
            None
        };
        changes.push(RepositoryChange {
            path: String::from_utf8_lossy(&entry[3..]).into_owned(),
            previous_path,
            kind: change_kind(code),
        });
    }
    Ok(changes)
}

/// The kind of a status code: the index letter, then the working tree letter.
fn change_kind(code: [u8; 2]) -> RepositoryChangeKind {
    match code {
        [b'?', _] => RepositoryChangeKind::Untracked,
        [b'U', _] | [_, b'U'] | [b'A', b'A'] | [b'D', b'D'] => RepositoryChangeKind::Conflicted,
        [_, b'D'] | [b'D', _] => RepositoryChangeKind::Deleted,
        [b'R', _] | [_, b'R'] => RepositoryChangeKind::Renamed,
        [b'A' | b'C', _] | [_, b'A' | b'C'] => RepositoryChangeKind::Added,
        _ => RepositoryChangeKind::Modified,
    }
}

/// Reads the hunks of a one-file `git diff`. A hunk's header says how many lines each side has,
/// so a changed line that looks like a header is still read as a line.
fn parse_patch(patch: &[u8]) -> Result<RepositoryChangeDiff, WorkbenchError> {
    let mut hunks: Vec<RepositoryChangeHunk> = Vec::new();
    let mut binary = false;
    // The next line number and the lines left on each side of the hunk being read.
    let (mut before, mut after) = ((0u64, 0u64), (0u64, 0u64));
    for line in patch.split(|byte| *byte == b'\n') {
        if before.1 == 0 && after.1 == 0 {
            if line.starts_with(b"\\") {
                // "\ No newline at end of file" describes the line before it.
                if let Some(row) = hunks.last_mut().and_then(|hunk| hunk.rows.last_mut()) {
                    row.line_ending = ProposalDiffLineEnding::None;
                }
            } else if line.starts_with(b"@@ ") {
                (before, after) = hunk_header(line).ok_or_else(invalid_patch)?;
                hunks.push(RepositoryChangeHunk { rows: Vec::new() });
            } else if line.starts_with(b"Binary files ") {
                binary = true;
            }
            continue;
        }
        let rows = &mut hunks.last_mut().ok_or_else(invalid_patch)?.rows;
        let (kind, source) = match line.split_first() {
            Some((b' ', source)) => (ProposalDiffRowKind::Context, source),
            Some((b'-', source)) => (ProposalDiffRowKind::Removed, source),
            Some((b'+', source)) => (ProposalDiffRowKind::Added, source),
            Some((b'\\', _)) => {
                if let Some(row) = rows.last_mut() {
                    row.line_ending = ProposalDiffLineEnding::None;
                }
                continue;
            }
            // `diff.suppressBlankEmpty` drops the sign of an empty unchanged line.
            None => (ProposalDiffRowKind::Context, line),
            Some(_) => return Err(invalid_patch()),
        };
        let take = |side: &mut (u64, u64), present: bool| -> Result<_, WorkbenchError> {
            if !present {
                return Ok(None);
            }
            side.1 = side.1.checked_sub(1).ok_or_else(invalid_patch)?;
            side.0 += 1;
            Ok(Some(side.0 - 1))
        };
        let before_line_number = take(&mut before, kind != ProposalDiffRowKind::Added)?;
        let after_line_number = take(&mut after, kind != ProposalDiffRowKind::Removed)?;
        let (source, line_ending) = match source.strip_suffix(b"\r") {
            Some(source) => (source, ProposalDiffLineEnding::Crlf),
            None => (source, ProposalDiffLineEnding::Lf),
        };
        rows.push(ProposalDiffRow {
            kind,
            before_line_number,
            after_line_number,
            source: String::from_utf8_lossy(source).into_owned(),
            line_ending,
        });
    }
    if hunks.is_empty() {
        return Ok(RepositoryChangeDiff::unshown(if binary {
            NOT_TEXT
        } else {
            "The lines are the same; only the file's name or permissions changed."
        }));
    }
    Ok(bounded(hunks))
}

fn invalid_patch() -> WorkbenchError {
    WorkbenchError::InvalidEncoding("Git returned an invalid comparison.".into())
}

/// `@@ -first[,count] +first[,count] @@` as each side's first line number and line count.
fn hunk_header(line: &[u8]) -> Option<((u64, u64), (u64, u64))> {
    let text = std::str::from_utf8(
        line.strip_prefix(b"@@ ")?
            .split(|byte| *byte == b'@')
            .next()?,
    )
    .ok()?;
    let side = |field: &str, sign: char| {
        let numbers = field.strip_prefix(sign)?;
        let (first, count) = numbers.split_once(',').unwrap_or((numbers, "1"));
        Some((first.parse().ok()?, count.parse().ok()?))
    };
    let mut fields = text.split_whitespace();
    Some((side(fields.next()?, '-')?, side(fields.next()?, '+')?))
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;

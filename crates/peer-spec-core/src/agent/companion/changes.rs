//! The files a turn of the main agent changed, as a reading receives them: the companion reads the
//! person's files, which a suggested change has not reached yet.
use crate::review::{self, EntryKind};
use crate::{CoreState, WorkbenchError, files, source_diff};
use rusqlite::OptionalExtension;
use std::fmt::Write;

/// The most text of all differences together. A file beyond it is named without its difference.
const LIMIT: usize = 60_000;

/// What run `run_id` changed, file by file as unified differences, or `None` for a turn without a
/// recorded change.
pub(in crate::agent) fn of_run(
    core: &CoreState,
    run_id: &str,
) -> Result<Option<String>, WorkbenchError> {
    let entries = {
        let reads = core.reads()?;
        let proposal: Option<String> = reads
            .query_row(
                "SELECT id FROM proposals WHERE run_id=?1 ORDER BY ordinal DESC LIMIT 1",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(proposal) = proposal else {
            return Ok(None);
        };
        review::proposal_record(&reads, &proposal)?.1
    };
    let mut text = String::new();
    for entry in entries {
        let kind = match entry.kind {
            EntryKind::Added => "added",
            EntryKind::Deleted => "deleted",
            EntryKind::Modified => "modified",
        };
        let source = |digest: Option<&str>| {
            digest
                .map(|digest| review::read_object(core.directory(), digest))
                .transpose()
                .map(Option::unwrap_or_default)
        };
        let before = source(entry.before_digest.as_deref())?;
        let after = source(entry.after_digest.as_deref())?;
        let difference = files::review_text(&before)
            .zip(files::review_text(&after))
            .and_then(|(before, after)| {
                source_diff::unified(before, after, LIMIT.saturating_sub(text.len()))
            });
        // Writing to a string cannot fail.
        let _ = match difference {
            Some(difference) => writeln!(text, "{} ({kind})\n{difference}", entry.relative_path),
            None => writeln!(
                text,
                "{} ({kind}; its difference is too large or not text)\n",
                entry.relative_path
            ),
        };
    }
    Ok(Some(text))
}

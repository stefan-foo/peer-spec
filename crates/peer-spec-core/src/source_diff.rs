//! Bounded source comparisons shared by core state reconciliation and native presentation.
use similar::{Algorithm, ChangeTag, TextDiff};
use std::fmt::Write;
use std::time::{Duration, Instant};

/// Maximum UTF-8 bytes per side, matching the editable document boundary.
pub const MAX_PROPOSAL_DIFF_BYTES: usize = crate::files::TEXT_LIMIT as usize;
const PROPOSAL_DIFF_BUDGET: Duration = Duration::from_millis(250);

/// Semantic state of one line emitted by a proposal comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalDiffRowKind {
    Context,
    Removed,
    Added,
}

/// Exact terminator retained separately from a proposal row's source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProposalDiffLineEnding {
    Lf,
    Crlf,
    None,
}

/// One exact source line with its position on each applicable side of the comparison.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProposalDiffRow {
    pub kind: ProposalDiffRowKind,
    pub before_line_number: Option<u64>,
    pub after_line_number: Option<u64>,
    pub source: String,
    pub line_ending: ProposalDiffLineEnding,
}

/// A contiguous changed passage with nearby context; omitted source stays available in the
/// complete rows. `id` is the index of its first row in the complete rows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ProposalDiffHunk {
    pub id: u64,
    pub rows: Vec<ProposalDiffRow>,
}

/// Context rows kept before and after every change in a hunk.
pub const HUNK_CONTEXT_ROWS: usize = 3;

/// A bounded proposal comparison or an explicit reason exact source views must be used.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ProposalDiffOutput {
    pub rows: Option<Vec<ProposalDiffRow>>,
    /// The changed passages of `rows` with three rows of context, merged where they overlap.
    pub hunks: Option<Vec<ProposalDiffHunk>>,
    pub diagnostic: Option<String>,
}

/// Computes a byte-sensitive line comparison without granting source-write authority.
/// The matching deadline may produce broader replacement blocks, never partial source.
/// Tokenization and row materialization remain bounded by the document byte limit.
pub fn proposal_diff(before: &str, after: &str) -> ProposalDiffOutput {
    proposal_diff_with_deadline(before, after, Instant::now() + PROPOSAL_DIFF_BUDGET)
}

/// The changed passages of [`proposal_diff`] as unified difference text, at most `limit` bytes of
/// sources and of text. Refuses the entire comparison instead of dropping changes from it.
pub(crate) fn unified(before: &str, after: &str, limit: usize) -> Option<String> {
    if before.len() + after.len() > limit
        || before.lines().chain(after.lines()).take(10_001).count() > 10_000
    {
        return None;
    }
    let mut text = String::new();
    for hunk in proposal_diff(before, after).hunks? {
        let old = hunk
            .rows
            .iter()
            .find_map(|row| row.before_line_number)
            .unwrap_or(0);
        let new = hunk
            .rows
            .iter()
            .find_map(|row| row.after_line_number)
            .unwrap_or(0);
        writeln!(text, "@@ -{old} +{new} @@").ok()?;
        for row in hunk.rows {
            text.push(match row.kind {
                ProposalDiffRowKind::Added => '+',
                ProposalDiffRowKind::Removed => '-',
                ProposalDiffRowKind::Context => ' ',
            });
            text.push_str(&row.source);
            match row.line_ending {
                ProposalDiffLineEnding::Lf => text.push('\n'),
                ProposalDiffLineEnding::Crlf => text.push_str("\r\n"),
                ProposalDiffLineEnding::None => text.push_str("\n\\ No newline at end of file\n"),
            }
        }
        if text.len() > limit {
            return None;
        }
    }
    Some(text)
}

fn proposal_diff_with_deadline(before: &str, after: &str, deadline: Instant) -> ProposalDiffOutput {
    if before.len() > MAX_PROPOSAL_DIFF_BYTES || after.len() > MAX_PROPOSAL_DIFF_BYTES {
        return refused(
            "A file exceeds the 2 MiB (2,097,152 UTF-8 bytes) document limit. Review the exact Before and After source instead.",
        );
    }

    let rows: Vec<ProposalDiffRow> = line_diff_with_deadline(before, after, deadline)
        .iter_all_changes()
        .map(|change| {
            let (source, line_ending) = split_line(change.value());
            let kind = match change.tag() {
                ChangeTag::Equal => ProposalDiffRowKind::Context,
                ChangeTag::Delete => ProposalDiffRowKind::Removed,
                ChangeTag::Insert => ProposalDiffRowKind::Added,
            };
            ProposalDiffRow {
                kind,
                before_line_number: change.old_index().map(|index| index as u64 + 1),
                after_line_number: change.new_index().map(|index| index as u64 + 1),
                source: source.to_owned(),
                line_ending,
            }
        })
        .collect();
    ProposalDiffOutput {
        hunks: Some(hunks(&rows)),
        rows: Some(rows),
        diagnostic: None,
    }
}

/// Groups the changed rows of a complete comparison into hunks: every added or removed row
/// with [`HUNK_CONTEXT_ROWS`] context rows on each side, overlapping or touching windows merged,
/// so every edit appears exactly once and no context row twice. Unchanged content yields none.
pub fn hunks(rows: &[ProposalDiffRow]) -> Vec<ProposalDiffHunk> {
    let mut windows: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.kind == ProposalDiffRowKind::Context {
            continue;
        }
        let window = index.saturating_sub(HUNK_CONTEXT_ROWS)
            ..(index + HUNK_CONTEXT_ROWS + 1).min(rows.len());
        match windows.last_mut() {
            Some(last) if window.start <= last.end => last.end = last.end.max(window.end),
            _ => windows.push(window),
        }
    }
    windows
        .into_iter()
        .map(|window| ProposalDiffHunk {
            id: window.start as u64,
            rows: rows[window].to_vec(),
        })
        .collect()
}

/// Uses the same line algorithm for bounded correspondence checks with a caller-owned deadline.
pub(crate) fn line_diff_with_deadline<'old, 'new>(
    old: &'old str,
    new: &'new str,
    deadline: Instant,
) -> TextDiff<'old, 'new, str> {
    TextDiff::configure()
        .algorithm(Algorithm::Patience)
        .deadline(deadline)
        .diff_lines(old, new)
}

fn split_line(line: &str) -> (&str, ProposalDiffLineEnding) {
    if let Some(source) = line.strip_suffix("\r\n") {
        (source, ProposalDiffLineEnding::Crlf)
    } else if let Some(source) = line.strip_suffix('\n') {
        (source, ProposalDiffLineEnding::Lf)
    } else {
        (line, ProposalDiffLineEnding::None)
    }
}

fn refused(diagnostic: &str) -> ProposalDiffOutput {
    ProposalDiffOutput {
        rows: None,
        hunks: None,
        diagnostic: Some(diagnostic.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposal_rows_reconstruct_exact_unicode_and_line_endings() {
        let before = "alpha\r\nCafe\u{301}\nfinal";
        let after = "alpha\nCafé\r\nfinal\n";
        let output = proposal_diff(before, after);
        let rows = output.rows.expect("bounded diff");

        assert_eq!(reconstruct(&rows, true), before.as_bytes());
        assert_eq!(reconstruct(&rows, false), after.as_bytes());
        assert!(
            rows.iter()
                .any(|row| row.line_ending == ProposalDiffLineEnding::Crlf)
        );
        assert!(
            rows.iter()
                .any(|row| row.line_ending == ProposalDiffLineEnding::None)
        );
    }

    #[test]
    fn large_proposal_preserves_separated_edits_and_line_numbers() {
        let before = (1..=6_000)
            .map(|i| format!("line {i}\n"))
            .collect::<String>();
        let after = before
            .replace("line 30\n", "revised 30\n")
            .replace("line 5500\n", "revised 5500\n");
        let rows = proposal_diff(&before, &after).rows.expect("large diff");
        assert_eq!(reconstruct(&rows, true), before.as_bytes());
        assert_eq!(reconstruct(&rows, false), after.as_bytes());
        let changes = rows
            .iter()
            .filter(|row| row.kind != ProposalDiffRowKind::Context)
            .collect::<Vec<_>>();
        assert_eq!(changes.len(), 4);
        assert_eq!(changes[0].before_line_number, Some(30));
        assert_eq!(changes[1].after_line_number, Some(30));
        assert_eq!(changes[2].before_line_number, Some(5_500));
        assert_eq!(changes[3].after_line_number, Some(5_500));
    }

    #[test]
    fn hunks_start_near_changes_keep_every_edit_and_never_repeat_context() {
        let before = (1..=6_000)
            .map(|i| format!("line {i}\n"))
            .collect::<String>();
        let after = before
            .replace("line 30\n", "revised 30\n")
            .replace("line 5500\n", "revised 5500\n");
        let output = proposal_diff(&before, &after);
        let rows = output.rows.expect("large diff");
        let hunks = output.hunks.expect("hunks of a complete diff");
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].rows[0].before_line_number, Some(27));
        assert_eq!(hunks[1].rows[0].before_line_number, Some(5_497));
        let changed: Vec<_> = hunks
            .iter()
            .flat_map(|hunk| &hunk.rows)
            .filter(|row| row.kind != ProposalDiffRowKind::Context)
            .collect();
        let expected: Vec<_> = rows
            .iter()
            .filter(|row| row.kind != ProposalDiffRowKind::Context)
            .collect();
        assert_eq!(changed, expected);
        let lines: Vec<_> = hunks
            .iter()
            .flat_map(|hunk| &hunk.rows)
            .filter_map(|row| row.before_line_number)
            .collect();
        let distinct: std::collections::HashSet<_> = lines.iter().collect();
        assert_eq!(distinct.len(), lines.len());
        assert_eq!(hunks[0].id, 26);
    }

    #[test]
    fn hunks_merge_overlapping_windows_and_ignore_unchanged_content() {
        let context = |number: u64| ProposalDiffRow {
            kind: ProposalDiffRowKind::Context,
            before_line_number: Some(number),
            after_line_number: Some(number),
            source: format!("line {number}"),
            line_ending: ProposalDiffLineEnding::Lf,
        };
        assert!(hunks(&(1..=20).map(context).collect::<Vec<_>>()).is_empty());
        assert!(hunks(&[]).is_empty());
        let mut rows: Vec<_> = (1..=20).map(context).collect();
        rows[4].kind = ProposalDiffRowKind::Removed;
        rows[10].kind = ProposalDiffRowKind::Added;
        // Windows 1..8 and 7..14 overlap by one row, so they merge into one hunk.
        let merged = hunks(&rows);
        assert_eq!(merged.len(), 1);
        assert_eq!((merged[0].id, merged[0].rows.len()), (1, 13));
        rows[10].kind = ProposalDiffRowKind::Context;
        rows[15].kind = ProposalDiffRowKind::Added;
        // Windows 1..8 and 12..19 do not touch.
        assert_eq!(hunks(&rows).len(), 2);
    }

    #[test]
    fn large_unchanged_inserted_deleted_and_rewritten_sources_remain_complete() {
        let before = "repeated\r\n".repeat(3_000);
        let rewritten = "replacement\n".repeat(3_000) + "final without newline";
        for (old, new) in [
            (before.as_str(), before.as_str()),
            ("", before.as_str()),
            (before.as_str(), ""),
            (before.as_str(), rewritten.as_str()),
        ] {
            let rows = proposal_diff(old, new).rows.expect("complete diff");
            assert_eq!(reconstruct(&rows, true), old.as_bytes());
            assert_eq!(reconstruct(&rows, false), new.as_bytes());
            if old == new {
                assert!(
                    rows.iter()
                        .all(|row| row.kind == ProposalDiffRowKind::Context)
                );
            }
        }
    }

    #[test]
    fn proposal_diff_supports_the_full_document_byte_limit() {
        let before = "é".repeat(MAX_PROPOSAL_DIFF_BYTES / 2);
        let after = format!("{}ab", &before[..before.len() - 2]);
        let rows = proposal_diff(&before, &after).rows.expect("2 MiB diff");
        assert_eq!(reconstruct(&rows, true), before.as_bytes());
        assert_eq!(reconstruct(&rows, false), after.as_bytes());

        let oversized = before + "x";
        for (old, new) in [(oversized.as_str(), ""), ("", oversized.as_str())] {
            let output = proposal_diff(old, new);
            assert!(output.rows.is_none());
            assert!(output.diagnostic.unwrap().contains("2,097,152 UTF-8 bytes"));
        }
    }

    #[test]
    fn expired_matching_deadline_preserves_every_source_byte() {
        let before = "a\r\nb\nCafe\u{301}\n".repeat(3_000) + "old tail";
        let after = "b\na\r\nCafé\n".repeat(3_000) + "new tail\n";
        let output =
            proposal_diff_with_deadline(&before, &after, Instant::now() - Duration::from_secs(1));
        assert!(output.diagnostic.is_none());
        let rows = output.rows.expect("complete diff after deadline");
        assert_eq!(reconstruct(&rows, true), before.as_bytes());
        assert_eq!(reconstruct(&rows, false), after.as_bytes());
    }

    fn reconstruct(rows: &[ProposalDiffRow], before: bool) -> Vec<u8> {
        let mut source = Vec::new();
        for row in rows {
            let included = if before {
                row.kind != ProposalDiffRowKind::Added
            } else {
                row.kind != ProposalDiffRowKind::Removed
            };
            if !included {
                continue;
            }
            source.extend_from_slice(row.source.as_bytes());
            source.extend_from_slice(match row.line_ending {
                ProposalDiffLineEnding::Lf => b"\n",
                ProposalDiffLineEnding::Crlf => b"\r\n",
                ProposalDiffLineEnding::None => b"",
            });
        }
        source
    }
}

//! Bounded source comparisons shared by core state reconciliation and native presentation.
use similar::{Algorithm, ChangeTag, TextDiff, TextDiffConfig};
use std::time::Instant;

/// Maximum source lines on either side of a proposal comparison.
pub const MAX_PROPOSAL_DIFF_LINES: usize = 2_000;
/// Maximum UTF-8 bytes on either side of a proposal comparison.
pub const MAX_PROPOSAL_DIFF_BYTES: usize = 1_000_000;
const MAX_PROPOSAL_DIFF_COMPARISONS: usize = 1_000_000;

/// Semantic state of one line emitted by a proposal comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalDiffRowKind {
    Context,
    Removed,
    Added,
}

/// Exact terminator retained separately from a proposal row's source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalDiffLineEnding {
    Lf,
    Crlf,
    None,
}

/// One exact source line with its position on each applicable side of the comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalDiffRow {
    pub kind: ProposalDiffRowKind,
    pub before_line_number: Option<u64>,
    pub after_line_number: Option<u64>,
    pub source: String,
    pub line_ending: ProposalDiffLineEnding,
}

/// A bounded proposal comparison or an explicit reason exact source views must be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalDiffOutput {
    pub rows: Option<Vec<ProposalDiffRow>>,
    pub diagnostic: Option<String>,
}

/// Computes a byte-sensitive line comparison without granting source-write authority.
pub fn proposal_diff(before: &str, after: &str) -> ProposalDiffOutput {
    if before.len() > MAX_PROPOSAL_DIFF_BYTES || after.len() > MAX_PROPOSAL_DIFF_BYTES {
        return refused(
            "This change exceeds the 1 MB diff limit. Review the exact Before and After source instead.",
        );
    }

    let before_lines = line_count(before);
    let after_lines = line_count(after);
    if before_lines > MAX_PROPOSAL_DIFF_LINES || after_lines > MAX_PROPOSAL_DIFF_LINES {
        return refused(
            "This change exceeds the 2,000-line diff limit. Review the exact Before and After source instead.",
        );
    }
    if before_lines.saturating_mul(after_lines) > MAX_PROPOSAL_DIFF_COMPARISONS {
        return refused(
            "This comparison exceeds the diff work limit. Review the exact Before and After source instead.",
        );
    }

    let rows = configured_line_diff(before, after)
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
        rows: Some(rows),
        diagnostic: None,
    }
}

/// Uses the same line algorithm for bounded correspondence checks with a caller-owned deadline.
pub(crate) fn line_diff_with_deadline<'old, 'new>(
    old: &'old str,
    new: &'new str,
    deadline: Instant,
) -> TextDiff<'old, 'new, str> {
    let mut configuration = line_diff_configuration();
    configuration.deadline(deadline);
    configuration.diff_lines(old, new)
}

fn configured_line_diff<'old, 'new>(old: &'old str, new: &'new str) -> TextDiff<'old, 'new, str> {
    line_diff_configuration().diff_lines(old, new)
}

fn line_diff_configuration() -> TextDiffConfig {
    let mut configuration = TextDiff::configure();
    configuration.algorithm(Algorithm::Patience);
    configuration
}

fn line_count(source: &str) -> usize {
    if source.is_empty() {
        0
    } else {
        source.split_inclusive('\n').count()
    }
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
    fn proposal_diff_retains_limits_before_library_work() {
        let oversized = "line\n".repeat(MAX_PROPOSAL_DIFF_LINES + 1);
        let output = proposal_diff(&oversized, "");
        assert!(output.rows.is_none());
        assert!(output.diagnostic.unwrap().contains("2,000-line"));

        let costly = "line\n".repeat(1_001);
        let output = proposal_diff(&costly, &costly);
        assert!(output.rows.is_none());
        assert!(output.diagnostic.unwrap().contains("work limit"));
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

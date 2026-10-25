//! Exact-text recovery and bounded revision mapping. Diff alignments are only
//! candidates: repeated source requires a unique unchanged surrounding span.
use super::{SourceAnchor, UnattachedReason, Utf8Range, complete_mermaid_range, context_matches};
use crate::source_diff;
use similar::DiffOp;
use std::time::{Duration, Instant};

const MAX_CANDIDATES: usize = 128;
const MAX_DIFF_LINES: usize = 100_000;
const DIFF_BUDGET: Duration = Duration::from_millis(50);

/// Relocates `anchor` in a changed revision. Element anchors use their landmarks when the
/// quote steps fail (`element`); passages and diagrams whose quote is gone use Markdown block
/// correspondence (`edited`).
pub(super) fn locate(
    anchor: &SourceAnchor,
    original: Option<&[u8]>,
    current: &str,
) -> Result<Utf8Range, UnattachedReason> {
    if let Some(landmarks) = &anchor.element {
        return super::element::locate(anchor, landmarks, original, current);
    }
    let candidates = occurrences(current, &anchor.selected_source, MAX_CANDIDATES + 1);
    if candidates.is_empty() {
        return super::edited::locate(anchor, original, current);
    }
    locate_among(anchor, original, current, &candidates)
}

/// The exact quote with context or the unchanged-region mapping alone; `RemovedContent` when the
/// quote no longer occurs.
pub(super) fn locate_exact(
    anchor: &SourceAnchor,
    original: Option<&[u8]>,
    current: &str,
) -> Result<Utf8Range, UnattachedReason> {
    let candidates = occurrences(current, &anchor.selected_source, MAX_CANDIDATES + 1);
    if candidates.is_empty() {
        return Err(UnattachedReason::RemovedContent);
    }
    locate_among(anchor, original, current, &candidates)
}

fn locate_among(
    anchor: &SourceAnchor,
    original: Option<&[u8]>,
    current: &str,
    candidates: &[Utf8Range],
) -> Result<Utf8Range, UnattachedReason> {
    if candidates.len() > MAX_CANDIDATES {
        return Err(UnattachedReason::RelocationLimit);
    }
    let original = original
        .map(std::str::from_utf8)
        .transpose()
        .map_err(|_| UnattachedReason::OriginalRangeInvalid)?;
    let old_candidates =
        original.map(|text| occurrences(text, &anchor.selected_source, MAX_CANDIDATES + 1));
    // A surviving copy cannot stand in for a possibly deleted original. Diff
    // algorithms choose one of several alignments when duplicate counts change.
    if old_candidates
        .as_ref()
        .is_some_and(|old| old.len() > 1 && old.len() != candidates.len())
    {
        return Err(UnattachedReason::ContextMismatch);
    }
    let originally_unique = old_candidates.as_ref().is_some_and(|old| old.len() == 1);
    let selected = if candidates.len() == 1 && originally_unique {
        Some(candidates[0])
    } else {
        let contextual: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|range| context_matches(current, *range, &anchor.context))
            .collect();
        let context = format!(
            "{}{}{}",
            anchor.context.before, anchor.selected_source, anchor.context.after
        );
        let original_context_unique =
            original.is_some_and(|text| occurrences(text, &context, 2).len() == 1);
        if contextual.len() == 1 && original_context_unique {
            Some(contextual[0])
        } else {
            original
                .zip(old_candidates.as_deref())
                .and_then(|(text, old_ranges)| {
                    map_unchanged(text, current, anchor.range, old_ranges, candidates)
                })
                .filter(|range| candidates.contains(range))
        }
    };
    let Some(range) = selected else {
        return Err(if candidates.len() > 1 {
            UnattachedReason::DuplicateMatch {
                occurrences: candidates.len(),
            }
        } else {
            UnattachedReason::ContextMismatch
        });
    };
    if anchor.kind == super::AnchorKind::WholeDiagram
        && !complete_mermaid_range(current, range.start as usize, range.end as usize)
    {
        return Err(UnattachedReason::ContextMismatch);
    }
    Ok(range)
}

/// Where `quote` is in `current` for a self-contained passage reference, which keeps its quote and
/// a little surrounding source but no original revision (SPEC-018 D19): the one occurrence whose
/// surroundings still match `before` and `after` when exactly one does, else the first occurrence.
/// `None` when the quoted text is gone. Unlike a discussion anchor, a reference never needs a
/// unique attachment: every occurrence shows the same text.
pub(crate) fn locate_quote(
    current: &str,
    quote: &str,
    before: &str,
    after: &str,
) -> Option<Utf8Range> {
    let candidates = occurrences(current, quote, MAX_CANDIDATES);
    let context = super::SourceContext {
        before: before.to_owned(),
        after: after.to_owned(),
    };
    let mut contextual = candidates
        .iter()
        .copied()
        .filter(|range| context_matches(current, *range, &context));
    match (contextual.next(), contextual.next()) {
        (Some(only), None) => Some(only),
        _ => candidates.first().copied(),
    }
}

/// Includes overlapping matches, but stops before repetitive input can allocate
/// an unbounded candidate list. String search preserves UTF-8 boundaries.
fn occurrences(text: &str, quote: &str, limit: usize) -> Vec<Utf8Range> {
    let mut ranges = Vec::new();
    let Some(first) = quote.chars().next() else {
        return ranges;
    };
    let mut offset = 0;
    while let Some(found) = text[offset..].find(quote) {
        let start = offset + found;
        ranges.push(Utf8Range::new(start as u64, (start + quote.len()) as u64));
        if ranges.len() == limit {
            break;
        }
        offset = start + first.len_utf8();
    }
    ranges
}

/// A unique equal region provides distinguishing evidence beyond a diff's
/// arbitrary choice between repeated lines. Deadline exhaustion never implies
/// deletion and cannot establish a new attachment.
fn map_unchanged(
    old: &str,
    new: &str,
    range: Utf8Range,
    old_ranges: &[Utf8Range],
    new_ranges: &[Utf8Range],
) -> Option<Utf8Range> {
    if old_ranges.len() != new_ranges.len() {
        return None;
    }
    let deadline = Instant::now() + DIFF_BUDGET;
    let old_offsets = line_offsets(old)?;
    let new_offsets = line_offsets(new)?;
    let diff = source_diff::line_diff_with_deadline(old, new, deadline);
    if Instant::now() >= deadline {
        return None;
    }
    let mut mapped = Vec::new();
    let mut attachment = None;
    for op in diff.ops() {
        if Instant::now() >= deadline {
            return None;
        }
        let DiffOp::Equal {
            old_index,
            new_index,
            len,
        } = *op
        else {
            continue;
        };
        let old_start = old_offsets[old_index];
        let old_end = old_offsets[old_index + len];
        if !old_ranges.iter().any(|candidate| {
            old_start as u64 <= candidate.start && (old_end as u64) >= candidate.end
        }) {
            continue;
        }
        let equal = &old[old_start..old_end];
        if occurrences(old, equal, 2).len() != 1 || occurrences(new, equal, 2).len() != 1 {
            continue;
        }
        for candidate in old_ranges {
            if old_start as u64 > candidate.start || (old_end as u64) < candidate.end {
                continue;
            }
            let new_start = new_offsets[new_index] as u64 + candidate.start - old_start as u64;
            let target = Utf8Range::new(new_start, new_start + candidate.len()?);
            mapped.push(target);
            if *candidate == range {
                attachment = Some(target);
            }
        }
    }
    if Instant::now() >= deadline || mapped != new_ranges {
        return None;
    }
    attachment
}

fn line_offsets(text: &str) -> Option<Vec<usize>> {
    let mut offsets = vec![0];
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if offsets.len() > MAX_DIFF_LINES {
            return None;
        }
        offset += line.len();
        offsets.push(offset);
    }
    Some(offsets)
}

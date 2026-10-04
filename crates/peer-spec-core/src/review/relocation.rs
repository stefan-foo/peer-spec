//! Conservative three-way line relocation. Only unchanged, unambiguous source regions grant
//! application authority; overlapping edits and exhausted matching budgets require a new suggestion.
#[cfg(test)]
use crate::WorkbenchError;
use crate::{files, source_diff};
use similar::DiffTag;
use std::time::{Duration, Instant};

#[cfg(test)]
pub(super) fn merge(base: &str, proposed: &str, current: &str) -> Result<String, WorkbenchError> {
    merge_checked(base, proposed, current)
        .map_err(|failure| WorkbenchError::Conflict(failure.message))
}
/// Matching failure distinguishes model-reconcilable correspondence from exhausted safety bounds.
pub(super) struct RelocationFailure {
    pub message: String,
    pub eligible: bool,
}
pub(super) fn merge_checked(
    base: &str,
    proposed: &str,
    current: &str,
) -> Result<String, RelocationFailure> {
    if base == current {
        return Ok(proposed.into());
    }
    if proposed == current || base == proposed {
        return Ok(current.into());
    }
    let deadline = Instant::now() + Duration::from_millis(250);
    let offsets = |text: &str| -> Result<Vec<usize>, RelocationFailure> {
        let mut result = vec![0];
        for line in text.split_inclusive('\n') {
            if result.len() > 100_000 {
                return Err(limit("Too many lines to relocate safely."));
            }
            result.push(result.last().copied().unwrap_or(0) + line.len());
        }
        Ok(result)
    };
    let old_offsets = offsets(base)?;
    let proposed_offsets = offsets(proposed)?;
    let current_offsets = offsets(current)?;
    let edits = source_diff::line_diff_with_deadline(base, proposed, deadline);
    let changes = source_diff::line_diff_with_deadline(base, current, deadline);
    let mut replacements = Vec::new();
    for edit in edits.ops().iter().filter(|op| op.tag() != DiffTag::Equal) {
        if Instant::now() >= deadline || replacements.len() >= 4096 {
            return Err(limit("The safe relocation limit was reached."));
        }
        let old = edit.old_range();
        let new = edit.new_range();
        let quote = &base[old_offsets[old.start]..old_offsets[old.end]];
        // A diff may arbitrarily align a surviving duplicate with a deleted occurrence.
        let old_occurrences = occurrences(base, quote);
        let current_occurrences = occurrences(current, quote);
        if old_occurrences.len() > 128 {
            return Err(limit("Too many repeated occurrences to relocate safely."));
        }
        if !quote.is_empty() && old_occurrences.len() != current_occurrences.len() {
            return Err(conflict(
                "The changed passage overlaps an edit or has ambiguous copies.",
            ));
        }
        if old_occurrences.len() > 1 {
            for (before, now) in old_occurrences.iter().zip(&current_occurrences) {
                let mut preserved = false;
                for equal in changes.ops().iter().filter(|op| op.tag() == DiffTag::Equal) {
                    if Instant::now() >= deadline {
                        return Err(limit("The safe relocation limit was reached."));
                    }
                    let region = equal.old_range();
                    let start = old_offsets[region.start];
                    if *before >= start
                        && before + quote.len() <= old_offsets[region.end]
                        && current_offsets[equal.new_range().start] + before - start == *now
                    {
                        preserved = true;
                        break;
                    }
                }
                if !preserved {
                    return Err(conflict(
                        "Copies of the changed passage moved or were edited ambiguously.",
                    ));
                }
            }
        }
        let mut target = None;
        for equal in changes.ops().iter().filter(|op| op.tag() == DiffTag::Equal) {
            if Instant::now() >= deadline {
                return Err(limit("The safe relocation limit was reached."));
            }
            let region = equal.old_range();
            if old.start < region.start || old.end > region.end {
                continue;
            }
            // Insertions need both neighboring lines, except at an unchanged document boundary.
            if old.is_empty()
                && ((old.start == region.start && old.start != 0)
                    || (old.end == region.end && old.end + 1 != old_offsets.len()))
            {
                continue;
            }
            let unchanged = &base[old_offsets[region.start]..old_offsets[region.end]];
            if occurrences(base, unchanged).len() != 1 || occurrences(current, unchanged).len() != 1
            {
                continue;
            }
            let mapped = equal.new_range().start + old.start - region.start;
            let start = current_offsets[mapped];
            let end = current_offsets[mapped + old.len()];
            // A concurrent insertion at exactly the same boundary has no defined ordering.
            if old.is_empty()
                && changes.ops().iter().any(|op| {
                    op.tag() != DiffTag::Equal
                        && op.old_range().start <= old.start
                        && op.old_range().end >= old.end
                })
            {
                continue;
            }
            if &current[start..end] == quote {
                target = Some((start, end));
                break;
            }
        }
        let (start, end) = target.ok_or_else(|| {
            conflict(
                "The suggested lines overlap current edits or cannot be located unambiguously.",
            )
        })?;
        replacements.push((
            start,
            end,
            &proposed[proposed_offsets[new.start]..proposed_offsets[new.end]],
        ));
    }
    if Instant::now() >= deadline {
        return Err(limit("The safe relocation limit was reached."));
    }
    replacements.sort_by_key(|replacement| replacement.0);
    let mut result = String::new();
    let mut cursor = 0;
    for (start, end, replacement) in replacements {
        if start < cursor {
            return Err(conflict("Relocated passages overlap."));
        }
        result.push_str(&current[cursor..start]);
        result.push_str(replacement);
        cursor = end;
    }
    result.push_str(&current[cursor..]);
    if result.len() as u64 > files::TEXT_LIMIT {
        return Err(limit("The merged document exceeds the 2 MiB limit."));
    }
    Ok(result)
}

fn occurrences(text: &str, quote: &str) -> Vec<usize> {
    let Some(first) = quote.chars().next() else {
        return Vec::new();
    };
    let mut positions = Vec::new();
    let mut offset = 0;
    while let Some(found) = text[offset..].find(quote) {
        positions.push(offset + found);
        if positions.len() == 129 {
            break;
        }
        offset += found + first.len_utf8();
    }
    positions
}

fn conflict(message: &str) -> RelocationFailure {
    RelocationFailure {
        message: message.into(),
        eligible: true,
    }
}
fn limit(message: &str) -> RelocationFailure {
    RelocationFailure {
        message: message.into(),
        eligible: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocates_insertions_deletions_and_multiple_edits_preserving_current_bytes() {
        let base = "header\r\nfirst\r\nCafé 🚀\r\nlast\r\nfooter";
        let proposed = "header\r\nFIRST\r\nCafé 🚀\r\nLAST\r\nfooter";
        let current = "new\nheader\r\nfirst\r\nCafé 🚀\r\nlast\r\n";
        assert_eq!(
            merge(base, proposed, current).unwrap(),
            "new\nheader\r\nFIRST\r\nCafé 🚀\r\nLAST\r\n"
        );
        assert_eq!(
            merge("a\nb\nc\n", "a\nx\nb\nc\n", "prefix\na\nb\nc\n").unwrap(),
            "prefix\na\nx\nb\nc\n"
        );
        assert_eq!(
            merge("a\nb\nc\n", "a\nc\n", "a\nb\nc\ntail").unwrap(),
            "a\nc\ntail"
        );
    }

    #[test]
    fn overlapping_ambiguous_and_competing_insertions_are_refused() {
        for (base, proposed, current) in [
            ("a\nb\nc\n", "a\nB\nc\n", "a\nother\nc\n"),
            ("same\nsame\n", "changed\nsame\n", "same\n"),
            (
                "same\nsame\nsame\n",
                "same\ninserted\nsame\nsame\n",
                "same\nsame\n",
            ),
            ("a\nb\n", "a\nproposed\nb\n", "a\nexternal\nb\n"),
            ("a\nb\n", "start\na\nb\n", "external\na\nb\n"),
        ] {
            assert!(merge(base, proposed, current).is_err(), "{base:?}");
        }
    }

    #[test]
    fn redistributed_duplicates_cannot_redirect_a_suggested_edit() {
        let base = "heading\nsame\nsame\nfooter\n";
        let proposed = "heading\nchanged\nsame\nfooter\n";
        // Either original copy could have moved. An unchanged total count is insufficient.
        let current = "heading\nsame\nfooter\nsame\n";
        assert!(merge(base, proposed, current).is_err());
        assert_eq!(
            merge(base, proposed, &format!("prefix\n{base}")).unwrap(),
            format!("prefix\n{proposed}")
        );
    }
}

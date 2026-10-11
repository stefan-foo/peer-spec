//! Materializes compact provider edits against immutable captures, without executing code or writing source.
use crate::spec_path::SpecPath;
use crate::{Cancellation, WorkbenchError, files};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Exact source text identifies a unique range in the original captured file, including line endings.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextReplacement {
    before: String,
    after: String,
}

/// A command-produced scratch result is pinned by digest before it becomes immutable review evidence.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StagedFile {
    relative_path: String,
    digest: String,
}

impl TextReplacement {
    /// Appends (before, after) to a `digest-v2` encoding.
    pub(super) fn encode(&self, encoder: &mut crate::digest::DigestEncoder) {
        encoder.text(&self.before).text(&self.after);
    }
}

impl StagedFile {
    /// Appends (relative path, digest) to a `digest-v2` encoding.
    pub(super) fn encode(&self, encoder: &mut crate::digest::DigestEncoder) {
        encoder.text(&self.relative_path).text(&self.digest);
    }
}

/// Reads only regular no-follow descendants of this run's scratch/proposals directory.
pub(super) fn read_staged(
    directory: &Path,
    run_id: &str,
    staged: &StagedFile,
) -> Result<String, WorkbenchError> {
    let relative = SpecPath::parse(&staged.relative_path)?;
    if relative.names().next() != Some("proposals") || relative.depth() < 2 {
        return Err(WorkbenchError::InvalidInput(
            "Staged results must be inside this run's scratch/proposals directory.".into(),
        ));
    }
    let root = files::open_root(
        &directory.join("agent-runs").join(run_id).join("scratch"),
        None,
    )?;
    let bytes = files::read_verified_with_cancellation(
        &root,
        &relative,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    if files::digest(&bytes) != staged.digest {
        return Err(WorkbenchError::Conflict(
            "The staged file differs from its submitted SHA-256 digest.".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding("Staged proposals require UTF-8 source.".into())
    })
}

/// The review publisher subsequently validates capture membership and the whole acceptance group.
pub(super) fn materialize(
    directory: &Path,
    run_id: &str,
    relative_path: &str,
    expected_revision: &str,
    replacements: &[TextReplacement],
) -> Result<String, WorkbenchError> {
    let capture = files::open_root(
        &directory
            .join("agent-runs")
            .join(run_id)
            .join("capture/specification"),
        None,
    )?;
    let bytes = files::read_verified_with_cancellation(
        &capture,
        &SpecPath::parse(relative_path)?,
        files::TEXT_LIMIT,
        &Cancellation::new(),
    )?;
    if files::digest(&bytes) != expected_revision {
        return Err(WorkbenchError::Conflict(
            "Compact edits do not match their captured revision.".into(),
        ));
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| {
        WorkbenchError::InvalidEncoding("Compact edits require UTF-8 source.".into())
    })?;
    apply(source, replacements)
}

/// Resolves all ranges before allocating one result, rejecting ambiguity and overlap without partial output.
fn apply(source: &str, replacements: &[TextReplacement]) -> Result<String, WorkbenchError> {
    if replacements.is_empty() || replacements.len() > 128 {
        return Err(WorkbenchError::Limit(
            "A file needs 1–128 compact replacements.".into(),
        ));
    }
    let mut ranges = Vec::with_capacity(replacements.len());
    let mut size = source.len();
    for replacement in replacements {
        if replacement.before.is_empty() || replacement.before == replacement.after {
            return Err(WorkbenchError::InvalidInput(
                "Compact replacements need nonempty original text and a change.".into(),
            ));
        }
        let start = source.find(&replacement.before).ok_or_else(|| {
            WorkbenchError::Conflict(
                "Compact replacement text was not found in the captured file.".into(),
            )
        })?;
        // Search one character past the start so overlapping duplicate matches also count.
        let next = start
            + source[start..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(0);
        if source[next..].contains(&replacement.before) {
            return Err(WorkbenchError::Conflict(
                "Compact replacement text is ambiguous; include more original context.".into(),
            ));
        }
        ranges.push((start, start + replacement.before.len(), &replacement.after));
    }
    ranges.sort_unstable_by_key(|range| range.0);
    let mut cursor = 0;
    for (start, end, after) in &ranges {
        if *start < cursor {
            return Err(WorkbenchError::Conflict(
                "Compact replacements overlap in the captured file.".into(),
            ));
        }
        size = size
            .checked_sub(end - start)
            .and_then(|size| size.checked_add(after.len()))
            .ok_or_else(|| WorkbenchError::Limit("Compact replacement size overflow.".into()))?;
        cursor = *end;
    }
    if size as u64 > files::TEXT_LIMIT {
        return Err(WorkbenchError::Limit(
            "Proposed text exceeds 2 MiB per file.".into(),
        ));
    }
    let mut result = String::with_capacity(size);
    cursor = 0;
    for (start, end, after) in ranges {
        result.push_str(&source[cursor..start]);
        result.push_str(after);
        cursor = end;
    }
    result.push_str(&source[cursor..]);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(before: &str, after: &str) -> TextReplacement {
        TextReplacement {
            before: before.into(),
            after: after.into(),
        }
    }

    #[test]
    fn edits_use_original_base_and_preserve_unicode_and_endings() {
        assert_eq!(
            apply(
                "Café\r\n🚀\r\nlast",
                &[
                    edit("last", ""),
                    edit("Café", "🚀"),
                    edit("🚀\r\n", "ship\r\n")
                ]
            )
            .unwrap(),
            "🚀\r\nship\r\n"
        );
        assert_eq!(
            apply("start\nend", &[edit("start\n", "start\ninsert\n")]).unwrap(),
            "start\ninsert\nend"
        );
    }

    #[test]
    fn ambiguous_missing_overlapping_and_unbounded_edits_fail() {
        for edits in [
            vec![],
            vec![edit("", "x")],
            vec![edit("a", "a")],
            vec![edit("missing", "x")],
            vec![edit("aa", "x")],
            vec![edit("aab", "x"), edit("ab", "y")],
        ] {
            assert!(apply("aaab", &edits).is_err());
        }
        assert!(
            apply(
                "a",
                &[edit("a", &"x".repeat(files::TEXT_LIMIT as usize + 1))]
            )
            .is_err()
        );
        let source = format!("{}\nlast", "x".repeat(1024 * 1024));
        let result = apply(&source, &[edit("last", "changed")]).unwrap();
        assert!(result.ends_with("\nchanged"));
        assert_eq!(result.len(), source.len() + 3);
    }
}

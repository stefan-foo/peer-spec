//! Recovery of edited selections through unique Markdown block correspondence.
//! Unchanged blocks delimit replacement regions; character diffs only map ranges
//! inside a block already identified independently of the diff alignment.
use super::{AnchorKind, SourceAnchor, UnattachedReason, Utf8Range, complete_mermaid_range};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use similar::{Algorithm, DiffOp, TextDiff};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

const MAX_BLOCKS: usize = 4096;
const BUDGET: Duration = Duration::from_millis(50);

/// Leaf review units; code languages and heading levels must retain their kind.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum BlockKind {
    Paragraph,
    Heading(pulldown_cmark::HeadingLevel),
    Code(String),
    Table,
    Item,
}

/// A parser-owned source range, never a rendered coordinate or synthetic ID.
struct Block<'a> {
    kind: BlockKind,
    range: Range<usize>,
    source: &'a str,
}

pub(super) fn locate(
    anchor: &SourceAnchor,
    original: Option<&[u8]>,
    current: &str,
) -> Result<Utf8Range, UnattachedReason> {
    locate_before(anchor, original, current, Instant::now() + BUDGET)
}

pub(super) fn locate_before(
    anchor: &SourceAnchor,
    original: Option<&[u8]>,
    current: &str,
    deadline: Instant,
) -> Result<Utf8Range, UnattachedReason> {
    let old = std::str::from_utf8(original.ok_or(UnattachedReason::RemovedContent)?)
        .map_err(|_| UnattachedReason::OriginalRangeInvalid)?;
    let old_blocks = blocks(old, deadline)?;
    let new_blocks = blocks(current, deadline)?;
    let index = old_blocks
        .iter()
        .position(|block| {
            block.range.start as u64 <= anchor.range.start
                && block.range.end as u64 >= anchor.range.end
        })
        .ok_or(UnattachedReason::ContextMismatch)?;
    let original_block = &old_blocks[index];

    // Only unique unchanged blocks may act as landmarks. A diff's choice
    // between identical copies is not evidence of document continuity.
    let mut old_index = HashMap::new();
    let mut new_index = HashMap::new();
    for (blocks, index) in [(&old_blocks, &mut old_index), (&new_blocks, &mut new_index)] {
        for (position, block) in blocks.iter().enumerate() {
            check_deadline(deadline)?;
            index
                .entry((block.kind.clone(), block.source))
                .or_insert_with(Vec::new)
                .push(position);
        }
    }
    if old_index[&(original_block.kind.clone(), original_block.source)].len() != 1 {
        return Err(UnattachedReason::ContextMismatch);
    }
    let landmark = |i: usize| {
        let block = &old_blocks[i];
        let key = (block.kind.clone(), block.source);
        let old = old_index.get(&key)?;
        let new = new_index.get(&key)?;
        (old.len() == 1 && new.len() == 1).then_some((i, new[0]))
    };
    let before = (0..index).rev().find_map(landmark);
    let after = (index + 1..old_blocks.len()).find_map(landmark);
    let old_start = before.map_or(0, |(i, _)| i + 1);
    let new_start = before.map_or(0, |(_, i)| i + 1);
    let old_end = after.map_or(old_blocks.len(), |(i, _)| i);
    let new_end = after.map_or(new_blocks.len(), |(_, i)| i);
    if new_start > new_end {
        return Err(UnattachedReason::ContextMismatch);
    }
    let same_kind = |block: &&Block<'_>| block.kind == original_block.kind;
    if old_blocks[old_start..old_end]
        .iter()
        .filter(same_kind)
        .count()
        != 1
    {
        return Err(UnattachedReason::ContextMismatch);
    }
    let mut candidates = new_blocks[new_start..new_end].iter().filter(same_kind);
    let replacement = candidates.next().ok_or(UnattachedReason::RemovedContent)?;
    if candidates.next().is_some()
        || new_index[&(replacement.kind.clone(), replacement.source)].len() != 1
    {
        return Err(UnattachedReason::ContextMismatch);
    }
    // With no surviving landmark, only a single-block document can establish
    // replacement continuity. Otherwise unrelated sections could be conflated.
    if before.is_none() && after.is_none() && (old_blocks.len() != 1 || new_blocks.len() != 1) {
        return Err(UnattachedReason::ContextMismatch);
    }
    check_deadline(deadline)?;
    if anchor.kind == AnchorKind::WholeDiagram {
        if !complete_mermaid_range(current, replacement.range.start, replacement.range.end) {
            return Err(UnattachedReason::ContextMismatch);
        }
        return Ok(Utf8Range::new(
            replacement.range.start as u64,
            replacement.range.end as u64,
        ));
    }
    map_selection(anchor.range, original_block, replacement, deadline)
}

fn blocks(text: &str, deadline: Instant) -> Result<Vec<Block<'_>>, UnattachedReason> {
    let mut blocks: Vec<Block<'_>> = Vec::new();
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        check_deadline(deadline)?;
        let kind = match event {
            Event::Start(Tag::Paragraph) => BlockKind::Paragraph,
            Event::Start(Tag::Heading { level, .. }) => BlockKind::Heading(level),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(language))) => {
                BlockKind::Code(language.trim().to_owned())
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => BlockKind::Code(String::new()),
            Event::Start(Tag::Table(_)) => BlockKind::Table,
            Event::Start(Tag::Item) => BlockKind::Item,
            _ => continue,
        };
        if let Some(parent) = blocks.last().filter(|block| range.start < block.range.end) {
            if parent.kind != BlockKind::Item {
                continue;
            }
            // Tight list items have no paragraph event. Keep those items, but
            // prefer explicit child blocks so nested diagrams remain diagrams.
            blocks.pop();
        }
        if blocks.len() == MAX_BLOCKS {
            return Err(UnattachedReason::RelocationLimit);
        }
        blocks.push(Block {
            kind,
            source: &text[range.clone()],
            range,
        });
    }
    Ok(blocks)
}

/// Changed fragments select their replacement, while surviving fragments retain
/// exact offsets. Pure deletion yields no attachment; boundary insertions stay out.
fn map_selection(
    range: Utf8Range,
    old: &Block<'_>,
    new: &Block<'_>,
    deadline: Instant,
) -> Result<Utf8Range, UnattachedReason> {
    if old.source.len().max(new.source.len()) > super::SOURCE_ANCHOR_SELECTION_BYTES {
        return Err(UnattachedReason::RelocationLimit);
    }
    let offsets = |text: &str| {
        text.char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .collect::<Vec<_>>()
    };
    let old_offsets = offsets(old.source);
    let new_offsets = offsets(new.source);
    let start = old_offsets
        .binary_search(&(range.start as usize - old.range.start))
        .map_err(|_| UnattachedReason::OriginalRangeInvalid)?;
    let end = old_offsets
        .binary_search(&(range.end as usize - old.range.start))
        .map_err(|_| UnattachedReason::OriginalRangeInvalid)?;
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Myers)
        .deadline(deadline)
        .diff_chars(old.source, new.source);
    check_deadline(deadline)?;
    let mut mapped_start = usize::MAX;
    let mut mapped_end = 0;
    for op in diff.ops() {
        check_deadline(deadline)?;
        let (old_range, new_range) = (op.old_range(), op.new_range());
        let overlap_start = start.max(old_range.start);
        let overlap_end = end.min(old_range.end);
        let mapped = match op {
            DiffOp::Equal { .. } if overlap_start < overlap_end => {
                new_range.start + overlap_start - old_range.start
                    ..new_range.start + overlap_end - old_range.start
            }
            DiffOp::Replace { .. } if overlap_start < overlap_end => new_range,
            DiffOp::Insert { .. } if start < old_range.start && old_range.start < end => new_range,
            _ => continue,
        };
        mapped_start = mapped_start.min(mapped.start);
        mapped_end = mapped_end.max(mapped.end);
    }
    if mapped_start >= mapped_end {
        return Err(UnattachedReason::RemovedContent);
    }
    Ok(Utf8Range::new(
        (new.range.start + new_offsets[mapped_start]) as u64,
        (new.range.start + new_offsets[mapped_end]) as u64,
    ))
}

fn check_deadline(deadline: Instant) -> Result<(), UnattachedReason> {
    if Instant::now() >= deadline {
        Err(UnattachedReason::RelocationLimit)
    } else {
        Ok(())
    }
}

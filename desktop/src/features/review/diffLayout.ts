import type { ProposalDiffRow, ProposalFile } from "../../generated/bindings";

/**
 * How the review page lays out a modified file's diff. The core computes the changed passages
 * (blocks, each with a few context rows); this only places them: the unchanged lines between and
 * around them are folded behind "Show N lines" (taken from the file's exact before text), and a
 * block can be drawn unified or side by side. Nothing here decides what changed.
 */

/** One unchanged line between two blocks, as a fold shows it. */
export interface FoldedLine {
  beforeNumber: number;
  afterNumber: number;
  source: string;
}

/** A passage the core computed, or the unchanged lines between passages. */
export type DiffSegment =
  | { kind: "block"; blockId: string; rows: readonly ProposalDiffRow[] }
  | { kind: "fold"; key: string; lines: readonly FoldedLine[] };

/** The lines of exact text without their line endings; a final line break does not start a line. */
function textLines(source: string): string[] {
  const lines = source.split("\n").map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

interface Span {
  first: number;
  last: number;
}

/** The first and last number of a side of a block's rows; `null` when the block has none there. */
function spanOf(
  rows: readonly ProposalDiffRow[],
  side: "before_line_number" | "after_line_number",
): Span | null {
  const numbers = rows.flatMap((row) => (row[side] === null ? [] : [row[side]]));
  const first = numbers[0];
  const last = numbers.at(-1);
  return first === undefined || last === undefined ? null : { first, last };
}

/**
 * The blocks of a modified file in order, with a fold for each stretch of unchanged lines before,
 * between and after them. A stretch whose two sides disagree on its length, or a block that lacks
 * line numbers on one side, gets no fold: the blocks are shown as the core sent them.
 */
export function diffSegments(file: ProposalFile): DiffSegment[] {
  const beforeText = file.before_source === null ? null : textLines(file.before_source);
  const spans = file.blocks.map((block) => ({
    block,
    before: spanOf(block.rows, "before_line_number"),
    after: spanOf(block.rows, "after_line_number"),
  }));
  const fold = (key: string, firstBefore: number, count: number, afterOffset: number): DiffSegment[] => {
    if (beforeText === null || count <= 0) return [];
    const lines: FoldedLine[] = [];
    for (let number = firstBefore; number < firstBefore + count; number += 1) {
      const source = beforeText[number - 1];
      if (source === undefined) return [];
      lines.push({ beforeNumber: number, afterNumber: number + afterOffset, source });
    }
    return [{ kind: "fold", key, lines }];
  };
  const segments: DiffSegment[] = [];
  let previous: (typeof spans)[number] | null = null;
  for (const current of spans) {
    const { block, before, after } = current;
    if (previous === null) {
      if (before !== null && after !== null && before.first === after.first) {
        segments.push(...fold(`before-${block.id}`, 1, before.first - 1, 0));
      }
    } else if (previous.before !== null && previous.after !== null && before !== null && after !== null) {
      const count = before.first - previous.before.last - 1;
      if (after.first - previous.after.last - 1 === count) {
        segments.push(
          ...fold(
            `before-${block.id}`,
            previous.before.last + 1,
            count,
            previous.after.last - previous.before.last,
          ),
        );
      }
    }
    segments.push({ kind: "block", blockId: block.id, rows: block.rows });
    previous = current;
  }
  if (previous?.before != null && previous.after != null && beforeText !== null) {
    segments.push(
      ...fold(
        `after-${previous.block.id}`,
        previous.before.last + 1,
        beforeText.length - previous.before.last,
        previous.after.last - previous.before.last,
      ),
    );
  }
  return segments;
}

/** The part of a changed line that differs from its counterpart: `[start, end)` in characters. */
export type WordMark = readonly [number, number];

/**
 * The differing middle of a removed line and the added line that replaces it, found by trimming
 * what they share at both ends. `null` for either when nothing is shared (the whole line differs, which
 * the row tint already says) or the lines are equal.
 */
export function wordMarks(
  removed: string,
  added: string,
): { removed: WordMark | null; added: WordMark | null } {
  const limit = Math.min(removed.length, added.length);
  let start = 0;
  while (start < limit && removed[start] === added[start]) start += 1;
  let end = 0;
  while (end < limit - start && removed[removed.length - 1 - end] === added[added.length - 1 - end]) end += 1;
  if (start + end === 0 || (start + end === removed.length && start + end === added.length)) {
    return { removed: null, added: null };
  }
  const mark = (text: string): WordMark | null =>
    start === text.length - end ? null : ([start, text.length - end] as const);
  return { removed: mark(removed), added: mark(added) };
}

/** One row of a unified block with the part of its line that differs from its counterpart. */
export interface MarkedRow {
  row: ProposalDiffRow;
  mark: WordMark | null;
}

/** The two halves of one line of a side-by-side block; a half is `null` where the other side has no line. */
export interface SplitRow {
  left: MarkedRow | null;
  right: MarkedRow | null;
}

/** Each run of removed and added rows, split into its removed and its added rows. */
function changeRuns(
  rows: readonly ProposalDiffRow[],
): Array<{ at: number; removed: ProposalDiffRow[]; added: ProposalDiffRow[] }> {
  const runs: Array<{ at: number; removed: ProposalDiffRow[]; added: ProposalDiffRow[] }> = [];
  let index = 0;
  while (index < rows.length) {
    if (rows[index]?.kind === "Context") {
      index += 1;
      continue;
    }
    const run = { at: index, removed: [] as ProposalDiffRow[], added: [] as ProposalDiffRow[] };
    while (index < rows.length && rows[index]?.kind !== "Context") {
      const row = rows[index];
      if (row !== undefined) (row.kind === "Removed" ? run.removed : run.added).push(row);
      index += 1;
    }
    runs.push(run);
  }
  return runs;
}

/** The rows of a unified block, each removed row marked against the added row at the same place in its run. */
export function unifiedRows(rows: readonly ProposalDiffRow[]): MarkedRow[] {
  const marks = new Map<ProposalDiffRow, WordMark | null>();
  for (const run of changeRuns(rows)) {
    run.removed.forEach((removed, offset) => {
      const added = run.added[offset];
      if (added === undefined) return;
      const pair = wordMarks(removed.source, added.source);
      marks.set(removed, pair.removed);
      marks.set(added, pair.added);
    });
  }
  return rows.map((row) => ({ row, mark: marks.get(row) ?? null }));
}

/** The rows of a side-by-side block: context on both sides, a run's removed rows beside its added rows. */
export function splitRows(rows: readonly ProposalDiffRow[]): SplitRow[] {
  const result: SplitRow[] = [];
  const runs = changeRuns(rows);
  let index = 0;
  for (const run of runs) {
    for (; index < run.at; index += 1) {
      const row = rows[index];
      if (row !== undefined) result.push({ left: { row, mark: null }, right: { row, mark: null } });
    }
    const length = Math.max(run.removed.length, run.added.length);
    for (let offset = 0; offset < length; offset += 1) {
      const removed = run.removed[offset];
      const added = run.added[offset];
      const pair =
        removed !== undefined && added !== undefined
          ? wordMarks(removed.source, added.source)
          : { removed: null, added: null };
      result.push({
        left: removed === undefined ? null : { row: removed, mark: pair.removed },
        right: added === undefined ? null : { row: added, mark: pair.added },
      });
    }
    index = run.at + run.removed.length + run.added.length;
  }
  for (; index < rows.length; index += 1) {
    const row = rows[index];
    if (row !== undefined) result.push({ left: { row, mark: null }, right: { row, mark: null } });
  }
  return result;
}

/** The lines a block covers, by the new text's numbers (the old text's for a block that only removes). */
export function blockLineRange(rows: readonly ProposalDiffRow[]): { first: number; last: number } | null {
  return spanOf(rows, "after_line_number") ?? spanOf(rows, "before_line_number");
}

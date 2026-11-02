import { type CSSProperties, type ReactElement, type ReactNode, useMemo, useState } from "react";

import type { ProposalDiffRow, ProposalFile } from "../../generated/bindings";
import { pluralize } from "../../components/pluralize";
import {
  type DiffSegment,
  type MarkedRow,
  type SplitRow,
  blockLineRange,
  diffSegments,
  splitRows,
  unifiedRows,
} from "./diffLayout";
import { DiffRow, MarkedSource, rowMarker, rowSpoken } from "./ProposalDiff";

import "./review.css";

/** How a modified file's changes are drawn: one column of lines, or the old and the new text side by side. */
export type DiffLayout = "unified" | "split";

/**
 * The changes of one modified file on the review page: the core's changed passages, each with its
 * context, and the unchanged lines between them folded behind "Show N lines". `blockActions` draws
 * the passage's own header (Accept); the block named by `activeBlockId` is the one the keyboard
 * stepped to. Read-only and selectable.
 */
export function ChangeDiff({
  file,
  path,
  layout,
  fontSize,
  activeBlockId,
  blockActions,
}: {
  file: ProposalFile;
  path: string;
  layout: DiffLayout;
  fontSize: number;
  activeBlockId: string | null;
  blockActions: ((blockId: string) => ReactNode) | null;
}): ReactElement {
  const segments = useMemo(() => diffSegments(file), [file]);
  const [shown, setShown] = useState<ReadonlySet<string>>(new Set());
  const style: CSSProperties = { fontSize, lineHeight: `${String(Math.round(fontSize * 1.5))}px` };
  return (
    <div
      className="change-diff"
      data-layout={layout}
      role="group"
      aria-label={`Changes in ${path}`}
      style={style}
      tabIndex={0}
    >
      {segments.map((segment) =>
        segment.kind === "block" ? (
          <section
            key={segment.blockId}
            className="change-diff-block"
            data-block={segment.blockId}
            data-active={segment.blockId === activeBlockId ? "" : undefined}
          >
            <BlockHeader rows={segment.rows} actions={blockActions?.(segment.blockId) ?? null} />
            {layout === "unified"
              ? unifiedRows(segment.rows).map((marked, index) => (
                  <DiffRow key={index} row={marked.row} mark={marked.mark} />
                ))
              : splitRows(segment.rows).map((line, index) => <SplitLine key={index} line={line} />)}
          </section>
        ) : shown.has(segment.key) ? (
          <FoldedLines key={segment.key} segment={segment} layout={layout} />
        ) : (
          <button
            key={segment.key}
            type="button"
            className="change-diff-fold"
            onClick={() => {
              setShown((current) => new Set(current).add(segment.key));
            }}
          >
            Show {pluralize(segment.lines.length, "line")}
          </button>
        ),
      )}
    </div>
  );
}

/** A passage's header: its lines and, while the page offers decisions, its Accept. */
function BlockHeader({
  rows,
  actions,
}: {
  rows: readonly ProposalDiffRow[];
  actions: ReactNode;
}): ReactElement | null {
  if (actions === null) return null;
  const range = blockLineRange(rows);
  return (
    <div className="change-diff-block-header">
      <span className="change-diff-lines">
        {range === null
          ? ""
          : range.first === range.last
            ? `Line ${String(range.first)}`
            : `Lines ${String(range.first)}–${String(range.last)}`}
      </span>
      {actions}
    </div>
  );
}

/** The lines of a fold the person opened, as unchanged lines. */
function FoldedLines({
  segment,
  layout,
}: {
  segment: Extract<DiffSegment, { kind: "fold" }>;
  layout: DiffLayout;
}): ReactElement {
  const rows = segment.lines.map((line): ProposalDiffRow => ({
    kind: "Context",
    source: line.source,
    before_line_number: line.beforeNumber,
    after_line_number: line.afterNumber,
    line_ending: "Lf",
  }));
  return (
    <div className="change-diff-folded">
      {layout === "unified"
        ? rows.map((row) => <DiffRow key={row.before_line_number} row={row} />)
        : rows.map((row) => (
            <SplitLine
              key={row.before_line_number}
              line={{ left: { row, mark: null }, right: { row, mark: null } }}
            />
          ))}
    </div>
  );
}

function SplitLine({ line }: { line: SplitRow }): ReactElement {
  return (
    <div className="proposal-diff-split-row">
      <Half marked={line.left} side="before" />
      <Half marked={line.right} side="after" />
    </div>
  );
}

/** One side of a side-by-side line; empty where the other side has the only changed line. */
function Half({ marked, side }: { marked: MarkedRow | null; side: "before" | "after" }): ReactElement {
  if (marked === null) return <div className="proposal-diff-half" data-kind="Empty" aria-hidden="true" />;
  const { row, mark } = marked;
  const { spoken, ending } = rowSpoken(row);
  const number = side === "before" ? row.before_line_number : row.after_line_number;
  return (
    <div className="proposal-diff-half" data-kind={row.kind}>
      <span className="proposal-diff-number" aria-hidden="true">
        {number ?? ""}
      </span>
      <span className="proposal-diff-marker" aria-hidden="true">
        {rowMarker(row)}
      </span>
      <span className="proposal-diff-source">
        {spoken !== "" && <span className="ps-visually-hidden">{spoken}</span>}
        <MarkedSource source={row.source} mark={mark} />
        {ending !== "" && <span className="proposal-diff-ending">{`  ${ending}`}</span>}
      </span>
    </div>
  );
}

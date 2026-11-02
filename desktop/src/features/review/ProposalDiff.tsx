import type { CSSProperties, ReactElement } from "react";

import type { ProposalDiffLineEnding, ProposalDiffRow, ProposalDiffRowKind } from "../../generated/bindings";
import type { WordMark } from "./diffLayout";

import "./review.css";

/** The marker and the spoken word of a changed line, so a change is never told by color alone. */
const rowMarkers: Readonly<Record<ProposalDiffRowKind, { marker: string; spoken: string }>> = {
  Context: { marker: " ", spoken: "" },
  Removed: { marker: "−", spoken: "Removed: " },
  Added: { marker: "+", spoken: "Added: " },
};

/** The visible line ending of a row, as in the native diff; a plain line feed shows nothing. */
const lineEndingNotes: Readonly<Record<ProposalDiffLineEnding, string>> = {
  Lf: "",
  Crlf: "⏎ CRLF",
  None: "no newline",
};

/**
 * One changed passage the core computed (`conversations-review.md` §11.3): a read-only, selectable
 * monospaced box with both line-number gutters, the sign and the exact line, removed lines red and
 * added lines green over the whole row, and a visible CRLF or missing final newline. The core owns
 * the comparison; this only draws its rows. `fontSize` is the full review's zoom (12 inline).
 */
export function ProposalDiffBlock({
  rows,
  label,
  fontSize,
}: {
  rows: readonly ProposalDiffRow[];
  /** The accessible name, naming the file. */
  label: string;
  fontSize?: number | undefined;
}): ReactElement {
  const style: CSSProperties | undefined =
    fontSize === undefined ? undefined : { fontSize, lineHeight: `${String(Math.round(fontSize * 1.5))}px` };
  return (
    <div className="proposal-diff" role="group" tabIndex={0} aria-label={label} style={style}>
      {rows.map((row, index) => (
        <DiffRow key={index} row={row} />
      ))}
    </div>
  );
}

/** The text of a changed line with the part that differs from its counterpart marked. */
export function MarkedSource({ source, mark }: { source: string; mark: WordMark | null }): ReactElement {
  if (mark === null) return <>{source}</>;
  return (
    <>
      {source.slice(0, mark[0])}
      <mark className="proposal-diff-word">{source.slice(mark[0], mark[1])}</mark>
      {source.slice(mark[1])}
    </>
  );
}

/** The spoken word and the visible line ending of a row's text. */
export function rowSpoken(row: ProposalDiffRow): { spoken: string; ending: string } {
  return { spoken: rowMarkers[row.kind].spoken, ending: lineEndingNotes[row.line_ending] };
}

/** The sign of a row: a space, a minus or a plus. */
export function rowMarker(row: ProposalDiffRow): string {
  return rowMarkers[row.kind].marker;
}

/** One line of a diff with both line numbers; `mark` is the part that differs from its counterpart. */
export function DiffRow({
  row,
  mark = null,
}: {
  row: ProposalDiffRow;
  mark?: WordMark | null;
}): ReactElement {
  const { marker, spoken } = rowMarkers[row.kind];
  const ending = lineEndingNotes[row.line_ending];
  return (
    <div className="proposal-diff-row" data-kind={row.kind}>
      <span className="proposal-diff-number" aria-hidden="true">
        {row.before_line_number ?? ""}
      </span>
      <span className="proposal-diff-number" aria-hidden="true">
        {row.after_line_number ?? ""}
      </span>
      <span className="proposal-diff-marker" aria-hidden="true">
        {marker}
      </span>
      <span className="proposal-diff-source">
        {spoken !== "" && <span className="ps-visually-hidden">{spoken}</span>}
        <MarkedSource source={row.source} mark={mark} />
        {ending !== "" && <span className="proposal-diff-ending">{`  ${ending}`}</span>}
      </span>
    </div>
  );
}

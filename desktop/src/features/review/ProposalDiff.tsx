import type { CSSProperties, ReactElement } from "react";

import type { ProposalDiffLineEnding, ProposalDiffRow, ProposalDiffRowKind } from "../../generated/bindings";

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

function DiffRow({ row }: { row: ProposalDiffRow }): ReactElement {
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
        {row.source}
        {ending !== "" && <span className="proposal-diff-ending">{`  ${ending}`}</span>}
      </span>
    </div>
  );
}

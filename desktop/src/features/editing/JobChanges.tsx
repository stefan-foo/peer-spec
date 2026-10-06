import { type ReactElement, useEffect, useState } from "react";

import { Icon, InlineNotice, LoadingStatus } from "../../components";
import type {
  EditingJobState,
  ProposalDetail,
  ProposalDiffRow,
  ProposalDiffRowKind,
  ProposalFile,
} from "../../generated/bindings";
import { previewProposal } from "../../ipc/editingActivity";
import { describeFailure } from "../../ipc/host";

/** The words for a proposal's review state. */
const statusLabels = {
  Pending: "Pending",
  Accepted: "Accepted",
  Rejected: "Rejected",
  Conflicted: "Conflicted",
} as const;

/** The marker and the spoken word of a changed line, so a change is never told by color alone. */
const rowMarkers: Readonly<Record<ProposalDiffRowKind, { marker: string; spoken: string }>> = {
  Context: { marker: " ", spoken: "" },
  Removed: { marker: "−", spoken: "Removed: " },
  Added: { marker: "+", spoken: "Added: " },
};

/**
 * The changes a request retained, read for the selected request only (`agent.md` §2.5): the
 * proposal's review state, the core's note about the source, and for each file its changed
 * passages as numbered lines (removed and added lines marked), or the whole before and after
 * where the core could not compute a comparison. Reading previews the files against the current
 * source and decides nothing; acceptance belongs to the review surface. Read again when the
 * request's state changes.
 */
export function JobChanges({
  proposalId,
  state,
}: {
  proposalId: string;
  state: EditingJobState;
}): ReactElement {
  const key = `${proposalId}/${state}`;
  const [read, setRead] = useState<{
    key: string;
    detail: ProposalDetail | null;
    failure: string | null;
  } | null>(null);
  useEffect(() => {
    let current = true;
    previewProposal(proposalId).then(
      (detail) => {
        if (current) setRead({ key, detail, failure: null });
      },
      (error: unknown) => {
        if (current) setRead({ key, detail: null, failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [key, proposalId]);

  const shown = read?.key === key ? read : null;
  return (
    <section className="activity-changes" aria-label="Changes">
      <h4 className="activity-section-title">Changes</h4>
      {shown === null && <LoadingStatus>Loading changes…</LoadingStatus>}
      {shown !== null && shown.failure !== null && <InlineNotice>{shown.failure}</InlineNotice>}
      {shown !== null && shown.detail !== null && (
        <>
          <p className="activity-caption">{statusLabels[shown.detail.summary.status]}</p>
          {shown.detail.acceptance_diagnostic !== null && (
            <InlineNotice severity="information">{shown.detail.acceptance_diagnostic}</InlineNotice>
          )}
          {shown.detail.files.map((file) => (
            <ChangedFile key={file.relative_path} file={file} />
          ))}
          {shown.detail.files.length === 0 && <p className="activity-caption">No retained file changes</p>}
        </>
      )}
    </section>
  );
}

function ChangedFile({ file }: { file: ProposalFile }): ReactElement {
  return (
    <div className="activity-file">
      <p className="activity-file-path">
        <Icon name="document" size={12} />
        <span>{file.relative_path}</span>
      </p>
      {file.blocks.map((block) => (
        <div
          key={block.id}
          className="activity-diff"
          role="group"
          tabIndex={0}
          aria-label={`Changed lines of ${file.relative_path}`}
        >
          {block.rows.map((row, index) => (
            <DiffRow key={index} row={row} />
          ))}
        </div>
      ))}
      {file.blocks.length === 0 && file.before_source !== file.after_source && (
        <>
          <details className="activity-source">
            <summary>Before</summary>
            <pre tabIndex={0}>{file.before_source}</pre>
          </details>
          <details className="activity-source">
            <summary>After</summary>
            <pre tabIndex={0}>{file.after_source}</pre>
          </details>
        </>
      )}
    </div>
  );
}

function DiffRow({ row }: { row: ProposalDiffRow }): ReactElement {
  const { marker, spoken } = rowMarkers[row.kind];
  return (
    <div className="activity-diff-row" data-kind={row.kind}>
      <span className="activity-diff-number" aria-hidden="true">
        {row.before_line_number ?? ""}
      </span>
      <span className="activity-diff-number" aria-hidden="true">
        {row.after_line_number ?? ""}
      </span>
      <span className="activity-diff-marker" aria-hidden="true">
        {marker}
      </span>
      <span className="activity-diff-source">
        {spoken !== "" && <span className="ps-visually-hidden">{spoken}</span>}
        {row.source}
      </span>
    </div>
  );
}

import { type ReactElement, useEffect, useState } from "react";

import { Button, Icon, InlineNotice, LoadingStatus } from "../../components";
import type { EditingJobState, ProposalDetail, ProposalFile } from "../../generated/bindings";
import { previewProposal } from "../../ipc/editingActivity";
import { describeFailure } from "../../ipc/host";
import { FullReviewDialog } from "../review/FullReviewDialog";
import { ProposalDiffBlock } from "../review/ProposalDiff";
import { statusLabels } from "../review/reviewModel";
import { type ReviewState, useDiscussionReview } from "../review/useDiscussionReview";

/**
 * The changes a request retained, read for the selected request only (`agent.md` §2.5): the
 * proposal's review state, the core's note about the source, and for each file its changed
 * passages as numbered lines (removed and added lines marked), or the whole before and after
 * where the core could not compute a comparison. Reading previews the files against the current
 * source and decides nothing; Full review opens the suggestion's review, where it is accepted or
 * rejected. Read again when the request's state or the suggestion's review state changes.
 */
export function JobChanges({
  proposalId,
  conversationId,
  state,
}: {
  proposalId: string;
  /** The discussion the request came from, whose review holds the suggestion. */
  conversationId: string;
  state: EditingJobState;
}): ReactElement {
  const [reviewing, setReviewing] = useState(false);
  const review = useDiscussionReview(conversationId);
  const row = review.rows.find((candidate) => candidate.proposal_id === proposalId);
  const key = `${proposalId}/${state}/${row?.status ?? ""}/${row?.operation_status ?? ""}`;
  const [read, setRead] = useState<{
    proposalId: string;
    key: string;
    detail: ProposalDetail | null;
    failure: string | null;
  } | null>(null);
  useEffect(() => {
    let current = true;
    previewProposal(proposalId).then(
      (detail) => {
        if (current) setRead({ proposalId, key, detail, failure: null });
      },
      (error: unknown) => {
        if (current) setRead({ proposalId, key, detail: null, failure: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [key, proposalId]);

  // The last read of this suggestion stays shown while a changed review state is read again.
  const shown = read?.proposalId === proposalId ? read : null;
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
      <div>
        <Button
          size="small"
          onClick={() => {
            setReviewing(true);
          }}
        >
          Full review
        </Button>
      </div>
      {reviewing && (
        <JobFullReview
          proposalId={proposalId}
          state={review}
          onClose={() => {
            setReviewing(false);
          }}
        />
      )}
    </section>
  );
}

/** The full review of the request's suggestion, following its discussion's review while open. */
function JobFullReview({
  proposalId,
  state,
  onClose,
}: {
  proposalId: string;
  state: ReviewState;
  onClose: () => void;
}): ReactElement | null {
  if (state.review === null) return null;
  return <FullReviewDialog proposalId={proposalId} view={state} review={state.review} onClose={onClose} />;
}

function ChangedFile({ file }: { file: ProposalFile }): ReactElement {
  return (
    <div className="activity-file">
      <p className="activity-file-path">
        <Icon name="document" size={12} />
        <span>{file.relative_path}</span>
      </p>
      {file.blocks.map((block) => (
        <ProposalDiffBlock
          key={block.id}
          rows={block.rows}
          label={`Changed lines of ${file.relative_path}`}
        />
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

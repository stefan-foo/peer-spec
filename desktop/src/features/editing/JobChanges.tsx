import { type ReactElement, useEffect, useState } from "react";

import { Button, Icon, InlineNotice, LoadingStatus } from "../../components";
import { FullReviewDialog } from "../review/FullReviewDialog";
import { ProposalDiffBlock } from "../review/ProposalDiff";
import { entryKindLabel, type ReviewEntry, reviewEntries } from "../review/reviewEntries";
import { canOfferRevert, proposalStateLabel } from "../review/reviewModel";
import { RevertButton } from "../review/RevertButton";
import { useDiscussionReview } from "../review/useDiscussionReview";

/**
 * The changes a request retained, read for the selected request only (`agent.md` §2.5): the
 * proposal's review state, the core's note about the source, and for each file its changed
 * passages as numbered lines (removed and added lines marked), or the whole before and after
 * where the core could not compute a comparison. It shows the detail of the suggestion's
 * presentation, which the discussion's shared review reads (the preview against the current
 * source, or the retained evidence once decided) and reads again when the request's or the
 * suggestion's state changes; it decides nothing. Full review opens the suggestion's review, where
 * it is accepted or rejected.
 */
export function JobChanges({
  proposalId,
  conversationId,
}: {
  proposalId: string;
  /** The discussion the request came from, whose review holds the suggestion. */
  conversationId: string;
}): ReactElement {
  const [reviewing, setReviewing] = useState(false);
  const state = useDiscussionReview(conversationId);
  const { review } = state;
  useEffect(() => {
    review?.want(proposalId);
  }, [review, proposalId]);

  // The last presentation of this suggestion stays shown while a changed state is read again.
  const detail = state.presentations.get(proposalId)?.detail;
  const failure = state.readFailures.get(proposalId) ?? null;
  return (
    <section className="activity-changes" aria-label="Changes">
      <h4 className="activity-section-title">Changes</h4>
      {detail === undefined && failure === null && <LoadingStatus>Loading changes…</LoadingStatus>}
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      {detail !== undefined && (
        <>
          <p className="activity-caption">{proposalStateLabel(detail.summary)}</p>
          {detail.acceptance_diagnostic !== null && (
            <InlineNotice severity="information">{detail.acceptance_diagnostic}</InlineNotice>
          )}
          {reviewEntries(detail).map((entry) => (
            <ChangedFile key={entry.path} entry={entry} />
          ))}
          {detail.files.length === 0 && <p className="activity-caption">No retained file changes</p>}
        </>
      )}
      <div className="activity-changes-actions">
        <Button
          size="small"
          onClick={() => {
            setReviewing(true);
          }}
        >
          Full review
        </Button>
        {detail !== undefined && review !== null && canOfferRevert(detail.summary) && (
          <RevertButton summary={detail.summary} review={review} busy={state.deciding !== null} />
        )}
      </div>
      {reviewing && review !== null && (
        <FullReviewDialog
          proposalId={proposalId}
          view={state}
          review={review}
          onClose={() => {
            setReviewing(false);
          }}
        />
      )}
    </section>
  );
}

function ChangedFile({ entry }: { entry: ReviewEntry }): ReactElement {
  const { file } = entry;
  const kind = entryKindLabel(entry);
  const text =
    entry.kind === "Added" ? file.after_source : entry.kind === "Deleted" ? file.before_source : null;
  return (
    <div className="activity-file">
      <p className="activity-file-path">
        <Icon name="document" size={12} />
        <span>{entry.path}</span>
        {kind !== null && <span className="activity-file-kind">{kind}</span>}
      </p>
      {entry.kind === "Modified" &&
        file.blocks.map((block) => (
          <ProposalDiffBlock key={block.id} rows={block.rows} label={`Changed lines of ${entry.path}`} />
        ))}
      {text !== null && (
        <details className="activity-source">
          <summary>{entry.kind === "Added" ? "New text" : "Removed text"}</summary>
          <pre tabIndex={0}>{text}</pre>
        </details>
      )}
      {entry.kind === "Modified" && file.blocks.length === 0 && file.before_source !== file.after_source && (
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

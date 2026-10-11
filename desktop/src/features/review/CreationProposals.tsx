import { type ReactElement, useEffect, useState } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { CreationProposalSummary } from "../../generated/bindings";
import type { ThreadPresentation } from "../discussions/DiscussionThread";
import { creationProposer, creationStatusLabels, isDecidable, revisionNumbers } from "./creationModel";
import { CreationReviewDialog } from "./CreationReviewDialog";
import { type DiscussionCreations, useDiscussionCreations } from "./creationStore";
import { fileCount } from "./reviewModel";

/**
 * The creation proposals of one discussion (SPEC-014 T8, REQ-080.5): a one-line record per
 * proposal between the transcript and the composer, as the suggestions are (DESIGN.md 43), in
 * creation order. Each names the proposed specification, its revision, file count and state, and
 * opens the creation review. Pending is the one state that can be created or rejected; Superseded,
 * Rejected and Created stay as read-only history, also after the discussion moved into the
 * specification it created. Shows nothing while the discussion has none.
 */
export function CreationProposals({
  conversationId,
  presentation,
}: {
  conversationId: string;
  presentation: ThreadPresentation;
}): ReactElement | null {
  const view = useDiscussionCreations(conversationId);
  const [reviewing, setReviewing] = useState<string | null>(null);
  if (view.rows.length === 0 && view.loadFailure === null) return null;
  const revisions = revisionNumbers(view.rows);
  const shown = view.rows.find((row) => row.proposal_id === reviewing);
  return (
    <div
      className="proposal-suggestions creation-proposals"
      data-presentation={presentation}
      role="region"
      aria-label="Proposed specifications"
    >
      {view.loadFailure !== null && (
        <InlineNotice title="Couldn’t load the proposed specifications">{view.loadFailure}</InlineNotice>
      )}
      {view.rows.map((row) => (
        <CreationCard
          key={row.proposal_id}
          row={row}
          revision={revisions.get(row.proposal_id) ?? 1}
          files={view.details.get(row.proposal_id)?.files.length ?? null}
          readFailure={view.readFailures.get(row.proposal_id) ?? null}
          store={view.store}
          onReview={setReviewing}
        />
      ))}
      {shown !== undefined && (
        <CreationReviewDialog
          row={shown}
          revision={revisions.get(shown.proposal_id) ?? 1}
          view={view}
          store={view.store}
          onClose={() => {
            setReviewing(null);
          }}
        />
      )}
    </div>
  );
}

function CreationCard({
  row,
  revision,
  files,
  readFailure,
  store,
  onReview,
}: {
  row: CreationProposalSummary;
  revision: number;
  /** The number of proposed files once the detail is read. */
  files: number | null;
  readFailure: string | null;
  store: DiscussionCreations;
  onReview: (proposalId: string) => void;
}): ReactElement {
  const id = row.proposal_id;
  useEffect(() => {
    store.want(id);
  }, [store, id]);
  const status = creationStatusLabels[row.status];
  const proposer = creationProposer(row);
  const facts = [
    ...(proposer === null ? [] : [proposer]),
    `Revision ${String(revision)}`,
    ...(files === null ? [] : [fileCount(files)]),
    status,
  ];
  return (
    <section
      className="proposal-card creation-card"
      data-status={row.status}
      aria-label={`Proposed specification ${row.title}, ${status}`}
    >
      <div className="proposal-record">
        <Icon name="specification" size={12} />
        <span className="proposal-record-text creation-card-title" title={row.title}>
          {row.title}
        </span>
        <span className="proposal-secondary">{facts.join(" · ")}</span>
        <Button
          variant={isDecidable(row.status) ? "bordered" : "borderless"}
          onClick={() => {
            onReview(id);
          }}
        >
          {isDecidable(row.status) ? "Review" : "Show"}
        </Button>
      </div>
      {readFailure !== null && (
        <InlineNotice severity="warning" title="Couldn’t read the proposed files">
          {readFailure}
        </InlineNotice>
      )}
    </section>
  );
}

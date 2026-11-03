import type { ReactElement, ReactNode } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { canOfferRevert, decisionHelp, isDecided, needsRefresh } from "./reviewModel";
import { RevertButton } from "./RevertButton";
import type { DiscussionReview } from "./reviewStore";

/**
 * Where the decision buttons sit: `card` in the header of a change card (small controls: the
 * prominent Accept, Reject, Refresh only while the core says the preview is not current, then the
 * caller's `children`) or `toolbar` in the review page's toolbar (regular controls for the whole
 * change: Reject all, Refresh, the prominent Accept all, then the caller's `children`).
 */
export type DecisionLayout = "card" | "toolbar";

/**
 * Reject, Refresh and the prominent Accept of one suggestion, each enabled only as the core's
 * decisions for the displayed evidence say; the core revalidates every decision it receives. An
 * applied suggestion offers Undo instead (SPEC-016 REQ-107.3), enabled as the core's
 * revertibility says.
 */
export function DecisionButtons({
  presentation,
  review,
  busy,
  acceptUnavailable,
  layout,
  children,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  acceptUnavailable: string | null;
  layout: DecisionLayout;
  /** Quiet controls that end the row. */
  children?: ReactNode;
}): ReactElement {
  const { decisions } = presentation;
  const { summary } = presentation.detail;
  const id = summary.proposal_id;
  const card = layout === "card";
  const size = card ? "small" : "regular";
  if (isDecided(presentation)) {
    return (
      <div className="proposal-decisions">
        {canOfferRevert(summary) && (
          <RevertButton
            summary={summary}
            review={review}
            busy={busy}
            size={size}
            label={card ? "Undo" : "Undo all"}
          />
        )}
        {children}
      </div>
    );
  }
  const refresh = (
    <Button
      size={size}
      disabled={busy || decisions.refresh !== "Available"}
      title={decisionHelp(decisions.refresh, "Check current files and recalculate non-conflicting changes")}
      onClick={() => {
        void review.refreshPresentation(id);
      }}
    >
      Refresh
    </Button>
  );
  const reject = (
    <Button
      size={size}
      disabled={busy || decisions.reject !== "Available"}
      title={decisionHelp(decisions.reject, "Reject this suggestion without changing source files")}
      onClick={() => {
        void review.decide(presentation, { kind: "reject" });
      }}
    >
      {!card && <Icon name="close" size={14} />}
      {card ? "Reject" : "Reject all"}
    </Button>
  );
  const accept = (
    <Button
      size={size}
      variant="prominent"
      disabled={busy || decisions.accept_all !== "Available" || acceptUnavailable !== null}
      title={
        acceptUnavailable ??
        decisionHelp(
          decisions.accept_all,
          "Accept all remaining changes in this suggestion, across all files",
        )
      }
      onClick={() => {
        void review.decide(presentation, { kind: "acceptAll" });
      }}
    >
      {!card && <Icon name="check" size={14} />}
      {card ? "Accept" : "Accept all"}
    </Button>
  );
  return (
    <div className="proposal-decisions">
      {card ? (
        <>
          {accept}
          {reject}
          {needsRefresh(presentation) && refresh}
        </>
      ) : (
        <>
          {reject}
          {refresh}
          {accept}
        </>
      )}
      {children}
    </div>
  );
}

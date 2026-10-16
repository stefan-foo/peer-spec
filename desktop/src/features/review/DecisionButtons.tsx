import type { ReactElement, ReactNode } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { acceptAllLabel, canOfferRevert, decisionHelp, isDecided, needsRefresh } from "./reviewModel";
import { RevertButton } from "./RevertButton";
import type { DiscussionReview } from "./reviewStore";

/**
 * Where the decision buttons sit: `inline` under a suggestion in the transcript (one row of small
 * controls: the prominent Accept, Reject, Refresh only while the core says the preview is not
 * current, then the caller's `children` pushed to the right) or `footer` in the full review's
 * footer (regular controls in a row with the footer's other buttons, Refresh always).
 */
export type DecisionLayout = "inline" | "footer";

/**
 * Reject, Refresh and the prominent Accept all of one suggestion, each enabled only as the core's
 * decisions for the displayed evidence say; the core revalidates every decision it receives. An
 * accepted suggestion offers Revert instead (SPEC-016 REQ-107.3), enabled as the core's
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
  /** Quiet controls that end the `inline` row; ignored in the `footer`. */
  children?: ReactNode;
}): ReactElement {
  const { decisions } = presentation;
  const { summary } = presentation.detail;
  const id = summary.proposal_id;
  const inline = layout === "inline";
  if (isDecided(presentation)) {
    const revert = canOfferRevert(summary) ? (
      <RevertButton summary={summary} review={review} busy={busy} size={inline ? "small" : "regular"} />
    ) : null;
    if (!inline) return revert ?? <></>;
    return (
      <div className="proposal-decisions">
        {revert}
        <span className="proposal-decisions-spacer" />
        {children !== undefined && <span className="proposal-decisions-end">{children}</span>}
      </div>
    );
  }
  const size = inline ? "small" : "regular";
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
      {!inline && <Icon name="close" size={14} />}
      Reject
    </Button>
  );
  const acceptAll = (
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
      {!inline && <Icon name="check" size={14} />}
      {inline ? "Accept" : acceptAllLabel(presentation.detail)}
    </Button>
  );
  if (!inline) {
    return (
      <>
        {reject}
        {refresh}
        {acceptAll}
      </>
    );
  }
  return (
    <div className="proposal-decisions">
      {acceptAll}
      {reject}
      {needsRefresh(presentation) && refresh}
      <span className="proposal-decisions-spacer" />
      {/* The caller's controls stay together at the end, wrapping as one group in a narrow card. */}
      {children !== undefined && <span className="proposal-decisions-end">{children}</span>}
    </div>
  );
}

import type { ReactElement } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { acceptAllLabel, canOfferRevert, decisionHelp, isDecided } from "./reviewModel";
import { RevertButton } from "./RevertButton";
import type { DiscussionReview } from "./reviewStore";

/**
 * Where the decision buttons sit: `inline` under a suggestion in the transcript (small controls,
 * Refresh on the left, Reject and the prominent Accept all on the right) or `footer` in the full
 * review's footer (regular controls in a row with the footer's other buttons).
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
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  acceptUnavailable: string | null;
  layout: DecisionLayout;
}): ReactElement {
  const { decisions } = presentation;
  const { summary } = presentation.detail;
  const id = summary.proposal_id;
  const inline = layout === "inline";
  if (isDecided(presentation)) {
    if (!canOfferRevert(summary)) return <></>;
    const revert = (
      <RevertButton summary={summary} review={review} busy={busy} size={inline ? "small" : "regular"} />
    );
    return inline ? <div className="proposal-decisions">{revert}</div> : revert;
  }
  const size = inline ? "small" : "regular";
  const iconSize = inline ? 12 : 14;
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
      <Icon name="close" size={iconSize} />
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
      <Icon name="check" size={iconSize} />
      {acceptAllLabel(presentation.detail)}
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
      {refresh}
      <span className="proposal-decisions-spacer" />
      {reject}
      {acceptAll}
    </div>
  );
}

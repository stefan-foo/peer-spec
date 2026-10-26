import { type CSSProperties, type Ref, useState } from "react";

import { Button, Icon, InlineNotice, MenuButton, type MenuAction } from "../../components";
import type { AppliedResult, DesignResult } from "../../generated/bindings";
import { FullReviewDialog } from "../review/FullReviewDialog";
import { RevertButton } from "../review/RevertButton";
import { useDiscussionReview } from "../review/useDiscussionReview";
import { useResultDecisions } from "./useResultDecisions";

import "./ResultBar.css";

/** "1 more file", "2 more files". */
function moreFiles(count: number): string {
  return `${String(count)} more ${count === 1 ? "file" : "files"}`;
}

/** Why Keep reviews the change first, for its tooltip; `null` when Keep accepts at once. */
function keepReason(result: DesignResult): string | null {
  if (result.changed_since) return "The file changed since; review the refreshed change";
  if (result.other_files.length > 0) return `Also changes ${moreFiles(result.other_files.length)}`;
  return null;
}

/**
 * The small bar of a shown agent result at the request's first place (SPEC-024 REQ-229, D63): Keep,
 * Discard, Try again and Changes, and a menu of the older pending results of this screen, each
 * opening its change card. Keep accepts the whole proposal; when it changes other files or a file
 * changed since, Keep is "Keep…" and opens the full review first, titled "Keep the design and ‹n› more
 * files" (D35) or "Keep the refreshed change" (D54), whose Accept keeps it. Try again is off while
 * the agent still cooks the request, with the reason as its tooltip.
 */
export function ResultBar({
  result,
  older,
  stillCooking,
  titleOf,
  style,
  barRef,
  onChanges,
  onDecided,
}: {
  result: DesignResult;
  /** The screen's other pending results, newest first. */
  older: readonly DesignResult[];
  /** A turn of the result's discussion runs (a follow-up revises it). */
  stillCooking: boolean;
  /** The title of a discussion, for the older results' menu. */
  titleOf: (conversationId: string) => string;
  style: CSSProperties;
  barRef: Ref<HTMLDivElement>;
  /** Opens a discussion with its change card. */
  onChanges: (conversationId: string) => void;
  /** A decision was made here: the results are read again. */
  onDecided: () => void;
}) {
  const decisions = useResultDecisions(result, onDecided);
  const [moreOpen, setMoreOpen] = useState(false);
  const reason = keepReason(result);
  const decisionsOff = decisions.busy || !decisions.ready;
  const tryAgainReason = stillCooking ? "Your agent is still cooking" : null;
  const olderActions: MenuAction[] = older.map((other) => ({
    id: other.summary.proposal_id,
    label: titleOf(other.summary.conversation_id),
    onSelect: () => {
      onChanges(other.summary.conversation_id);
    },
  }));
  return (
    <>
      <div
        ref={barRef}
        className="design-result-bar"
        role="toolbar"
        aria-label="Your agent’s result"
        style={style}
      >
        <Button
          size="small"
          variant="prominent"
          disabled={decisions.busy || (reason === null && !decisions.ready)}
          title={reason ?? undefined}
          onClick={decisions.keep}
        >
          {reason === null ? "Keep" : "Keep…"}
        </Button>
        <Button size="small" disabled={decisionsOff} onClick={decisions.discard}>
          Discard
        </Button>
        <Button
          size="small"
          disabled={decisions.busy || tryAgainReason !== null}
          title={tryAgainReason ?? undefined}
          onClick={decisions.tryAgain}
        >
          Try again
        </Button>
        <Button
          size="small"
          variant="borderless"
          onClick={() => {
            onChanges(result.summary.conversation_id);
          }}
        >
          Changes
        </Button>
        {older.length > 0 && (
          <MenuButton
            label={`${String(older.length)} more ${older.length === 1 ? "result" : "results"}`}
            icon={<Icon name="more" size={14} />}
            size="small"
            open={moreOpen}
            onOpenChange={setMoreOpen}
            actions={[
              { kind: "header", label: `${String(older.length)} more ${older.length === 1 ? "result" : "results"}` },
              ...olderActions,
            ]}
          />
        )}
      </div>
      {decisions.failure !== null && (
        <div className="design-result-failure" style={style}>
          <InlineNotice title="Couldn’t decide the result" onDismiss={decisions.dismissFailure}>
            {decisions.failure}
          </InlineNotice>
        </div>
      )}
      {decisions.reviewOpen !== null && decisions.review !== null && (
        <FullReviewDialog
          proposalId={decisions.reviewOpen}
          review={decisions.review}
          view={decisions.state}
          title={
            result.other_files.length > 0
              ? `Keep the design and ${moreFiles(result.other_files.length)}`
              : "Keep the refreshed change"
          }
          onClose={decisions.closeReview}
        />
      )}
    </>
  );
}

/**
 * The bar of a request whose edits were applied automatically (REQ-229.6): "Applied by your agent"
 * with Revert (the existing revert of that proposal) and Changes. It shows until the next selection.
 */
export function AppliedBar({
  applied,
  style,
  barRef,
  onChanges,
}: {
  applied: AppliedResult;
  style: CSSProperties;
  barRef: Ref<HTMLDivElement>;
  onChanges: (conversationId: string) => void;
}) {
  const { review, deciding } = useDiscussionReview(applied.summary.conversation_id);
  return (
    <div ref={barRef} className="design-result-bar" role="toolbar" aria-label="Applied by your agent" style={style}>
      <span className="design-result-bar-text">Applied by your agent</span>
      {review !== null && <RevertButton summary={applied.summary} review={review} busy={deciding !== null} />}
      <Button
        size="small"
        variant="borderless"
        onClick={() => {
          onChanges(applied.summary.conversation_id);
        }}
      >
        Changes
      </Button>
    </div>
  );
}

/** The quiet "Cooking" marker at the first place of a request whose agent cooks (D66). */
export function CookingMarker({ style }: { style: CSSProperties }) {
  return (
    <span className="design-cooking" role="status" style={style}>
      <span className="design-cooking-spinner" aria-hidden="true" />
      Cooking
    </span>
  );
}

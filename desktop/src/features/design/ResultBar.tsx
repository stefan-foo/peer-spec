import { type CSSProperties, type KeyboardEvent, type Ref, useRef, useState } from "react";

import {
  Button,
  Icon,
  IconButton,
  InlineNotice,
  MenuButton,
  type MenuAction,
  SegmentedControl,
} from "../../components";
import type { AppliedResult, DesignResult } from "../../generated/bindings";
import { FullReviewDialog } from "../review/FullReviewDialog";
import { RevertButton } from "../review/RevertButton";
import { useDiscussionReview } from "../review/useDiscussionReview";
import { DesignPopover } from "./DesignPopover";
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

/** The sides a canvas result shows (REQ-238.2). */
const resultSides = [
  { value: "before", label: "Before" },
  { value: "after", label: "After" },
] as const;

/** How many alternatives a variation result holds (REQ-230.1). */
export const variationCount = 3;

/** The alternative `by` steps from `variant` (1–3), wrapping at both ends. */
export function steppedVariant(variant: number, by: number): number {
  return ((variant - 1 + by + variationCount) % variationCount) + 1;
}

/**
 * The ‹ n / 3 › control of a variation result (REQ-230.3): shows the previous or next alternative,
 * wrapping. With the focus on either button, ← and → do the same.
 */
function VariationFlip({ variant, onVariant }: { variant: number; onVariant: (variant: number) => void }) {
  const step = (by: number) => () => {
    onVariant(steppedVariant(variant, by));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLSpanElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    event.stopPropagation();
    step(event.key === "ArrowLeft" ? -1 : 1)();
  };
  return (
    <span className="design-result-flip" role="group" aria-label="Variations" onKeyDown={onKeyDown}>
      <IconButton size="small" label="Previous variation" icon={<Icon name="back" size={12} />} onClick={step(-1)} />
      <span className="design-result-flip-count" aria-live="polite">
        {`${String(variant)} / ${String(variationCount)}`}
      </span>
      <IconButton size="small" label="Next variation" icon={<Icon name="disclosure" size={12} />} onClick={step(1)} />
    </span>
  );
}

/**
 * The small bar of a shown agent result at the request's first place (SPEC-024 REQ-229, D63): Keep,
 * Discard, Try again and Changes, and a menu of the older pending results of this screen, each
 * opening its change card. Keep accepts the whole proposal; when it changes other files or a file
 * changed since, Keep is "Keep…" and opens the full review first, titled "Keep the design and ‹n› more
 * files" (D35) or "Keep the refreshed change" (D54), whose Accept keeps it. Try again is off while
 * the agent still cooks the request, with the reason as its tooltip; so are Keep and Keep this, and
 * Keep and Discard while the change is still loading. A variation result (REQ-230.3)
 * starts with ‹ n / 3 › to flip through the alternatives shown in place, and Keep this keeps the one
 * shown; a Variations request whose agent wrote no variations says "No variations found".
 */
export function ResultBar({
  result,
  older,
  stillCooking,
  variant,
  onVariant,
  titleOf,
  style,
  barRef,
  onChanges,
  onDecided,
  sides = null,
}: {
  result: DesignResult;
  /** The screen's other pending results, newest first. */
  older: readonly DesignResult[];
  /** A turn of the result's discussion runs (a follow-up revises it). */
  stillCooking: boolean;
  /** The alternative shown (1–3) of a variation result; `null` for any other result. */
  variant: number | null;
  /** Shows another alternative of a variation result. */
  onVariant: (variant: number) => void;
  /** The title of a discussion, for the older results' menu. */
  titleOf: (conversationId: string) => string;
  style: CSSProperties;
  barRef: Ref<HTMLDivElement>;
  /** Opens a discussion with its change card. */
  onChanges: (conversationId: string) => void;
  /** A decision was made here: the results are read again. */
  onDecided: () => void;
  /** The Before | After toggle of a result on a canvas (REQ-238, D63); `null` on a design. */
  sides?: { side: "before" | "after"; onSide: (side: "before" | "after") => void } | null;
}) {
  const decisions = useResultDecisions(result, onDecided, onChanges);
  const [moreOpen, setMoreOpen] = useState(false);
  const reason = keepReason(result);
  const decisionsOff = decisions.busy || !decisions.ready;
  const cookingReason = stillCooking ? "Your agent is still cooking" : null;
  const loadingReason = decisions.ready ? null : "Loading the change";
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
        {sides !== null && (
          <SegmentedControl
            label="Show"
            size="small"
            segments={resultSides}
            value={sides.side}
            onChange={sides.onSide}
          />
        )}
        {variant !== null && <VariationFlip variant={variant} onVariant={onVariant} />}
        {result.variation === "NoVariationsFound" && (
          <span className="design-result-bar-note">No variations found</span>
        )}
        {variant === null ? (
          <Button
            size="small"
            variant="prominent"
            disabled={decisions.busy || stillCooking || (reason === null && !decisions.ready)}
            title={cookingReason ?? (reason === null ? loadingReason : reason) ?? undefined}
            onClick={decisions.keep}
          >
            {reason === null ? "Keep" : "Keep…"}
          </Button>
        ) : (
          <Button
            size="small"
            variant="prominent"
            disabled={decisions.busy || stillCooking}
            title={cookingReason ?? reason ?? undefined}
            onClick={() => {
              decisions.keepVariation(variant);
            }}
          >
            {reason === null ? "Keep this" : "Keep this…"}
          </Button>
        )}
        <Button size="small" disabled={decisionsOff} title={loadingReason ?? undefined} onClick={decisions.discard}>
          Discard
        </Button>
        <Button
          size="small"
          disabled={decisions.busy || cookingReason !== null}
          title={cookingReason ?? undefined}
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
 * The design bar's "Applied" chip (SPEC-034 D6), shown while the agent's automatically applied
 * edits (REQ-229.6) can be reverted. Its popover has Revert (the existing revert of that proposal)
 * and Changes, which opens the discussion; its change card keeps both too. While the popover is
 * open (`open`) the design outlines what the agent changed.
 */
export function AppliedChip({
  applied,
  open,
  onOpenChange,
  onChanges,
}: {
  applied: AppliedResult;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChanges: (conversationId: string) => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const { review, deciding } = useDiscussionReview(applied.summary.conversation_id);
  return (
    <>
      <button
        ref={button}
        type="button"
        className="design-bar-text-button"
        title="Applied by your agent"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => {
          onOpenChange(!open);
        }}
      >
        <Icon name="check" size={14} />
        Applied
      </button>
      {open && (
        <DesignPopover
          label="Applied by your agent"
          anchor={button}
          align="start"
          onClose={() => {
            onOpenChange(false);
          }}
        >
          <div className="design-applied">
            <span className="design-applied-text">Applied by your agent</span>
            {review !== null && <RevertButton summary={applied.summary} review={review} busy={deciding !== null} />}
            <Button
              size="small"
              variant="borderless"
              onClick={() => {
                onOpenChange(false);
                onChanges(applied.summary.conversation_id);
              }}
            >
              Changes
            </Button>
          </div>
        </DesignPopover>
      )}
    </>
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

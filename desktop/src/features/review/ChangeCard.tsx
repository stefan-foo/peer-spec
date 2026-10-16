import { type ReactElement, useState } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { type ChangeCardFile, changeCardModel } from "./changeCardModel";
import { DecisionButtons } from "./DecisionButtons";
import { proposalStateLabel } from "./reviewModel";
import { ProposalDiffBlock } from "./ProposalDiff";
import type { DiscussionReview } from "./reviewStore";

/**
 * The change card of an agent change (SPEC-018 REQ-120, SPEC-020 D8). The header names the change
 * ("Changed 3 files", "+n −m" over all of them) and, for a change that was held or decided, its
 * state ("Held: large change", "Accepted"). Below it every changed file is a row with its own
 * "+n −m"; a click expands that file's lines directly under its row, in a box that scrolls on its
 * own, so a large change is never cut short. One action row follows: Accept, Reject, Refresh only
 * while the core's decisions say the preview is stale, and Open in review; an accepted change
 * offers Revert instead.
 *
 * It is a front for the existing review: its decisions are the review's own `DecisionButtons`,
 * enabled only as the core's decisions say; the core revalidates every decision. Without the
 * core's `may_decide` (a Viewer or Commenter of a joined specification) an outstanding card has no
 * Accept or Reject. `onCollapse` is set for an applied change, which may fold to one line again.
 */
export function ChangeCard({
  presentation,
  review,
  busy,
  acceptUnavailable,
  onOpenInReview,
  onCollapse,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  /** Why the core refused to accept this suggestion earlier, or `null`. */
  acceptUnavailable: string | null;
  onOpenInReview: () => void;
  /** Folds the card to its one-line form; `null` for a card that needs a decision (it never folds). */
  onCollapse: (() => void) | null;
}): ReactElement | null {
  const model = changeCardModel(presentation);
  // A single file with lines to show starts open: the card then reads like the change itself.
  const [open, setOpen] = useState<ReadonlySet<string>>(() => {
    const [only] = model?.files ?? [];
    return model?.files.length === 1 && only !== undefined && hasLines(only)
      ? new Set([only.path])
      : new Set();
  });
  if (model === null) return null;
  const { summary } = presentation.detail;
  const state = model.held ?? (summary.status === "Pending" ? null : proposalStateLabel(summary));
  const heading = (
    <>
      <span className="change-card-title">{model.title}</span>
      {state !== null && (
        <span className="proposal-secondary" data-held={model.held === null ? undefined : ""}>
          {state}
        </span>
      )}
      <Counts added={model.added} removed={model.removed} />
    </>
  );
  const openInReview = (
    <Button size="small" variant="borderless" onClick={onOpenInReview}>
      Open in review
    </Button>
  );
  return (
    <div className="change-card">
      {onCollapse === null ? (
        <div className="change-card-header">{heading}</div>
      ) : (
        <button type="button" className="change-card-header" aria-expanded="true" onClick={onCollapse}>
          <Icon name="disclosureExpanded" size={12} />
          {heading}
        </button>
      )}
      <ul className="change-card-files" aria-label="Changed files">
        {model.files.map((file) => {
          const expandable = hasLines(file);
          const expanded = expandable && open.has(file.path);
          return (
            <li key={file.path} className="change-card-file">
              <button
                type="button"
                className="change-card-file-row"
                aria-expanded={expandable ? expanded : undefined}
                disabled={!expandable}
                onClick={() => {
                  setOpen((current) => {
                    const next = new Set(current);
                    if (!next.delete(file.path)) next.add(file.path);
                    return next;
                  });
                }}
              >
                <span className="change-card-chevron">
                  {expandable && <Icon name={expanded ? "disclosureExpanded" : "disclosure"} size={12} />}
                </span>
                <span className="change-card-path" title={file.path}>
                  {file.path}
                </span>
                {file.kind !== null && (
                  <span className="proposal-secondary change-card-kind">{file.kind}</span>
                )}
                <Counts added={file.added} removed={file.removed} />
              </button>
              {expanded && <FileLines file={file} />}
            </li>
          );
        })}
      </ul>
      {presentation.may_decide || summary.status !== "Pending" ? (
        <DecisionButtons
          presentation={presentation}
          review={review}
          busy={busy}
          acceptUnavailable={acceptUnavailable}
          layout="inline"
        >
          {openInReview}
        </DecisionButtons>
      ) : (
        <div className="proposal-decisions">{openInReview}</div>
      )}
    </div>
  );
}

/** Whether a file has lines to expand: a modified file's rows, or the text of an added or deleted one. */
function hasLines(file: ChangeCardFile): boolean {
  return file.rows.length > 0 || file.text !== null;
}

/** The lines of one expanded file, in a box of bounded height that scrolls on its own. */
function FileLines({ file }: { file: ChangeCardFile }): ReactElement {
  if (file.text !== null) {
    const { change, source } = file.text;
    return (
      <pre
        className="proposal-source proposal-whole-file change-card-lines"
        data-change={change}
        tabIndex={0}
        aria-label={`${change === "Added" ? "New" : "Removed"} text of ${file.path}`}
      >
        {source}
      </pre>
    );
  }
  return <ProposalDiffBlock rows={file.rows} label={`Changes in ${file.path}`} />;
}

function Counts({ added, removed }: { added: number; removed: number }): ReactElement | null {
  if (added === 0 && removed === 0) return null;
  return (
    <span className="change-card-count" aria-label={`${String(added)} added, ${String(removed)} removed`}>
      +{added} −{removed}
    </span>
  );
}

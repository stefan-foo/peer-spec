import { type ReactElement, useMemo, useState } from "react";

import { Button, Icon } from "../../components";
import type { ProposalPresentation } from "../../generated/bindings";
import { ChangeCounts, ChangedFileName, KindMark } from "./ChangedFile";
import type { ChangeCardModel } from "./changeCardModel";
import { DecisionButtons } from "./DecisionButtons";
import { ModelChangesButton } from "./ModelChanges";
import { modelChangesView } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";

/** Folding of an applied change's card: whether it is one line now, and the click that turns it. */
export interface ChangeCardFold {
  folded: boolean;
  onToggle: () => void;
}

/** How many files a card lists before "N more". */
const listedFiles = 4;

/**
 * The change card of an agent change in the transcript (SPEC-018 REQ-120, SPEC-035 D8): one
 * compact card with a header ("3 files changed", "+n −m", and for a change that was held or
 * decided its state) and, on the right, the actions: Accept, Reject and Review for a suggestion
 * that waits, Undo and Review for an applied one. Below it one row per file (its icon, name and
 * dimmed folder, "+n −m", and a mark for an added, deleted or renamed file), the first four and
 * then "N more"; a click on a row opens the review on that file. The files an in-place turn changed
 * outside the specification come last as plain rows (name and mark, no lines): nothing of them is
 * reviewed or undone. A change of invariants or rules
 * adds one line that lists them in a popover (SPEC-031 D45).
 *
 * It is a front for the existing review: its decisions are the review's own `DecisionButtons`,
 * enabled only as the core's decisions say; the core revalidates every decision. Without the
 * core's `may_decide` (a Viewer or Commenter of a joined specification) an outstanding card has no
 * Accept or Reject. `fold` is set for an applied change, which folds to its header line.
 */
export function ChangeCard({
  model,
  presentation,
  review,
  busy,
  acceptUnavailable,
  onOpenInReview,
  fold,
}: {
  model: ChangeCardModel;
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  /** Why the core refused to accept this suggestion earlier, or `null`. */
  acceptUnavailable: string | null;
  /** Opens the review, on `path` when a file's row was clicked. */
  onOpenInReview: (path: string | null) => void;
  /** `null` for a card that needs a decision: it never folds. */
  fold: ChangeCardFold | null;
}): ReactElement {
  const [listedAll, setListedAll] = useState(false);
  const { summary } = presentation.detail;
  const modelChanges = useMemo(
    () => modelChangesView(presentation.detail.model_changes),
    [presentation.detail.model_changes],
  );
  const heading = <ChangeCardHeading model={model} />;
  if (fold?.folded === true) {
    return (
      <button
        type="button"
        className="change-card-header change-card-folded"
        aria-expanded="false"
        onClick={fold.onToggle}
      >
        <Icon name="disclosure" size={12} />
        {heading}
      </button>
    );
  }
  const files = listedAll ? model.files : model.files.slice(0, listedFiles);
  const hidden = model.files.length - files.length;
  const reviewButton = (
    <Button
      size="small"
      variant="borderless"
      onClick={() => {
        onOpenInReview(null);
      }}
    >
      Review
    </Button>
  );
  return (
    <div className="change-card">
      <div className="change-card-header">
        {fold === null ? (
          heading
        ) : (
          <button type="button" className="change-card-toggle" aria-expanded="true" onClick={fold.onToggle}>
            <Icon name="disclosureExpanded" size={12} />
            {heading}
          </button>
        )}
        {presentation.may_decide || summary.status !== "Pending" ? (
          <DecisionButtons
            presentation={presentation}
            review={review}
            busy={busy}
            acceptUnavailable={acceptUnavailable}
            layout="card"
          >
            {reviewButton}
          </DecisionButtons>
        ) : (
          <div className="proposal-decisions">{reviewButton}</div>
        )}
      </div>
      <ul className="change-card-files" aria-label="Changed files">
        {files.map((file) => (
          <li key={`${file.outside ? "outside" : "specification"}/${file.path}`}>
            {file.outside ? (
              <div className="change-card-file-row">
                <ChangedFileName path={file.path} />
                <KindMark kind={file.kind} />
              </div>
            ) : (
              <button
                type="button"
                className="change-card-file-row"
                onClick={() => {
                  onOpenInReview(file.path);
                }}
              >
                <ChangedFileName
                  path={file.path}
                  {...(typeof file.kind === "string" ? {} : { from: file.kind.Renamed.from })}
                />
                <KindMark kind={file.kind} />
                <ChangeCounts added={file.added} removed={file.removed} />
              </button>
            )}
          </li>
        ))}
      </ul>
      {hidden > 0 && (
        <button
          type="button"
          className="change-card-more"
          onClick={() => {
            setListedAll(true);
          }}
        >
          {hidden} more
        </button>
      )}
      {modelChanges !== null && <ModelChangesButton view={modelChanges} />}
    </div>
  );
}

/** The header line of a card, open or folded: its title, its counts and its state. */
function ChangeCardHeading({ model }: { model: ChangeCardModel }): ReactElement {
  return (
    <span className="change-card-heading">
      <span className="change-card-title">{model.title}</span>
      <ChangeCounts added={model.added} removed={model.removed} />
      {model.state !== null && (
        <span className="proposal-secondary" data-held={model.held ? "" : undefined}>
          {model.state}
        </span>
      )}
    </span>
  );
}

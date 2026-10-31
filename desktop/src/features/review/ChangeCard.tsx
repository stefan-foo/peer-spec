import { type ReactElement, useMemo, useState } from "react";

import { Button, Icon, SegmentedControl } from "../../components";
import type { DesignReviewScreen, DesignReviewViews, ProposalPresentation } from "../../generated/bindings";
import { RenderedReview, useReviewSize } from "../design/RenderedReview";
import { SizeControl } from "../design/SizeControl";
import { mayBeDesign, useDesignReviewScreens } from "../design/useDesignReviewScreens";
import { type ChangeCardFile, type ChangeCardModel, changeCardLines, hasLines } from "./changeCardModel";
import { DecisionButtons } from "./DecisionButtons";
import { ModelChangesButton } from "./ModelChanges";
import { ProposalDiffBlock } from "./ProposalDiff";
import { modelChangesView } from "./reviewModel";
import type { DiscussionReview } from "./reviewStore";
import { WholeFileText } from "./WholeFileText";

/** Folding of an applied change's card: whether it is one line now, and the click that turns it. */
export interface ChangeCardFold {
  folded: boolean;
  onToggle: () => void;
}

/**
 * The change card of an agent change (SPEC-018 REQ-120, SPEC-020 D8). The header names the change
 * ("Changed 3 files", "+n −m" over all of them) and, for a change that was held or decided, its
 * state ("Held: large change", "Accepted"). A change of one file shows that file's lines directly
 * under the header, since the title already names it; otherwise every changed file is a row with its
 * own "+n −m", and a click expands that file's lines directly under its row, in a box that scrolls
 * on its own, so a large change is never cut short. A change of invariants or rules adds one line
 * that lists them in a popover (SPEC-031 D45). One action row follows: Accept, Reject, Refresh
 * only while the core's decisions say the preview is stale, and Open in review; an accepted change
 * offers Revert instead.
 *
 * It is a front for the existing review: its decisions are the review's own `DecisionButtons`,
 * enabled only as the core's decisions say; the core revalidates every decision. Without the
 * core's `may_decide` (a Viewer or Commenter of a joined specification) an outstanding card has no
 * Accept or Reject. `fold` is set for an applied change, which folds to its header line.
 *
 * A design file's lines offer Rendered and Source (SPEC-024 REQ-186): Rendered, shown first, is the
 * design before and after the change at thumbnail size with its changed elements outlined; Source is
 * the file's lines as for any file. The large view is the full review's.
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
  onOpenInReview: () => void;
  /** `null` for a card that needs a decision: it never folds. */
  fold: ChangeCardFold | null;
}): ReactElement {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const { summary } = presentation.detail;
  const designs = useDesignReviewScreens(
    summary.proposal_id,
    fold?.folded !== true && model.files.some((file) => mayBeDesign(file.path)),
  );
  const [only] = model.files;
  const single = model.files.length === 1 ? (only ?? null) : null;
  // A held deletion already says "deletes a file"; the kind label would repeat it.
  const kind = model.heldReason === "DeletesFile" ? null : (single?.label ?? null);
  const heading = <ChangeCardHeading model={model} kind={kind} />;
  const modelChanges = useMemo(
    () => modelChangesView(presentation.detail.model_changes),
    [presentation.detail.model_changes],
  );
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
  const openInReview = (
    <Button size="small" variant="borderless" onClick={onOpenInReview}>
      Open in review
    </Button>
  );
  return (
    <div className="change-card">
      {fold === null ? (
        <div className="change-card-header">{heading}</div>
      ) : (
        <button type="button" className="change-card-header" aria-expanded="true" onClick={fold.onToggle}>
          <Icon name="disclosureExpanded" size={12} />
          {heading}
        </button>
      )}
      {single !== null ? (
        <CardFileLines file={single} presentation={presentation} designs={designs.views} />
      ) : (
        <ul className="change-card-files" aria-label="Changed files">
          {model.files.map((file) => {
            const expandable = hasLines(file) || screenOf(designs.views, file) !== null;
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
                  {file.label !== null && (
                    <span className="proposal-secondary change-card-kind">{file.label}</span>
                  )}
                  <Counts added={file.added} removed={file.removed} />
                </button>
                {expanded && (
                  <CardFileLines file={file} presentation={presentation} designs={designs.views} />
                )}
              </li>
            );
          })}
        </ul>
      )}
      {designs.failure !== null && (
        <p className="proposal-caption">Couldn’t show the designs rendered: {designs.failure}</p>
      )}
      {modelChanges !== null && <ModelChangesButton view={modelChanges} />}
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

/** The header line of a card, open or folded: its title, a single file's kind, its state and its counts. */
function ChangeCardHeading({ model, kind }: { model: ChangeCardModel; kind: string | null }): ReactElement {
  return (
    <>
      <span className="change-card-title">{model.title}</span>
      {kind !== null && <span className="proposal-secondary change-card-kind">{kind}</span>}
      {model.state !== null && (
        <span className="proposal-secondary" data-held={model.held ? "" : undefined}>
          {model.state}
        </span>
      )}
      <Counts added={model.added} removed={model.removed} />
    </>
  );
}

/** The design screen the core names for a card's file, or `null` (a rename's content is unchanged). */
function screenOf(designs: DesignReviewViews | null, file: ChangeCardFile): DesignReviewScreen | null {
  if (designs === null || typeof file.kind !== "string") return null;
  return (
    designs.screens.find((screen) => screen.relative_path === file.path && screen.kind === file.kind) ?? null
  );
}

/** What a shown file holds: a design's Rendered and Source, or the file's lines. */
function CardFileLines({
  file,
  presentation,
  designs,
}: {
  file: ChangeCardFile;
  presentation: ProposalPresentation;
  designs: DesignReviewViews | null;
}): ReactElement | null {
  const screen = screenOf(designs, file);
  if (screen === null || designs === null) return hasLines(file) ? <FileLines file={file} /> : null;
  return (
    <DesignFileLines
      file={file}
      screen={screen}
      proposalId={presentation.detail.summary.proposal_id}
      specificationId={designs.specification_id}
    />
  );
}

/** A design file in a card: Rendered (thumbnails before and after, at a size) or Source (its lines). */
function DesignFileLines({
  file,
  screen,
  proposalId,
  specificationId,
}: {
  file: ChangeCardFile;
  screen: DesignReviewScreen;
  proposalId: string;
  specificationId: string;
}): ReactElement {
  const [display, setDisplay] = useState<"rendered" | "source">("rendered");
  const { size, setSize, declare } = useReviewSize(specificationId, screen.relative_path);
  const source = hasLines(file);
  const shown = source ? display : "rendered";
  return (
    <div className="change-card-design">
      <div className="rendered-review-controls">
        {source && (
          <SegmentedControl
            size="small"
            label={`Display of ${file.path}`}
            segments={[
              { value: "rendered", label: "Rendered" },
              { value: "source", label: "Source" },
            ]}
            value={shown}
            onChange={setDisplay}
          />
        )}
        {shown === "rendered" && <SizeControl size={size} scale={1} compact onChange={setSize} />}
      </div>
      {shown === "rendered" ? (
        <RenderedReview
          proposalId={proposalId}
          specificationId={specificationId}
          screen={screen}
          size={size}
          compact
          onDeclaredWidth={declare}
        />
      ) : (
        <FileLines file={file} />
      )}
    </div>
  );
}

/** The lines of one shown file, in a box of bounded height that scrolls on its own. */
function FileLines({ file }: { file: ChangeCardFile }): ReactElement | null {
  const lines = changeCardLines(file);
  if (lines === null) return null;
  if ("text" in lines)
    return (
      <WholeFileText
        change={lines.text.change}
        path={file.path}
        source={lines.text.source}
        className="change-card-lines"
      />
    );
  return <ProposalDiffBlock rows={lines.rows} label={`Changes in ${file.path}`} />;
}

/** "+n −m" with its spoken form; nothing for a change without lines. */
function Counts({ added, removed }: { added: number; removed: number }): ReactElement | null {
  if (added === 0 && removed === 0) return null;
  return (
    <span className="change-card-count" aria-label={`${String(added)} added, ${String(removed)} removed`}>
      <span className="change-card-added" aria-hidden="true">
        +{added}
      </span>{" "}
      <span className="change-card-removed" aria-hidden="true">
        −{removed}
      </span>
    </span>
  );
}

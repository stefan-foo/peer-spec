import { type ReactElement, useEffect, useState } from "react";

import {
  Button,
  Icon,
  type IconName,
  IconButton,
  LoadingStatus,
  ModalDialog,
  PopUpButton,
  SegmentedControl,
} from "../../components";
import type { DesignReviewScreen, ProposalPresentation, ProposalStatus } from "../../generated/bindings";
import { RenderedReview, useReviewSize } from "../design/RenderedReview";
import { SizeControl } from "../design/SizeControl";
import { mayBeDesign, useDesignReviewScreens } from "../design/useDesignReviewScreens";
import { passageId } from "./inlineReviewModel";
import { entryLabel, reviewEntries } from "./reviewEntries";
import { decodeCurrentFile, fileCount, isDecided, modelChangesView, proposalStateLabel } from "./reviewModel";
import { DecisionButtons } from "./DecisionButtons";
import { ModelChangesDisclosure } from "./ModelChanges";
import { useReviewNavigation } from "./ReviewNavigation";
import type { DiscussionReview, ReviewView } from "./reviewStore";
import { SuggestionNotices } from "./SuggestionCard";
import { SuggestionFile } from "./SuggestionFile";
import { SuggestionFailure, SuggestionUnavailable } from "./SuggestionStatus";

/**
 * What the content area shows; the source a decision sends never depends on it. A design file
 * also offers its rendered before and after (SPEC-024 REQ-186), shown first.
 */
type Display = "rendered" | "changes" | "before" | "after" | "current";

const statusIcons: Readonly<Record<ProposalStatus, IconName>> = {
  Pending: "unavailable",
  Accepted: "selected",
  Rejected: "clear",
  Conflicted: "warning",
};

/** The full review's text size: 13 by default, 10 to 28 in steps of 1, as in the native window. */
const defaultFontSize = 13;
const minimumFontSize = 10;
const maximumFontSize = 28;

/** The part of a proposal identity the header shows. */
const shownIdentityCharacters = 8;

/**
 * The full review of one suggestion (`ProposalReviewView`, `conversations-review.md` §11.4), as a
 * modal panel of 880 x 680 at most: the state, file count, "Revised suggestion" for a
 * reconciliation's successor and the short identity; the rationale; a file pop-up, the view
 * (Changes, Before, After, Current when the core retained a current file) and zoom; the content;
 * the notes; and, while undecided, Reject, Refresh and Accept all. It cannot close while a decision
 * is in flight. Selection returns to the first file and its first view when the suggestion changes.
 * For a design file the view adds Rendered (side by side, with its size instead of zoom); Changes is
 * its source with the per-block decisions. A caller may name the decision it opened for in the title.
 */
export function FullReviewDialog({
  proposalId,
  view,
  review,
  title = "Suggested changes",
  onClose,
}: {
  proposalId: string;
  view: ReviewView;
  review: DiscussionReview;
  title?: string;
  onClose: () => void;
}): ReactElement {
  const presentation = view.presentations.get(proposalId);
  const readFailure = view.readFailures.get(proposalId) ?? null;
  useEffect(() => {
    review.want(proposalId);
  }, [review, proposalId]);
  const busy = view.deciding !== null;
  const failure = view.failure?.proposalId === proposalId ? view.failure.message : null;

  return (
    <ModalDialog
      title={title}
      onCancel={onClose}
      busy={busy}
      dismissOnOutsidePress
      className="proposal-review"
    >
      <div className="proposal-review-body">
        {presentation === undefined && (
          <SuggestionUnavailable
            proposalId={proposalId}
            review={review}
            readFailure={readFailure}
            busy={busy}
            size="regular"
          />
        )}
        {presentation !== undefined && (
          <ReviewContent
            presentation={presentation}
            review={review}
            busy={busy}
            acceptUnavailable={view.acceptUnavailable.get(proposalId) ?? null}
            onClose={onClose}
          />
        )}
        {failure !== null && <SuggestionFailure message={failure} review={review} />}
      </div>
      <div className="proposal-review-footer">
        {busy && <LoadingStatus>Deciding…</LoadingStatus>}
        <span className="proposal-decisions-spacer" />
        {presentation !== undefined && (
          <DecisionButtons
            presentation={presentation}
            review={review}
            busy={busy}
            acceptUnavailable={view.acceptUnavailable.get(proposalId) ?? null}
            layout="footer"
          />
        )}
        <Button disabled={busy} onClick={onClose}>
          Close
        </Button>
      </div>
    </ModalDialog>
  );
}

function ReviewContent({
  presentation,
  review,
  busy,
  acceptUnavailable,
  onClose,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  acceptUnavailable: string | null;
  onClose: () => void;
}): ReactElement {
  const navigation = useReviewNavigation();
  const { detail } = presentation;
  const { summary } = detail;
  const entries = reviewEntries(detail);
  const modelChanges = modelChangesView(detail.model_changes);
  const paths = entries.map((entry) => entry.path);
  const designs = useDesignReviewScreens(summary.proposal_id, paths.some(mayBeDesign));
  const designSpecificationId = designs.views?.specification_id ?? summary.specification_id;
  // Rendered when the file is a design, else Changes: the first view of a file.
  const [selection, setSelection] = useState<{ proposalId: string; path: string; display: Display | null }>({
    proposalId: summary.proposal_id,
    path: paths[0] ?? "",
    display: null,
  });
  const [fontSize, setFontSize] = useState(defaultFontSize);
  // Another suggestion, or a file that is no longer part of it, starts again at the first file.
  const current =
    selection.proposalId === summary.proposal_id && paths.includes(selection.path)
      ? selection
      : { proposalId: summary.proposal_id, path: paths[0] ?? "", display: null };
  const entry = entries.find((candidate) => candidate.path === current.path);
  const renderedSize = useReviewSize(designSpecificationId, current.path);
  const file = entry?.file;
  const currentFile = detail.current_files.find((candidate) => candidate.relative_path === current.path);
  // A side the file lacks (an added file's before, a deleted file's after) has no view.
  const placed = isDecided(presentation)
    ? []
    : presentation.files.flatMap((candidate) => {
        const passage = "Placed" in candidate.placement ? candidate.placement.Placed.passages[0] : undefined;
        return passage === undefined ? [] : [{ path: candidate.relative_path, blockId: passage.block_id }];
      });
  const target = placed.find((candidate) => candidate.path === current.path) ?? placed[0];
  const showInDocument =
    navigation?.canOpenDocument === true && target !== undefined
      ? () => {
          navigation.show(
            summary.specification_id,
            target.path,
            passageId(summary.proposal_id, target.path, target.blockId),
          );
          onClose();
        }
      : null;
  const screen: DesignReviewScreen | null =
    entry === undefined || designs.views === null
      ? null
      : (designs.views.screens.find(
          (candidate) => candidate.relative_path === entry.path && candidate.kind === entry.kind,
        ) ?? null);
  const segments: { value: Display; label: string }[] = [
    ...(screen === null ? [] : [{ value: "rendered" as const, label: "Rendered" }]),
    { value: "changes", label: "Changes" },
    ...(file?.before_source == null ? [] : [{ value: "before" as const, label: "Before" }]),
    ...(file?.after_source == null ? [] : [{ value: "after" as const, label: "After" }]),
    ...(currentFile === undefined ? [] : [{ value: "current" as const, label: "Current" }]),
  ];
  const display: Display = segments.some((segment) => segment.value === current.display)
    ? (current.display ?? "changes")
    : screen !== null
      ? "rendered"
      : "changes";

  return (
    <>
      <div className="proposal-review-header">
        <h3 className="proposal-review-title">
          <Icon name={statusIcons[summary.status]} size={16} />
          {proposalStateLabel(summary)}
        </h3>
        {entries.length > 1 && <span className="proposal-caption">{fileCount(entries.length)}</span>}
        <span className="proposal-decisions-spacer" />
        {summary.predecessor_id !== null && <span className="proposal-caption">Revised suggestion</span>}
        <span className="proposal-review-id">{summary.proposal_id.slice(0, shownIdentityCharacters)}</span>
      </div>
      <p className="proposal-review-rationale" title={summary.rationale}>
        {summary.rationale}
      </p>
      {modelChanges !== null && <ModelChangesDisclosure view={modelChanges} />}
      <div className="proposal-review-selectors">
        {paths.length > 0 && (
          <PopUpButton
            label="File"
            options={entries.map((candidate) => ({ value: candidate.path, label: entryLabel(candidate) }))}
            value={current.path}
            onChange={(path) => {
              setSelection({ ...current, path, display: null });
            }}
          />
        )}
        <SegmentedControl
          label="View"
          segments={segments}
          value={display}
          onChange={(value) => {
            setSelection({ ...current, display: value });
          }}
        />
        {/* Leaves the dialog for the document, where the pending change is marked while it is
            reviewed (SPEC-020 D8); it is not a view of the dialog. */}
        {showInDocument !== null && (
          <Button size="small" onClick={showInDocument}>
            In document
          </Button>
        )}
        {display === "rendered" ? (
          <SizeControl size={renderedSize.size} scale={1} compact onChange={renderedSize.setSize} />
        ) : (
          <>
            <IconButton
              label="Zoom out"
              icon={<Icon name="zoomOut" size={14} />}
              disabled={fontSize <= minimumFontSize}
              onClick={() => {
                setFontSize((size) => Math.max(minimumFontSize, size - 1));
              }}
            />
            <IconButton
              label="Zoom in"
              icon={<Icon name="zoomIn" size={14} />}
              disabled={fontSize >= maximumFontSize}
              onClick={() => {
                setFontSize((size) => Math.min(maximumFontSize, size + 1));
              }}
            />
          </>
        )}
      </div>
      <div className="proposal-review-content">
        {designs.failure !== null && (
          <p className="proposal-caption">Couldn’t show the designs rendered: {designs.failure}</p>
        )}
        {display === "rendered" && screen !== null && (
          <RenderedReview
            key={`${summary.proposal_id}:${screen.relative_path}`}
            proposalId={summary.proposal_id}
            specificationId={designSpecificationId}
            screen={screen}
            size={renderedSize.size}
            compact={false}
            onDeclaredWidth={renderedSize.declare}
          />
        )}
        {entry !== undefined && display === "changes" && (
          <SuggestionFile
            entry={entry}
            presentation={presentation}
            review={review}
            showsDecisions={!isDecided(presentation)}
            acceptUnavailable={acceptUnavailable}
            busy={busy}
            fontSize={fontSize}
          />
        )}
        {file?.before_source != null && display === "before" && (
          <ExactSource source={file.before_source} fontSize={fontSize} />
        )}
        {file?.after_source != null && display === "after" && (
          <ExactSource source={file.after_source} fontSize={fontSize} />
        )}
        {display === "current" && currentFile !== undefined && (
          <CurrentSource bytes={currentFile.bytes} fontSize={fontSize} />
        )}
      </div>
      <SuggestionNotices
        detail={detail}
        diagnostic={summary.diagnostic}
        acceptUnavailable={acceptUnavailable}
        mayContainRejected={presentation.may_contain_rejected !== null}
      />
    </>
  );
}

function ExactSource({ source, fontSize }: { source: string; fontSize: number }): ReactElement {
  return (
    <pre className="proposal-source" tabIndex={0} style={{ fontSize }}>
      {source}
    </pre>
  );
}

/** The current file the core retained with a conflict: its exact text, or why it cannot be shown. */
function CurrentSource({ bytes, fontSize }: { bytes: number[] | null; fontSize: number }): ReactElement {
  if (bytes === null) {
    return (
      <div className="proposal-unavailable">
        <h3>No current file</h3>
        <p className="proposal-caption">The file was absent when the conflict was recorded.</p>
      </div>
    );
  }
  const text = decodeCurrentFile(bytes);
  if (text === null) {
    return (
      <div className="proposal-unavailable">
        <h3>Current file is not UTF-8</h3>
        <p className="proposal-caption">
          The original bytes are retained. This text view cannot decode them.
        </p>
      </div>
    );
  }
  return <ExactSource source={text} fontSize={fontSize} />;
}

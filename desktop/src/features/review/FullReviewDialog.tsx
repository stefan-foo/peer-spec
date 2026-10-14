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
import type { ProposalPresentation, ProposalStatus } from "../../generated/bindings";
import { decodeCurrentFile, fileCount, isDecided, statusLabels } from "./reviewModel";
import { DecisionButtons } from "./DecisionButtons";
import type { DiscussionReview, ReviewView } from "./reviewStore";
import { SuggestionNotices } from "./SuggestionCard";
import { SuggestionFile } from "./SuggestionFile";
import { SuggestionFailure, SuggestionUnavailable } from "./SuggestionStatus";

/** What the content area shows; the source a decision sends never depends on it. */
type Display = "changes" | "before" | "after" | "current";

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
 * is in flight. Selection returns to the first file and Changes when the suggestion changes.
 */
export function FullReviewDialog({
  proposalId,
  view,
  review,
  onClose,
}: {
  proposalId: string;
  view: ReviewView;
  review: DiscussionReview;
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
      title="Suggested changes"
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
          />
        )}
        {failure !== null && <SuggestionFailure message={failure} review={review} />}
      </div>
      <div className="proposal-review-footer">
        {busy && <LoadingStatus>Deciding…</LoadingStatus>}
        <span className="proposal-decisions-spacer" />
        {presentation !== undefined && !isDecided(presentation) && (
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
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  acceptUnavailable: string | null;
}): ReactElement {
  const { detail } = presentation;
  const { summary } = detail;
  const paths = detail.files.map((file) => file.relative_path);
  const [selection, setSelection] = useState<{ proposalId: string; path: string; display: Display }>({
    proposalId: summary.proposal_id,
    path: paths[0] ?? "",
    display: "changes",
  });
  const [fontSize, setFontSize] = useState(defaultFontSize);
  // Another suggestion, or a file that is no longer part of it, starts again at the first file.
  const current =
    selection.proposalId === summary.proposal_id && paths.includes(selection.path)
      ? selection
      : { proposalId: summary.proposal_id, path: paths[0] ?? "", display: "changes" as const };
  const file = detail.files.find((candidate) => candidate.relative_path === current.path);
  const currentFile = detail.current_files.find((candidate) => candidate.relative_path === current.path);
  const display: Display =
    current.display === "current" && currentFile === undefined ? "changes" : current.display;
  const segments: { value: Display; label: string }[] = [
    { value: "changes", label: "Changes" },
    { value: "before", label: "Before" },
    { value: "after", label: "After" },
    ...(currentFile === undefined ? [] : [{ value: "current" as const, label: "Current" }]),
  ];

  return (
    <>
      <div className="proposal-review-header">
        <h3 className="proposal-review-title">
          <Icon name={statusIcons[summary.status]} size={16} />
          {statusLabels[summary.status]}
        </h3>
        {detail.files.length > 1 && (
          <span className="proposal-caption">{fileCount(detail.files.length)}</span>
        )}
        <span className="proposal-decisions-spacer" />
        {summary.predecessor_id !== null && <span className="proposal-caption">Revised suggestion</span>}
        <span className="proposal-review-id">{summary.proposal_id.slice(0, shownIdentityCharacters)}</span>
      </div>
      <p className="proposal-review-rationale" title={summary.rationale}>
        {summary.rationale}
      </p>
      <div className="proposal-review-selectors">
        {paths.length > 0 && (
          <PopUpButton
            label="File"
            options={paths.map((path) => ({ value: path, label: path }))}
            value={current.path}
            onChange={(path) => {
              setSelection({ ...current, path });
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
      </div>
      <div className="proposal-review-content">
        {file !== undefined && display === "changes" && (
          <SuggestionFile
            file={file}
            presentation={presentation}
            review={review}
            showsDecisions={!isDecided(presentation)}
            acceptUnavailable={acceptUnavailable}
            busy={busy}
            fontSize={fontSize}
          />
        )}
        {file !== undefined && display === "before" && (
          <ExactSource source={file.before_source} fontSize={fontSize} />
        )}
        {file !== undefined && display === "after" && (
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

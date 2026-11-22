import { type KeyboardEvent, type ReactElement, useEffect, useRef, useState } from "react";

import {
  Button,
  Icon,
  type IconName,
  IconButton,
  LoadingStatus,
  ModalDialog,
  SegmentedControl,
  SelectableList,
} from "../../components";
import { pluralize } from "../../components/pluralize";
import type { DesignReviewScreen, ProposalPresentation, ProposalStatus } from "../../generated/bindings";
import { RenderedReview, useReviewSize } from "../design/RenderedReview";
import { SizeControl } from "../design/SizeControl";
import { mayBeDesign, useDesignReviewScreens } from "../design/useDesignReviewScreens";
import type { DiffLayout } from "./ChangeDiff";
import { outsideKind } from "./changeCardModel";
import { ChangeCounts, ChangedFileName, KindMark } from "./ChangedFile";
import { DecisionButtons } from "./DecisionButtons";
import { ExtensionPreview } from "./ExtensionPreview";
import { previewSides, previewViewer, useReviewViewers } from "./extensionPreviewModel";
import { passageId } from "./inlineReviewModel";
import { ModelChangesDisclosure } from "./ModelChanges";
import {
  type ReviewEntry,
  isWholeFile,
  overviewCounts,
  reviewChanges,
  reviewEntries,
  wholeFileBlockId,
} from "./reviewEntries";
import { decodeCurrentFile, isDecided, modelChangesView, proposalStateLabel } from "./reviewModel";
import { useReviewNavigation } from "./ReviewNavigation";
import type { DiscussionReview, ReviewView } from "./reviewStore";
import { SuggestionNotices } from "./SuggestionCard";
import { AcceptBlockButton, SuggestionFile } from "./SuggestionFile";
import { UndoQuestionDialog } from "./UndoQuestionDialog";
import { SuggestionFailure, SuggestionUnavailable } from "./SuggestionStatus";

/**
 * What the content area shows; the source a decision sends never depends on it. A design file
 * also offers its before and after rendered (SPEC-024 REQ-186, SPEC-035 D8), shown first. A file an
 * extension draws offers its before and after in the extension's viewer (SPEC-035 T14) too; the
 * text diff stays its first view.
 */
type Display = "preview" | "changes" | "before" | "after" | "current";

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

/**
 * The review page of one suggestion (`ProposalReviewView`, `conversations-review.md` §11.4,
 * SPEC-035 D8), as a modal panel of 1080 x 720 at most. The toolbar names the state and what changed
 * ("3 files changed", "+n −m", what is left to review) and carries the whole-change actions (Reject
 * all, Refresh, Accept all, or Undo all once applied) and Close; below it the rationale and, beside
 * each other, the file list and the shown file. The file list has the files with their counts and
 * marks, and the arrow keys move between them; the shown file has a header (its name, counts,
 * Accept for an added, deleted or renamed file, In document), the view (Preview for a design,
 * Changes, Before, After, Current when the core retained a current file), unified or side by side
 * and zoom, and the content (the extension's own viewer in Preview for a file an extension draws). `[` and `]` (or `K` and `J`) step to the previous and next change,
 * across files. It cannot close while a decision is in flight. Selection starts at `initialPath`
 * (the file whose row was clicked) or the first file and returns to the first file when the
 * suggestion changes. A caller may name the decision it opened for in the title.
 */
export function FullReviewDialog({
  proposalId,
  view,
  review,
  title,
  initialPath = null,
  onUndoFile,
  onClose,
}: {
  proposalId: string;
  view: ReviewView;
  review: DiscussionReview;
  /** Defaults to "Changes during this turn" for an in-place snapshot comparison, else "Suggested changes". */
  title?: string;
  /** The file to show first; the first file when `null` or not part of the suggestion. */
  initialPath?: string | null;
  /**
   * Undo of one file of an applied change. A change the agent made in place (SPEC-035 D5) gets
   * the core's per-file Undo without it; other changes show no per-file Undo unless a caller
   * passes one.
   */
  onUndoFile?: ((path: string) => void) | undefined;
  onClose: () => void;
}): ReactElement {
  const presentation = view.presentations.get(proposalId);
  const readFailure = view.readFailures.get(proposalId) ?? null;
  useEffect(() => {
    review.want(proposalId);
  }, [review, proposalId]);
  const busy = view.deciding !== null;
  // A turn that changed only files outside the specification has no diff to show: the dialog is its file list.
  const filesOnly = presentation !== undefined && reviewEntries(presentation.detail).length === 0;
  const failure = view.failure?.proposalId === proposalId ? view.failure.message : null;

  return (
    <ModalDialog
      title={
        title ??
        (presentation?.detail.summary.applied_in_place === true ? "Changes during this turn" : "Suggested changes")
      }
      onCancel={onClose}
      busy={busy}
      dismissOnOutsidePress
      className={filesOnly ? "proposal-review proposal-review-files-only" : "proposal-review"}
    >
      {presentation === undefined ? (
        <>
          <div className="proposal-review-toolbar">
            <span className="proposal-decisions-spacer" />
            <Button disabled={busy} onClick={onClose}>
              Close
            </Button>
          </div>
          <div className="proposal-review-body">
            <SuggestionUnavailable
              proposalId={proposalId}
              review={review}
              readFailure={readFailure}
              busy={busy}
              size="regular"
            />
          </div>
        </>
      ) : (
        <ReviewContent
          presentation={presentation}
          review={review}
          busy={busy}
          acceptUnavailable={view.acceptUnavailable.get(proposalId) ?? null}
          failure={failure}
          initialPath={initialPath}
          onUndoFile={onUndoFile}
          onClose={onClose}
        />
      )}
    </ModalDialog>
  );
}

/** The path of the file to show first. */
function firstPath(paths: readonly string[], initialPath: string | null): string {
  return initialPath !== null && paths.includes(initialPath) ? initialPath : (paths[0] ?? "");
}

function ReviewContent({
  presentation,
  review,
  busy,
  acceptUnavailable,
  failure,
  initialPath,
  onUndoFile,
  onClose,
}: {
  presentation: ProposalPresentation;
  review: DiscussionReview;
  busy: boolean;
  acceptUnavailable: string | null;
  failure: string | null;
  initialPath: string | null;
  onUndoFile: ((path: string) => void) | undefined;
  onClose: () => void;
}): ReactElement {
  const navigation = useReviewNavigation();
  const { detail } = presentation;
  const { summary } = detail;
  const entries = reviewEntries(detail);
  const modelChanges = modelChangesView(detail.model_changes);
  const paths = entries.map((entry) => entry.path);
  const counts = overviewCounts(presentation);
  const changes = reviewChanges(entries);
  const decided = isDecided(presentation);
  const designs = useDesignReviewScreens(summary.proposal_id, paths.some(mayBeDesign));
  const viewers = useReviewViewers(summary.proposal_id);
  const designSpecificationId = designs.views?.specification_id ?? summary.specification_id;
  // Preview when the file is a design, else Changes: the first view of a file.
  const [selection, setSelection] = useState<{
    proposalId: string;
    path: string;
    display: Display | null;
    /** The block the keyboard stepped to. */
    activeBlockId: string | null;
  }>({
    proposalId: summary.proposal_id,
    path: firstPath(paths, initialPath),
    display: null,
    activeBlockId: null,
  });
  const [fontSize, setFontSize] = useState(defaultFontSize);
  const [layout, setLayout] = useState<DiffLayout>("unified");
  // Another suggestion, or a file that is no longer part of it, starts again at the first file.
  const current =
    selection.proposalId === summary.proposal_id && paths.includes(selection.path)
      ? selection
      : {
          proposalId: summary.proposal_id,
          path: firstPath(paths, initialPath),
          display: null,
          activeBlockId: null,
        };
  const entry = entries.find((candidate) => candidate.path === current.path);
  const renderedSize = useReviewSize(designSpecificationId, current.path);
  const file = entry?.file;
  const currentFile = detail.current_files.find((candidate) => candidate.relative_path === current.path);
  // A side the file lacks (an added file's before, a deleted file's after) has no view.
  const placed = decided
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
  // A file an extension draws; a design is drawn by its own rendered review.
  const extensionViewer = screen === null ? previewViewer(viewers, current.path) : null;
  const extensionSides = file === undefined || extensionViewer === null ? [] : previewSides(file);
  const hasExtensionPreview = extensionViewer !== null && extensionSides.length > 0;
  const segments: { value: Display; label: string }[] = [
    ...(screen === null && !hasExtensionPreview ? [] : [{ value: "preview" as const, label: "Preview" }]),
    { value: "changes", label: "Changes" },
    ...(file?.before_source == null ? [] : [{ value: "before" as const, label: "Before" }]),
    ...(file?.after_source == null ? [] : [{ value: "after" as const, label: "After" }]),
    ...(currentFile === undefined ? [] : [{ value: "current" as const, label: "Current" }]),
  ];
  const display: Display = segments.some((segment) => segment.value === current.display)
    ? (current.display ?? "changes")
    : screen !== null
      ? "preview"
      : "changes";
  const activeBlockId = current.activeBlockId;
  const content = useRef<HTMLDivElement>(null);
  const [undoAsker] = useState(() => Symbol("undo file"));
  useEffect(() => {
    if (activeBlockId === null) return;
    content.current
      ?.querySelector(`[data-block="${CSS.escape(activeBlockId)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [activeBlockId, current.path]);

  const choose = (path: string): void => {
    setSelection({ proposalId: summary.proposal_id, path, display: null, activeBlockId: null });
  };
  // Steps to the next (1) or previous (-1) change across files; from a file without a stepped
  // change it starts at the file's first change.
  const step = (direction: 1 | -1): void => {
    const at =
      activeBlockId === null
        ? changes.findIndex((change) => change.path === current.path) - (direction === 1 ? 1 : 0)
        : changes.findIndex((change) => change.path === current.path && change.blockId === activeBlockId);
    const next = changes[Math.min(Math.max(at + direction, 0), changes.length - 1)];
    if (next === undefined) return;
    setSelection({
      proposalId: summary.proposal_id,
      path: next.path,
      display: "changes",
      activeBlockId: next.blockId,
    });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select") !== null)
      return;
    const direction =
      event.key === "]" || event.key === "j" || event.key === "J"
        ? 1
        : event.key === "[" || event.key === "k" || event.key === "K"
          ? -1
          : null;
    if (direction === null) return;
    event.preventDefault();
    step(direction);
  };
  const wholeFileId = entry !== undefined && isWholeFile(entry) ? wholeFileBlockId(entry) : null;
  const left = decided ? 0 : changes.length;
  // A change the agent made in place undoes one file at a time; files already undone offer none.
  const inPlace = summary.applied_in_place === true && summary.reverted_by == null;
  const undone = new Set(summary.undone_paths ?? []);
  const undoFile =
    onUndoFile ??
    (inPlace
      ? (path: string) => {
          void review.undo(summary.proposal_id, [path], undoAsker);
        }
      : undefined);

  // The files an in-place turn changed outside the specification: plain rows after the others.
  const outsideRows =
    presentation.outside_files.length === 0
      ? null
      : presentation.outside_files.map((file) => (
          <div key={file.relative_path} role="presentation" className="proposal-review-outside-row">
            <span className="proposal-review-file-row">
              <ChangedFileName path={file.relative_path} />
              <KindMark kind={outsideKind(file.change)} />
            </span>
          </div>
        ));

  return (
    <>
      {inPlace && <UndoQuestionDialog review={review} asker={undoAsker} />}
      <div className="proposal-review-toolbar">
        <h3 className="proposal-review-title">
          <Icon name={statusIcons[summary.status]} size={16} />
          {proposalStateLabel(summary)}
        </h3>
        <span className="proposal-review-summary">
          {pluralize(entries.length + presentation.outside_files.length, "file")} changed
          {presentation.overview !== null && (
            <ChangeCounts added={presentation.overview.added} removed={presentation.overview.removed} />
          )}
          {left > 0 && <span className="proposal-secondary">{left} left</span>}
          {summary.predecessor_id !== null && <span className="proposal-secondary">Revised suggestion</span>}
        </span>
        <span className="proposal-decisions-spacer" />
        {busy && <LoadingStatus>Deciding…</LoadingStatus>}
        <DecisionButtons
          presentation={presentation}
          review={review}
          busy={busy}
          acceptUnavailable={acceptUnavailable}
          layout="toolbar"
        />
        <Button disabled={busy} onClick={onClose}>
          Close
        </Button>
      </div>
      <div className="proposal-review-body">
        <p className="proposal-review-rationale" title={summary.rationale}>
          {summary.rationale}
        </p>
        {modelChanges !== null && <ModelChangesDisclosure view={modelChanges} />}
        <div className="proposal-review-panes" onKeyDown={onKeyDown}>
          <div className="proposal-review-files">
            <SelectableList
              label="Changed files"
              emptyContent={outsideRows}
              trailing={outsideRows}
              items={entries}
              getId={(candidate: ReviewEntry) => candidate.path}
              selectedId={current.path}
              onSelect={choose}
              renderItem={(candidate) => (
                <span className="proposal-review-file-row">
                  <ChangedFileName
                    path={candidate.path}
                    {...(candidate.kind === "Renamed" ? { from: candidate.renamedFrom } : {})}
                  />
                  <KindMark kind={candidate.kind} />
                  <ChangeCounts
                    added={counts.get(candidate.path)?.added ?? 0}
                    removed={counts.get(candidate.path)?.removed ?? 0}
                  />
                </span>
              )}
            />
          </div>
          {entries.length > 0 && (
            <div className="proposal-review-file">
              {entry !== undefined && (
                <div className="proposal-review-file-header">
                  <ChangedFileName path={entry.path} />
                  {entry.kind === "Renamed" && (
                    <span className="proposal-secondary">from {entry.renamedFrom}</span>
                  )}
                  <KindMark kind={entry.kind} />
                  <ChangeCounts
                    added={counts.get(entry.path)?.added ?? 0}
                    removed={counts.get(entry.path)?.removed ?? 0}
                  />
                  <span className="proposal-decisions-spacer" />
                  {!decided && wholeFileId !== null && (
                    <AcceptBlockButton
                      presentation={presentation}
                      review={review}
                      relativePath={entry.path}
                      blockId={wholeFileId}
                      busy={busy}
                      acceptUnavailable={acceptUnavailable}
                    />
                  )}
                  {undoFile !== undefined && decided && !undone.has(entry.path) && (
                    <Button
                      size="small"
                      disabled={busy}
                      onClick={() => {
                        undoFile(entry.path);
                      }}
                    >
                      <Icon name="revert" size={12} />
                      Undo
                    </Button>
                  )}
                  {/* Leaves the dialog for the document, where the pending change is marked while it
                    is reviewed (SPEC-020 D8); it is not a view of the dialog. */}
                  {showInDocument !== null && (
                    <Button size="small" onClick={showInDocument}>
                      In document
                    </Button>
                  )}
                </div>
              )}
              {entry !== undefined && entry.file.text_diff_available && (
                <div className="proposal-review-views">
                  <SegmentedControl
                    label="View"
                    size="small"
                    segments={segments}
                    value={display}
                    onChange={(value) => {
                      setSelection({ ...current, display: value });
                    }}
                  />
                  {display === "changes" && entry.kind === "Modified" && (
                    <SegmentedControl
                      label="Layout"
                      size="small"
                      segments={[
                        { value: "unified", label: "Unified" },
                        { value: "split", label: "Side by side" },
                      ]}
                      value={layout}
                      onChange={setLayout}
                    />
                  )}
                  <span className="proposal-decisions-spacer" />
                  {display === "preview" ? (
                    screen !== null && (
                      <SizeControl
                        size={renderedSize.size}
                        scale={1}
                        compact
                        onChange={renderedSize.setSize}
                      />
                    )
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
              )}
              <div ref={content} className="proposal-review-content">
                {designs.failure !== null && (
                  <p className="proposal-caption">Couldn’t show the designs rendered: {designs.failure}</p>
                )}
                {display === "preview" && screen !== null && (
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
                {display === "preview" && extensionViewer !== null && (
                  <ExtensionPreview
                    key={`${summary.proposal_id}:${current.path}`}
                    proposalId={summary.proposal_id}
                    specificationId={viewers?.specification_id ?? summary.specification_id}
                    viewer={extensionViewer}
                    sides={extensionSides}
                  />
                )}
                {entry !== undefined && display === "changes" && (
                  <SuggestionFile
                    entry={entry}
                    presentation={presentation}
                    review={review}
                    showsDecisions={!decided}
                    acceptUnavailable={acceptUnavailable}
                    busy={busy}
                    fontSize={fontSize}
                    layout={layout}
                    activeBlockId={activeBlockId}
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
            </div>
          )}
        </div>
        <SuggestionNotices
          detail={detail}
          diagnostic={summary.diagnostic}
          acceptUnavailable={acceptUnavailable}
          mayContainRejected={presentation.may_contain_rejected !== null}
        />
        {failure !== null && <SuggestionFailure message={failure} review={review} />}
      </div>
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

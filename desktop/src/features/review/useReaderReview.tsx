import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { InlineNotice } from "../../components";
import { currentPlatform, shortcutLabel } from "../../theme/platform";
import type { ContentSuggestions } from "../reader/ContentSurface";
import { useReaderControls } from "../reader/ReaderControls";
import { FullReviewDialog } from "./FullReviewDialog";
import { InlineSuggestionActions } from "./InlineSuggestionActions";
import {
  adjacentPassage,
  changeCounts,
  decideSuggestions,
  documentPassages,
  inlineDecision,
  isWholeFileStep,
  orderedPassages,
  unplacedSuggestions,
  type ReviewStep,
  wholeFileSteps,
} from "./inlineReviewModel";
import { entryKindLabel } from "./reviewEntries";
import { ReviewBar } from "./ReviewBar";
import { useReviewNavigation } from "./ReviewNavigation";
import { type Decision, decisionRequest } from "./reviewModel";
import type { OutstandingSuggestion } from "./specificationReview";
import { useSpecificationReview } from "./useSpecificationReview";
import { useDiscussionReview } from "./useDiscussionReview";

/** Exact-source review stays subscribed even when its proposal leaves the outstanding collector. */
function ReaderExactReview({
  suggestion,
  onClose,
}: {
  suggestion: OutstandingSuggestion;
  onClose: () => void;
}) {
  const state = useDiscussionReview(suggestion.presentation.detail.summary.conversation_id);
  return state.review === null ? null : (
    <FullReviewDialog
      proposalId={suggestion.presentation.detail.summary.proposal_id}
      review={state.review}
      view={state}
      onClose={onClose}
    />
  );
}

/** How long a keyboard decision stays undoable before it is sent to the core. */
const undoWindowMs = 5000;

/** A keyboard decision held back from the core so Undo can cancel it; nothing is written yet. */
interface HeldDecision {
  entry: ReviewStep;
  decision: Decision;
  kind: "accept" | "reject";
}

const heldWording: Readonly<Record<HeldDecision["kind"], string>> = {
  accept: "Accepting change",
  reject: "Rejecting suggestion",
};

/**
 * Reader presentation state only. Core presentations remain in the shared review sessions.
 *
 * Review keys act on the focused change: the passage last opened by navigation or a click. J and K
 * (like [ and ]) step through the changes; A and R accept or reject the focused change. The core
 * has no revert for a decision, so a key decision is held for {@link undoWindowMs} and only then sent
 * (or earlier when the reader moves on, decides in bulk or leaves the document); Undo or Ctrl+Z
 * within the window cancels it, and a result is announced only once the core confirms it. The
 * pointer controls decide at once. A and R do nothing without a focused change, so a pointer mode
 * (SPEC-015, where C, A and E choose a tool while nothing is pending) never competes with review.
 *
 * A pending change is marked in the document only while it is being reviewed (SPEC-020 D8): the
 * review page's "In document" starts that review (`ReviewNavigation.reviewing`), Done in the bar
 * ends it, and deciding the last pending change ends it too. Outside a review the document, its
 * keys and its toolbar show nothing of the pending changes.
 */
export function useReaderReview(
  specificationId: string,
  path: string,
  revision: string | null,
  title: string,
  openDocument: (specificationId: string, path: string) => void,
) {
  const state = useSpecificationReview(specificationId);
  const controls = useReaderControls();
  const navigation = useReviewNavigation();
  const reviewing = navigation?.reviewing === specificationId;
  const [selected, setSelected] = useState<{ specificationId: string; id: string } | null>(null);
  const [localReveal, setLocalReveal] = useState<{ id: string; serial: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [exact, setExact] = useState<OutstandingSuggestion | null>(null);
  const [held, setHeld] = useState<HeldDecision | null>(null);
  const timer = useRef<number | null>(null);
  const heldRef = useRef<HeldDecision | null>(null);
  const sendDecision = useRef<(entry: ReviewStep, decision: Decision) => Promise<void>>(() =>
    Promise.resolve(),
  );
  const passages = useMemo(
    () => orderedPassages(state.suggestions, state.documents),
    [state.suggestions, state.documents],
  );
  const wholeFiles = useMemo(() => wholeFileSteps(state.suggestions), [state.suggestions]);
  const shown = useMemo(() => documentPassages(passages, path, revision), [passages, path, revision]);
  const unplaced = useMemo(
    () => unplacedSuggestions(state.suggestions, path, revision, shown.overflow),
    [state.suggestions, path, revision, shown.overflow],
  );
  const counts = useMemo(
    () => changeCounts(state.suggestions, state.documents),
    [state.suggestions, state.documents],
  );
  const requested = navigation?.reveal;
  const request =
    requested?.specificationId === specificationId && requested.path === path ? requested : null;
  const selectedId =
    request?.passageId ?? (selected?.specificationId === specificationId ? selected.id : null);
  const traversable: ReviewStep[] = [
    ...passages.filter((entry) => entry.path !== path || shown.placed.some((shown) => shown.id === entry.id)),
    ...wholeFiles,
  ];
  const go = useCallback(
    (entry: ReviewStep) => {
      setSelected({ specificationId, id: entry.id });
      if (isWholeFileStep(entry)) {
        // An added or renamed file has no document yet; a deleted one shows its pending removal.
        if (entry.entry.kind === "Deleted" && entry.path !== path) openDocument(specificationId, entry.path);
        return;
      }
      if (navigation !== null) navigation.show(specificationId, entry.path, entry.id);
      else {
        openDocument(specificationId, entry.path);
        setLocalReveal((current) => ({ id: entry.id, serial: (current?.serial ?? 0) + 1 }));
      }
      if (entry.path === path && controls.canSwitchMode) controls.setMode("read");
    },
    [navigation, specificationId, openDocument, path, controls],
  );
  const releaseHeld = useCallback((): HeldDecision | null => {
    const current = heldRef.current;
    heldRef.current = null;
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    setHeld(null);
    return current;
  }, []);
  /** Sends the held key decision now, if any; later work waits for the core's answer. */
  const commitHeld = useCallback(async () => {
    const current = releaseHeld();
    if (current !== null) await sendDecision.current(current.entry, current.decision);
  }, [releaseHeld]);
  const undo = () => {
    if (releaseHeld() !== null) setAnnouncement("Decision undone. Nothing was changed.");
  };
  useEffect(
    () => () => {
      void commitHeld();
    },
    [commitHeld],
  );
  const step = (direction: -1 | 1) => {
    const entry = adjacentPassage(traversable, selectedId, path, direction);
    if (!reviewing || busy || entry === null) return;
    void commitHeld();
    go(entry);
  };
  /** Holds a decision on the focused change; returns whether a change is focused (the key is consumed). */
  const decideFocused = (kind: HeldDecision["kind"]): boolean => {
    if (!reviewing) return false;
    const entry = traversable.find((candidate) => candidate.id === selectedId);
    if (entry === undefined || controls.mode === "source") return false;
    if (busy || heldRef.current !== null) return true;
    const decision = inlineDecision(entry, kind);
    if (decision === null) return true;
    const next = { entry, decision, kind };
    heldRef.current = next;
    timer.current = window.setTimeout(() => {
      void commitHeld();
    }, undoWindowMs);
    setHeld(next);
    return true;
  };
  useEffect(() => {
    if (request !== null && controls.canSwitchMode && controls.mode !== "read") controls.setMode("read");
  }, [request, controls]);
  const revealed = useCallback(
    (serial: number) => {
      if (request?.serial === serial) setSelected({ specificationId, id: request.passageId });
      navigation?.revealed(serial);
      setLocalReveal((current) => (current?.serial === serial ? null : current));
    },
    [navigation, request, specificationId],
  );
  const decide = async (suggestion: OutstandingSuggestion, decision: Decision) => {
    if (busy) return;
    setBusy(true);
    const confirmed = await suggestion.review.decide(suggestion.presentation, decision);
    setAnnouncement(
      confirmed
        ? decision.kind === "reject"
          ? "Suggestion rejected."
          : "Change accepted."
        : "Decision not confirmed. Review the error before retrying.",
    );
    setBusy(false);
    if (confirmed) void state.review.refresh();
  };
  useEffect(() => {
    sendDecision.current = decide;
  });
  const bulk = async (kind: "acceptAll" | "reject") => {
    if (busy) return;
    await commitHeld();
    setBusy(true);
    const confirmed = await decideSuggestions(state.suggestions, kind);
    setAnnouncement(
      confirmed
        ? kind === "reject"
          ? "Suggestions rejected."
          : "Changes accepted."
        : "Decision not confirmed. Remaining suggestions were not decided.",
    );
    setBusy(false);
    if (confirmed) void state.review.refresh();
  };
  const suggestions: ContentSuggestions = {
    slots:
      controls.mode === "source" || !reviewing
        ? []
        : shown.placed.map((entry) => ({
            id: entry.id,
            spanIndex: entry.passage.span_index,
            markup: entry.passage.markup,
            label: `Suggested change in ${path}: ${entry.presentation.detail.summary.rationale}`,
            onOpen: () => {
              go(entry);
            },
            controls: (
              <InlineSuggestionActions
                entry={entry}
                title={title}
                busy={busy || held !== null}
                onDecide={(entry, decision) => {
                  void decide(entry, decision);
                }}
                onDiscussion={(entry) => {
                  const summary = entry.presentation.detail.summary;
                  navigation.inDiscussion(specificationId, summary.conversation_id, summary.proposal_id);
                }}
              />
            ),
          })),
    reveal: request === null ? localReveal : { id: request.passageId, serial: request.serial },
    onRevealed: revealed,
  };
  const safe =
    !state.loading &&
    state.readFailure === null &&
    state.suggestions.every(({ review }) => {
      const view = review.getSnapshot();
      return view.deciding === null && view.loadFailure === null && view.readFailures.size === 0;
    });
  const focusedIndex = traversable.findIndex((entry) => entry.id === selectedId);
  const position = focusedIndex < 0 ? null : { index: focusedIndex + 1, total: traversable.length };
  const focusedEntry = traversable[focusedIndex];
  const focusedFile = focusedEntry !== undefined && isWholeFileStep(focusedEntry) ? focusedEntry : null;
  // The shown document is itself the subject of a pending whole-file change.
  const pendingRemoval =
    wholeFiles.find(
      (step) =>
        (step.entry.kind === "Deleted" && step.path === path) ||
        (step.entry.kind === "Renamed" && step.entry.renamedFrom === path),
    ) ?? null;
  // The bar's Accept and Reject act like A and R: only on a focused change of the shown document.
  const focusedDecisions =
    focusedEntry === undefined || controls.mode === "source" || held !== null
      ? { accept: false, reject: false }
      : {
          accept: inlineDecision(focusedEntry, "accept") !== null,
          reject: inlineDecision(focusedEntry, "reject") !== null,
        };
  const endReview = navigation?.endReview;
  const nothingPending = !state.loading && state.suggestions.length === 0;
  useEffect(() => {
    if (reviewing && nothingPending) endReview?.();
  }, [reviewing, nothingPending, endReview]);
  const toolbar = (
    <>
      {reviewing && state.suggestions.length > 0 && (
        <ReviewBar
          counts={counts}
          outstanding={state.suggestions.length}
          unplaced={unplaced}
          busy={busy}
          source={controls.mode === "source"}
          canShowRead={controls.canSwitchMode || traversable.length > 0}
          file={focusedFile?.path ?? path}
          wholeFile={
            focusedFile === null
              ? null
              : {
                  label: entryKindLabel(focusedFile.entry) ?? "",
                  path: focusedFile.path,
                  onShow: () => {
                    setExact(focusedFile);
                  },
                }
          }
          position={position}
          canPrevious={adjacentPassage(traversable, selectedId, path, -1) !== null}
          canNext={adjacentPassage(traversable, selectedId, path, 1) !== null}
          onPrevious={() => {
            step(-1);
          }}
          onNext={() => {
            step(1);
          }}
          onShowRead={() => {
            if (controls.canSwitchMode) controls.setMode("read");
            else if (traversable[0] !== undefined) go(traversable[0]);
          }}
          focused={focusedDecisions}
          onDecideFocused={(kind) => {
            decideFocused(kind);
          }}
          onDecide={(kind) => {
            void bulk(kind);
          }}
          onExactSource={setExact}
          onDone={() => {
            void commitHeld().then(() => {
              navigation.endReview();
            });
          }}
          canAccept={
            safe &&
            state.suggestions.every(
              ({ presentation, review }) =>
                decisionRequest(presentation, { kind: "acceptAll" }) !== null &&
                !review.getSnapshot().acceptUnavailable.has(presentation.detail.summary.proposal_id),
            )
          }
          canReject={
            safe &&
            state.suggestions.every(
              ({ presentation }) => decisionRequest(presentation, { kind: "reject" }) !== null,
            )
          }
          announcement={announcement}
        />
      )}
      {reviewing && pendingRemoval !== null && (
        <InlineNotice
          severity="information"
          title={pendingRemoval.entry.kind === "Deleted" ? "Deleted file" : "Renamed file"}
        >
          {pendingRemoval.entry.kind === "Deleted"
            ? "Accepting the pending suggestion removes this document."
            : `Accepting the pending suggestion renames this document to ${pendingRemoval.path}.`}
        </InlineNotice>
      )}
      {held !== null && (
        <div className="reader-undo-toast" role="status">
          <span>
            {heldWording[held.kind]} in {held.entry.path}
          </span>
          <button
            type="button"
            title={`Undo (${shortcutLabel({ key: "z" }, currentPlatform)})`}
            onClick={undo}
          >
            Undo
          </button>
        </div>
      )}
      <span className="reader-review-announcement" aria-live="polite">
        {state.suggestions.length === 0 ? announcement : ""}
      </span>
      {reviewing &&
        [...new Set(state.failures)].map((failure) => <InlineNotice key={failure}>{failure}</InlineNotice>)}
      {exact !== null && (
        <ReaderExactReview
          suggestion={exact}
          onClose={() => {
            setExact(null);
          }}
        />
      )}
    </>
  );
  return { toolbar, suggestions, step, decideFocused, undo, undoable: held !== null, busy };
}

import { useCallback, useEffect, useMemo, useState } from "react";

import { InlineNotice } from "../../components";
import type { ContentSuggestions } from "../reader/ContentSurface";
import { useReaderControls } from "../reader/ReaderControls";
import { FullReviewDialog } from "./FullReviewDialog";
import { InlineSuggestionActions } from "./InlineSuggestionActions";
import {
  adjacentPassage,
  changeCounts,
  decideSuggestions,
  documentPassages,
  orderedPassages,
  unplacedSuggestions,
  type ReviewPassage,
} from "./inlineReviewModel";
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

/** Reader presentation state only. Core presentations remain in the shared review sessions. */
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
  const [selected, setSelected] = useState<{ specificationId: string; id: string } | null>(null);
  const [localReveal, setLocalReveal] = useState<{ id: string; serial: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [exact, setExact] = useState<OutstandingSuggestion | null>(null);
  const passages = useMemo(
    () => orderedPassages(state.suggestions, state.documents),
    [state.suggestions, state.documents],
  );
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
  const traversable = passages.filter(
    (entry) => entry.path !== path || shown.placed.some((shown) => shown.id === entry.id),
  );
  const go = useCallback(
    (entry: ReviewPassage) => {
      setSelected({ specificationId, id: entry.id });
      if (navigation !== null) navigation.show(specificationId, entry.path, entry.id);
      else {
        openDocument(specificationId, entry.path);
        setLocalReveal((current) => ({ id: entry.id, serial: (current?.serial ?? 0) + 1 }));
      }
      if (entry.path === path && controls.canSwitchMode) controls.setMode("read");
    },
    [navigation, specificationId, openDocument, path, controls],
  );
  const step = (direction: -1 | 1) => {
    const entry = adjacentPassage(traversable, selectedId, path, direction);
    if (!busy && entry !== null) go(entry);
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
  const bulk = async (kind: "acceptAll" | "reject") => {
    if (busy) return;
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
      controls.mode === "source"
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
                busy={busy}
                onDecide={(entry, decision) => {
                  void decide(entry, decision);
                }}
                onDiscussion={(entry) => {
                  const summary = entry.presentation.detail.summary;
                  navigation?.inDiscussion(specificationId, summary.conversation_id, summary.proposal_id);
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
  const toolbar = (
    <>
      {state.suggestions.length > 0 && (
        <ReviewBar
          counts={counts}
          outstanding={state.suggestions.length}
          unplaced={unplaced}
          busy={busy}
          source={controls.mode === "source"}
          canShowRead={controls.canSwitchMode || traversable.length > 0}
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
          onDecide={(kind) => {
            void bulk(kind);
          }}
          onExactSource={setExact}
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
      <span className="reader-review-announcement" aria-live="polite">
        {state.suggestions.length === 0 ? announcement : ""}
      </span>
      {[...new Set(state.failures)].map((failure) => (
        <InlineNotice key={failure}>{failure}</InlineNotice>
      ))}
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
  return { toolbar, suggestions, step, busy };
}

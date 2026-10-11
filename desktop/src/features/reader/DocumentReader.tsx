import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useOpenDocument } from "../../app/OpenDocuments";
import { useWorkbenchData } from "../../app/workbenchData";
import { InlineNotice, LoadingStatus } from "../../components";
import type {
  DocumentEntry,
  DocumentSnapshot,
  RenderedSelection,
  SpecificationRow,
} from "../../generated/bindings";
import { readDraftAnchor, saveComposerPreferences, startInlineDiscussionDraft } from "../../ipc/composer";
import { reattachDiscussion, resolveRenderedSelection } from "../../ipc/discussions";
import { describeImage, listDocuments, readDocument } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { useDiscussions } from "../discussions/DiscussionsContext";
import {
  attachmentOf,
  attentionBadge,
  discussionMarkers,
  displayTitle,
  linesLabel,
  waitsForPerson,
} from "../discussions/discussionModel";
import { DiscussionRail, type RailEntry } from "../discussions/DiscussionRail";
import { InlineDiscussionCard } from "../discussions/InlineDiscussionCard";
import { useReaderReview } from "../review/useReaderReview";
import { CommentComposer } from "./CommentComposer";
import {
  type CommentTarget,
  type CommentTargetKind,
  type PointerMode,
  type SelectedPassage,
  type TargetRect,
  composerModeOf,
  pointerModeOfKey,
} from "./commentTarget";
import {
  type AnchorReveal,
  type ContentDiscussions,
  type ContentReading,
  ContentSurface,
  type SurfaceContent,
} from "./ContentSurface";
import { SelectionCommentBar } from "./SelectionCommentBar";
import { FindBar, type FindTarget } from "./FindBar";
import { imageMarkup } from "./imageMarkup";
import { readingRecords } from "./readingRecords";
import { useReaderControls } from "./ReaderControls";
import { SourceView } from "./SourceView";
import { discussionEndSpans } from "./scrollOverview";

/** The window’s recorded readings as the content surface restores and updates them. */
const persistedReading: ContentReading = {
  positionOf: (document) => readingRecords.positionOf(document),
  onSettled: readingRecords.settled,
};

/** What opening a document produced: its text and rendering, or an image reference. */
type Opened =
  | { kind: "text"; snapshot: DocumentSnapshot }
  | { kind: "image"; markup: string; revision: string }
  | { kind: "failed"; message: string };

/** Whether two readings of one document show the same thing. */
function sameReading(shown: Opened, read: Opened): boolean {
  switch (shown.kind) {
    case "text":
      return read.kind === "text" && read.snapshot.revision === shown.snapshot.revision;
    case "image":
      return read.kind === "image" && read.markup === shown.markup;
    case "failed":
      return read.kind === "failed" && read.message === shown.message;
  }
}

/**
 * The reader of one document (SPEC-008 T2.4, T2.9): the document selected in the sidebar, in the
 * presentation the toolbar chose. A Markdown document is rendered by the core and shown in the
 * content surface, or as its saved source in the read-only source view; a source text file is
 * shown as source; an image is shown by the content surface; any other file is named, not
 * previewed. The find bar searches whichever view is shown. Links to other documents of the
 * specification open them through `onOpenDocument`, after the core's inventory confirms the path.
 */
export function DocumentReader({
  specification,
  document,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const path = document.relative_path;
  const controls = useReaderControls();
  const { mode, zoom, positions, find, closeFind, railShown, toggleRail, pointerMode, setPointerMode } =
    controls;
  // The outcome for `path`; one for another path is stale and not shown.
  const [opened, setOpened] = useState<{ path: string; result: Opened } | null>(null);
  const [linkFailure, setLinkFailure] = useState<string | null>(null);
  const [reveal, setReveal] = useState<AnchorReveal | null>(null);
  const revealSerial = useRef(0);
  const [readTarget, setReadTarget] = useState<FindTarget | null>(null);
  const [sourceTarget, setSourceTarget] = useState<FindTarget | null>(null);
  const { cache } = useWorkbenchData();
  // The document is read again when it may have changed: a `DocumentChanged` notice for it, a scan
  // after a change on disk (`CatalogChanged`), missed notices (`Resync`) or a manual refresh.
  const [reloads, setReloads] = useState(0);
  useEffect(() => {
    const reload = () => {
      setReloads((count) => count + 1);
    };
    const unsubscribeCatalog = cache.subscribe(entityKeys.catalog, reload);
    const unsubscribeDocument = cache.subscribe(entityKeys.document(specification.id, path), reload);
    return () => {
      unsubscribeCatalog();
      unsubscribeDocument();
    };
  }, [cache, specification.id, path]);

  useEffect(() => {
    if (document.kind === "Unsupported") {
      return;
    }
    let current = true;
    // An unchanged reading keeps the shown one, so the view is not rendered again; a changed one
    // of the same document keeps its reading position (`ContentSurface`, `SourceView`).
    const settle = (result: Opened) => {
      if (!current) return;
      setOpened((shown) =>
        shown?.path === path && sameReading(shown.result, result) ? shown : { path, result },
      );
    };
    const failed = (error: unknown) => {
      settle({ kind: "failed", message: describeFailure(error) });
    };
    if (document.kind === "Image") {
      describeImage(specification.id, path).then((image) => {
        settle({
          kind: "image",
          revision: image.revision,
          markup: imageMarkup(specification.id, path, image.revision, document.title),
        });
      }, failed);
    } else {
      const token = cache.requestToken();
      readDocument(specification.id, path).then((snapshot) => {
        // Cached by revision so that a `DocumentChanged` notice for another revision reaches it.
        cache.store(entityKeys.document(specification.id, path), snapshot, snapshot.revision, token);
        settle({ kind: "text", snapshot });
      }, failed);
    }
    return () => {
      current = false;
    };
  }, [cache, specification.id, path, document.kind, document.title, reloads]);

  // A link to a document: confirm the path against the core's inventory, then open it and, for a
  // heading link, scroll to the heading once it is shown.
  const openLink = useCallback(
    (linkPath: string, fragment: string | null) => {
      listDocuments(specification.id).then(
        (entries) => {
          if (!entries.some((entry) => entry.relative_path === linkPath)) {
            setLinkFailure(
              `The link points to ${linkPath}, which is not a document of this specification. Check the link in the source.`,
            );
            return;
          }
          setLinkFailure(null);
          if (fragment !== null) {
            setReveal({ path: linkPath, anchor: fragment, serial: ++revealSerial.current });
          }
          if (linkPath !== path) onOpenDocument(specification.id, linkPath);
        },
        (error: unknown) => {
          setLinkFailure(describeFailure(error));
        },
      );
    },
    [specification.id, path, onOpenDocument],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((current) => (current?.serial === serial ? null : current));
  }, []);

  const key = useMemo(() => ({ specificationId: specification.id, path }), [specification.id, path]);
  // Showing a document makes it the specification’s last one (Continue on Home, reopening it).
  useEffect(() => {
    readingRecords.shown(key);
  }, [key]);
  const result = opened?.path === path ? opened.result : null;
  useOpenDocument(
    result?.kind === "text" || result?.kind === "image"
      ? {
          specification_id: specification.id,
          relative_path: path,
          revision: result.kind === "text" ? result.snapshot.revision : result.revision,
        }
      : null,
  );
  // The surface re-renders when its content changes, so the content keeps its identity until then.
  const surface = useMemo<SurfaceContent | null>(() => {
    if (result?.kind === "text" && document.kind === "Markdown") {
      return { document: key, markup: result.snapshot.html };
    }
    return result?.kind === "image" ? { document: key, markup: result.markup } : null;
  }, [result, document.kind, key]);

  // The discussions of this document: a marker on each block an inline discussion (or an unposted
  // one) is attached to, and the control on each block that starts a discussion there (T3.2) or,
  // while one is being reattached, picks its new block (T3.1).
  const discussions = useDiscussions();
  const { showInDocument, showDraftInDocument } = discussions;
  const {
    anchors,
    drafts,
    reattach,
    inline,
    inlineDraft,
    openInline,
    closeInline,
    openInlineDraft,
    closeInlineDraft,
    beginInlineDraft,
    cancelReattach,
    reveal: revealRequest,
  } = discussions;
  // The card belongs to the document it was opened in.
  useEffect(() => {
    if (inline !== null && inline.path !== path) closeInline();
  }, [inline, path, closeInline]);
  useEffect(() => {
    if (inlineDraft !== null && inlineDraft.path !== path) closeInlineDraft();
  }, [inlineDraft, path, closeInlineDraft]);
  const [reattachFailure, setReattachFailure] = useState<string | null>(null);
  const [startFailure, setStartFailure] = useState<string | null>(null);
  const shownRevision = result?.kind === "text" ? result.snapshot.revision : null;
  const review = useReaderReview(specification.id, path, shownRevision, document.title, onOpenDocument);
  const shownSpans = result?.kind === "text" ? result.snapshot.source_spans : null;
  const markers = useMemo(
    () =>
      shownRevision === null || shownSpans === null
        ? {}
        : discussionMarkers([...anchors.anchors, ...drafts.anchors], {
            relativePath: path,
            revision: shownRevision,
            spans: shownSpans,
          }),
    [anchors.anchors, drafts.anchors, path, shownRevision, shownSpans],
  );
  const reattaching = reattach?.specificationId === specification.id ? reattach : null;
  const endSpans = useMemo(
    () =>
      shownRevision === null || shownSpans === null
        ? {}
        : discussionEndSpans([...anchors.anchors, ...drafts.anchors], {
            relativePath: path,
            revision: shownRevision,
            spans: shownSpans,
          }),
    [anchors.anchors, drafts.anchors, path, shownRevision, shownSpans],
  );
  const overviewMarkers = useMemo(
    () =>
      Object.keys(markers).flatMap((id) => {
        const summary = anchors.summaries.get(id);
        if (summary?.resolved === true) return [];
        return [
          {
            id,
            label: summary?.title ?? "Draft discussion",
            needsYou: waitsForPerson(summary?.group ?? null),
          },
        ];
      }),
    [markers, anchors.summaries],
  );
  const reload = anchors.reload;
  const startReattachment = useCallback(
    (selection: RenderedSelection) => {
      if (reattaching === null || shownRevision === null) return;
      const attach = async () => {
        const range = await resolveRenderedSelection(specification.id, path, shownRevision, selection);
        await reattachDiscussion(
          reattaching.conversationId,
          crypto.randomUUID(),
          reattaching.anchorVersion,
          path,
          shownRevision,
          range,
        );
        setReattachFailure(null);
        cancelReattach();
        reload();
      };
      attach().catch((error: unknown) => {
        setReattachFailure(describeFailure(error));
      });
    },
    [reattaching, shownRevision, specification.id, path, cancelReattach, reload],
  );
  // The floating composer of a target the person pointed at (REQ-090.4): its unposted discussion
  // and where the target is. The inline card shows that discussion once it is posted.
  const [pointedDraft, setPointedDraft] = useState<{
    draftId: string;
    rect: TargetRect;
    kind: CommentTargetKind;
  } | null>(null);
  // The reader's text selection, with the reading it was made in: another reading has none.
  const [selection, setSelection] = useState<{
    path: string;
    revision: string | null;
    passage: SelectedPassage;
  } | null>(null);
  const selected =
    selection !== null && selection.path === path && selection.revision === shownRevision
      ? selection.passage
      : null;
  const onSelection = useCallback(
    (passage: SelectedPassage | null) => {
      setSelection(passage === null ? null : { path, revision: shownRevision, passage });
    },
    [path, shownRevision],
  );
  // A target starts a discussion on it: the core captures the exact passage and the composer opens
  // there in the chosen mode. Nothing is saved until the person writes.
  const startNewDiscussion = useCallback(
    (target: CommentTarget) => {
      if (shownRevision === null) return;
      setSelection(null);
      const start = async () => {
        const range = await resolveRenderedSelection(specification.id, path, shownRevision, target.selection);
        const draft = await startInlineDiscussionDraft(
          specification.id,
          crypto.randomUUID(),
          path,
          shownRevision,
          range,
        );
        const preferences = { ...draft.composer_preferences, mode: composerModeOf(target.mode) };
        if (preferences.mode !== draft.composer_preferences.mode) {
          await saveComposerPreferences(draft.id, preferences);
        }
        const anchor = await readDraftAnchor(draft.id);
        setStartFailure(null);
        beginInlineDraft({ ...draft, composer_preferences: preferences }, anchor, path);
        // A target the frame could not measure opens in the card under its block instead.
        const kind = anchor?.original.kind === "WholeDiagram" ? "diagram" : target.kind;
        setPointedDraft(target.rect === null ? null : { draftId: draft.id, rect: target.rect, kind });
      };
      start().catch((error: unknown) => {
        setStartFailure(describeFailure(error));
      });
    },
    [shownRevision, specification.id, path, beginInlineDraft],
  );
  // The open card's discussion (or unposted discussion), when this document has its block.
  const cardConversationId =
    inline !== null && inline.path === path && inline.conversationId in markers
      ? inline.conversationId
      : null;
  const cardDraft =
    inlineDraft !== null && inlineDraft.path === path && inlineDraft.draftId in markers
      ? drafts.drafts.find((draft) => draft.id === inlineDraft.draftId)
      : undefined;
  const cardId = cardConversationId ?? cardDraft?.id ?? null;
  const pointedCard = pointedDraft !== null && cardDraft?.id === pointedDraft.draftId ? cardDraft : undefined;
  const cancelPointedDraft = useCallback(() => {
    setPointedDraft(null);
    closeInlineDraft();
  }, [closeInlineDraft]);
  // The composer became its discussion, which the card now shows: pointing is done.
  const pointedPosted = useCallback(() => {
    setPointedDraft(null);
    setPointerMode(null);
  }, [setPointerMode]);
  const canStart = shownRevision !== null && discussions.canComment;
  // What pointing does: nothing, or choose the passage a reattachment waits for, or start a discussion.
  const interaction: "none" | "reattach" | "start" =
    shownRevision === null ? "none" : reattaching !== null ? "reattach" : canStart ? "start" : "none";
  // The frame points while the person chose a mode, and while a reattachment waits for its passage.
  // An open composer pauses it: Escape there cancels the composer first.
  const framePointerMode: PointerMode | null =
    pointedCard !== undefined || interaction === "none"
      ? null
      : interaction === "reattach"
        ? "comment"
        : pointerMode;
  const onTarget = useMemo(() => {
    switch (interaction) {
      case "none":
        return null;
      case "reattach":
        return (target: CommentTarget) => {
          startReattachment(target.selection);
        };
      case "start":
        return startNewDiscussion;
    }
  }, [interaction, startReattachment, startNewDiscussion]);
  const onPointerModeRequest = useCallback(
    (requested: PointerMode | null) => {
      if (reattaching !== null) {
        if (requested === null) cancelReattach();
      } else if (canStart) {
        setPointerMode(requested);
      }
    },
    [reattaching, canStart, cancelReattach, setPointerMode],
  );
  const pointedQuote =
    pointedCard === undefined || pointedDraft?.kind === "diagram"
      ? null
      : (drafts.anchors.get(pointedCard.id)?.original.selected_source ?? null);
  const offersSelection = framePointerMode === null && canStart;
  const overlay = useMemo(() => {
    if (pointedCard !== undefined && pointedDraft !== null) {
      return (
        <CommentComposer
          draft={pointedCard}
          rect={pointedDraft.rect}
          kind={pointedDraft.kind}
          quote={pointedQuote}
          onCancel={cancelPointedDraft}
          onPosted={pointedPosted}
        />
      );
    }
    const rect = selected?.rect ?? null;
    if (selected === null || rect === null || !offersSelection) return null;
    return (
      <SelectionCommentBar
        rect={rect}
        onChoose={(chosen) => {
          startNewDiscussion({ mode: chosen, kind: "selection", selection: selected.selection, rect });
        }}
      />
    );
  }, [
    pointedCard,
    pointedDraft,
    pointedQuote,
    cancelPointedDraft,
    pointedPosted,
    selected,
    offersSelection,
    startNewDiscussion,
  ]);
  // The marker of the open card's block closes it, as its label says; any other opens its card.
  const toggleCard = useCallback(
    (ids: readonly string[]) => {
      const first = ids[0];
      if (first === undefined) return;
      if (cardId !== null && ids.includes(cardId)) {
        closeInline();
        closeInlineDraft();
      } else if (drafts.anchors.has(first)) {
        openInlineDraft(first, path);
      } else {
        openInline(first, path);
      }
    },
    [cardId, drafts.anchors, path, openInline, closeInline, openInlineDraft, closeInlineDraft],
  );
  // The rail beside the text: each discussion with a marker in this document, as the core lists it.
  const railEntries = useMemo<RailEntry[]>(
    () =>
      Object.keys(markers).map((id) => {
        const summary = anchors.summaries.get(id);
        const anchor = anchors.anchors.get(id) ?? drafts.anchors.get(id);
        const attachment = anchor === undefined ? undefined : attachmentOf(anchor);
        const location =
          attachment?.kind === "attached" ? linesLabel(attachment.firstLine, attachment.lastLine) : null;
        return summary === undefined
          ? {
              id,
              title: "New discussion",
              location,
              unread: false,
              resolved: false,
              unposted: true,
              attention: null,
            }
          : {
              id,
              title: displayTitle(summary.title),
              location,
              unread: summary.is_unread,
              resolved: summary.resolved,
              unposted: false,
              attention: summary.attention === null ? null : attentionBadge(summary.attention),
            };
      }),
    [markers, anchors.summaries, anchors.anchors, drafts.anchors],
  );
  const closeCard = useCallback(() => {
    closeInline();
    closeInlineDraft();
  }, [closeInline, closeInlineDraft]);
  const surfaceDiscussions = useMemo<ContentDiscussions>(
    () => ({
      markers,
      endSpans,
      overviewMarkers,
      onOverviewMarker: (id: string) => {
        if (anchors.anchors.has(id)) showInDocument(id);
        else showDraftInDocument(id);
      },
      focused: cardId,
      reveal:
        revealRequest === null
          ? null
          : { id: revealRequest.conversationId, path: revealRequest.path, serial: revealRequest.serial },
      onRevealed: discussions.revealed,
      onMarker: toggleCard,
      pointerMode: framePointerMode,
      onPointerModeRequest,
      onTarget,
      onSelection,
      overlay,
      card:
        pointedCard !== undefined ? null : cardDraft !== undefined ? (
          <InlineDiscussionCard
            subject={{ kind: "draft", draft: cardDraft }}
            path={path}
            onOpenDocument={onOpenDocument}
          />
        ) : cardConversationId === null ? null : (
          <InlineDiscussionCard
            subject={{ kind: "conversation", conversationId: cardConversationId }}
            path={path}
            onOpenDocument={onOpenDocument}
          />
        ),
      rail:
        railEntries.length === 0 ? null : (
          <DiscussionRail
            entries={railEntries}
            openId={cardId}
            shown={railShown}
            onToggle={toggleRail}
            onActivate={(id) => {
              toggleCard([id]);
            }}
            onClose={closeCard}
          />
        ),
    }),
    [
      markers,
      endSpans,
      overviewMarkers,
      anchors.anchors,
      showInDocument,
      showDraftInDocument,
      cardId,
      cardDraft,
      cardConversationId,
      path,
      revealRequest,
      discussions.revealed,
      toggleCard,
      closeCard,
      railEntries,
      railShown,
      toggleRail,
      framePointerMode,
      onPointerModeRequest,
      onTarget,
      onSelection,
      overlay,
      pointedCard,
      onOpenDocument,
    ],
  );

  if (document.kind === "Unsupported") {
    return (
      <section className="document-reader" aria-label={document.title}>
        {review.toolbar}
        <p className="empty-state">{`${document.title}: Peer Spec can’t preview this file.`}</p>
      </section>
    );
  }
  const showsSurface = document.kind === "Markdown" || document.kind === "Image";
  const showsSource = mode === "source" && result?.kind === "text";
  const canFind = document.kind === "Markdown" || document.kind === "SourceText";

  return (
    <section
      className="document-reader"
      aria-label={document.title}
      tabIndex={0}
      onKeyDown={(event) => {
        const target = event.target;
        if (
          event.defaultPrevented ||
          event.altKey ||
          event.nativeEvent.isComposing ||
          (target instanceof Element &&
            target.closest(
              "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='textbox']",
            ))
        )
          return;
        // Ctrl+Z (Cmd+Z) cancels a held review decision while its notice shows.
        if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === "z") {
          if (review.undoable) {
            event.preventDefault();
            review.undo();
          }
          return;
        }
        if (event.ctrlKey || event.metaKey || event.shiftKey) return;
        // Review keys: [ ] and J K step through changes. A and R decide the focused change and take
        // precedence; without a focused change, C, A or E points at the document to comment, ask or
        // edit, and the same key or Escape leaves.
        if (event.key === "]" || event.key === "j" || event.key === "[" || event.key === "k") {
          event.preventDefault();
          review.step(event.key === "]" || event.key === "j" ? 1 : -1);
          return;
        }
        if (event.key === "a" || event.key === "r") {
          const handled = event.repeat || review.decideFocused(event.key === "a" ? "accept" : "reject");
          if (handled || event.key === "r") {
            if (handled) event.preventDefault();
            return;
          }
        }
        const requested = pointerModeOfKey(event.key);
        if (requested !== null && canStart && reattaching === null && mode === "read") {
          event.preventDefault();
          setPointerMode(pointerMode === requested ? null : requested);
        } else if (event.key === "Escape" && pointerMode !== null) {
          event.preventDefault();
          setPointerMode(null);
        }
      }}
    >
      {review.toolbar}
      {result?.kind === "failed" && (
        <InlineNotice title="Couldn’t open the document">{result.message}</InlineNotice>
      )}
      {reattaching !== null && (
        <InlineNotice
          severity="information"
          title="Reattach discussion"
          onDismiss={() => {
            setReattachFailure(null);
            cancelReattach();
          }}
        >
          Point at the passage this discussion belongs to and click it, or press Esc to cancel. The messages
          and the original passage stay as they are.
        </InlineNotice>
      )}
      {startFailure !== null && (
        <InlineNotice
          title="Couldn’t start the discussion"
          onDismiss={() => {
            setStartFailure(null);
          }}
        >
          {startFailure}
        </InlineNotice>
      )}
      {reattachFailure !== null && (
        <InlineNotice
          title="Couldn’t reattach the discussion"
          onDismiss={() => {
            setReattachFailure(null);
          }}
        >
          {reattachFailure}
        </InlineNotice>
      )}
      {linkFailure !== null && (
        <InlineNotice
          title="Linked document unavailable"
          onDismiss={() => {
            setLinkFailure(null);
          }}
        >
          {linkFailure}
        </InlineNotice>
      )}
      <div className="reader-views">
        {result === null && <LoadingStatus>Loading document…</LoadingStatus>}
        {showsSurface && (
          <ContentSurface
            title={document.title}
            content={surface}
            hidden={mode === "source"}
            zoom={zoom}
            positions={positions}
            reveal={reveal}
            onRevealed={revealed}
            onOpenDocument={openLink}
            onFindTarget={setReadTarget}
            suggestions={review.suggestions}
            {...(document.kind === "Markdown" ? { discussions: surfaceDiscussions } : {})}
            reading={persistedReading}
          />
        )}
        {showsSource && (
          <SourceView
            text={result.snapshot.source}
            documentKey={key}
            zoom={zoom}
            positions={positions}
            onFindTarget={setSourceTarget}
          />
        )}
        {find.open && canFind && (
          <FindBar
            target={mode === "source" ? sourceTarget : readTarget}
            focusRequest={find.focusRequest}
            stepRequest={find.step}
            onClose={closeFind}
          />
        )}
      </div>
    </section>
  );
}

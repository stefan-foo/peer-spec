import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { CanvasSourceNotice } from "../canvas/CanvasSourceNotice";
import { CanvasSurface } from "../canvas/CanvasSurface";
import { DesignSurface } from "../design/DesignSurface";
import { useDesignMode } from "../design/DesignMode";
import { useOpenDocument } from "../../app/OpenDocuments";
import { inTextField } from "../../app/textFields";
import { useWorkbenchData } from "../../app/workbenchData";
import { InlineNotice, LoadingBar, LoadingStatus } from "../../components";
import type {
  DiscussionAnchor,
  DocumentEntry,
  DocumentSnapshot,
  Draft,
  DocumentSelection,
  RenderedSelection,
  SpecificationRow,
  SubmitReceipt,
  ViewerAskContext,
} from "../../generated/bindings";
import { effectiveDiagramRepairDefaults } from "../../ipc/agentSettings";
import {
  passageReference,
  readDraftAnchor,
  releaseEmptyInlineDraft,
  saveComposerPreferences,
  specificationOwner,
  startInlineDiscussionDraft,
} from "../../ipc/composer";
import { reattachDiscussion, resolveRenderedSelection } from "../../ipc/discussions";
import { describeImage, listDocuments, readDocument } from "../../ipc/documents";
import { describeFailure } from "../../ipc/host";
import { askFromViewer, startViewerDraft } from "../../ipc/plugins";
import { openDocumentExternally, openExternalLink } from "../../ipc/references";
import { isCollaborating } from "../collaboration/collaborationModel";
import { useOwnKeyPin, useSavedDisplayName, useSharing } from "../collaboration/useSharing";
import { useComposerRegistry } from "../composer/ComposerSessions";
import { insertionForReference } from "../composer/mentionProjection";
import { sameRecipient } from "../composer/recipient";
import { waitsForPerson } from "../discussions/discussionModel";
import { useReaderReview } from "../review/useReaderReview";
import { anchoredSpans, SourceSpanMap } from "./anchoredSpans";
import { CommentComposer } from "./CommentComposer";
import {
  type CommentTarget,
  type CommentTargetKind,
  type PointerMode,
  type SelectedPassage,
  type TargetRect,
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
import { discussionPins } from "./discussionPins";
import { FindBar, type FindTarget } from "./FindBar";
import type { FrameLink } from "./frameLinks";
import { imageMarkup } from "./imageMarkup";
import { readingRecords } from "./readingRecords";
import { useReaderControls } from "./ReaderControls";
import { LazySourceView } from "./LazySourceView";
import { NativeAppActions } from "./NativeAppActions";
import { PluginViewerFrame } from "./PluginViewerFrame";
import { useViewerReview } from "./useViewerReview";
import {
  type ViewerConversation,
  type ViewerDecisionRequest,
  type ViewerDraft,
  viewerAgentAsks,
} from "./pluginViewerMessages";
import { useViewerFullScreen } from "./ViewerFullScreen";
import { decideViewerAsk, useViewerAsks } from "./viewerAsks";
import { UnsupportedFileView } from "./UnsupportedFileView";
import { useDocumentDiscussions } from "./useDocumentDiscussions";
import { useFileReference } from "./useFileReference";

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
      return (
        read.kind === "text" &&
        read.snapshot.revision === shown.snapshot.revision &&
        JSON.stringify(read.snapshot.viewer) === JSON.stringify(shown.snapshot.viewer)
      );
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
  documents,
  onOpenDocument,
}: {
  specification: SpecificationRow;
  document: DocumentEntry;
  documents: readonly DocumentEntry[];
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const path = document.relative_path;
  const { openReference, confirmation: referenceConfirmation } = useFileReference();
  const composers = useComposerRegistry();
  const controls = useReaderControls();
  const {
    mode,
    zoom,
    positions,
    find,
    closeFind,
    pointerMode,
    setPointerMode,
    documentReveal,
    takeDocumentReveal,
    setMode,
    canFind,
  } = controls;
  const design = useDesignMode();
  const viewerFullScreen = useViewerFullScreen();
  // Entering or leaving a viewer's full screen from the page (F11, the menu) leaves the focus on a
  // control that went away: the reader takes it, so Escape reaches it. A focus in the viewer stays.
  const readerSection = useRef<HTMLElement>(null);
  const shownFullScreen = useRef(viewerFullScreen.fullScreen);
  useEffect(() => {
    if (shownFullScreen.current === viewerFullScreen.fullScreen) return;
    shownFullScreen.current = viewerFullScreen.fullScreen;
    const active = window.document.activeElement;
    if (active instanceof HTMLIFrameElement && readerSection.current?.contains(active) === true) return;
    readerSection.current?.focus({ preventScroll: true });
  }, [viewerFullScreen.fullScreen]);
  const {
    fullScreen: designFullScreen,
    designMode,
    setFullScreen: setDesignFullScreen,
    done: leaveDesignMode,
  } = design;
  // An Escape the design's frame forwarded: full screen ends first, then design mode (REQ-174.2).
  const escapeFromDesignFrame = useCallback(() => {
    if (designFullScreen) setDesignFullScreen(false);
    else if (designMode) leaveDesignMode();
  }, [designFullScreen, designMode, setDesignFullScreen, leaveDesignMode]);
  const showSource = useCallback(() => {
    setMode("source");
  }, [setMode]);
  // The outcome for `path`; one for another path is stale and not shown.
  const [opened, setOpened] = useState<{ path: string; result: Opened } | null>(null);
  const [linkFailure, setLinkFailure] = useState<string | null>(null);
  const [reveal, setReveal] = useState<AnchorReveal | null>(null);
  const revealSerial = useRef(0);
  // The line a citation named, in the revision the core verified it against; it is scrolled to
  // once, when that document's source map is built (`shownCitation` is the one already shown).
  const [citedLine, setCitedLine] = useState<{
    path: string;
    revision: string;
    start: number;
    end: number;
  } | null>(null);
  const shownCitation = useRef<typeof citedLine>(null);
  const [sourceReveal, setSourceReveal] = useState<{ byte: number; serial: number } | null>(null);
  const [readTarget, setReadTarget] = useState<FindTarget | null>(null);
  const [sourceTarget, setSourceTarget] = useState<FindTarget | null>(null);
  const { cache } = useWorkbenchData();
  // The document is read again when it may have changed: a `DocumentChanged` notice for it, a scan
  // after a change on disk (`CatalogChanged`), missed notices (`Resync`), an extension turned on or
  // off (`SettingsChanged` for Plugins) or a manual refresh.
  const [reloads, setReloads] = useState(0);
  useEffect(() => {
    const reload = () => {
      setReloads((count) => count + 1);
    };
    const unsubscribeCatalog = cache.subscribe(entityKeys.catalog, reload);
    const unsubscribeDocument = cache.subscribe(entityKeys.document(specification.id, path), reload);
    // Turning an extension on or off changes how this document is drawn, not its revision.
    const unsubscribePlugins = cache.subscribe(entityKeys.settings("Plugins"), reload);
    return () => {
      unsubscribeCatalog();
      unsubscribeDocument();
      unsubscribePlugins();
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
  // heading link, scroll to the heading once it is shown. A file that is not Markdown opens in an
  // external application instead, through the core's checked external opening.
  const openLink = useCallback(
    (linkPath: string, fragment: string | null) => {
      listDocuments(specification.id).then(
        (entries) => {
          const target = entries.find((entry) => entry.relative_path === linkPath);
          if (target === undefined) {
            setLinkFailure(
              `The link points to ${linkPath}, which is not a document of this specification. Check the link in the source.`,
            );
            return;
          }
          setLinkFailure(null);
          if (target.kind !== "Markdown") {
            openDocumentExternally(specification.id, linkPath, "preferred_editor").catch((error: unknown) => {
              setLinkFailure(describeFailure(error));
            });
            return;
          }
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
  // A citation uses this specification's repository authority; only the core chooses its target.
  const openCitation = useCallback(
    (citationPath: string, line: number) => {
      setLinkFailure(null);
      openReference(specificationOwner(specification.id), `${citationPath}#L${String(line)}`).then(
        (target) => {
          if ("Specification" in target) {
            const resolved = target.Specification;
            if (resolved.specification_id === specification.id) {
              setCitedLine({
                path: resolved.relative_path,
                revision: resolved.revision,
                start: resolved.start_utf8,
                end: resolved.end_utf8,
              });
            }
            if (resolved.specification_id !== specification.id || resolved.relative_path !== path) {
              onOpenDocument(resolved.specification_id, resolved.relative_path);
            }
          }
        },
        (error: unknown) => {
          setLinkFailure(describeFailure(error));
        },
      );
    },
    [specification.id, path, onOpenDocument, openReference],
  );
  // A web or mail link opens in the system's default application; the core checks it again.
  const openExternal = useCallback((url: string) => {
    setLinkFailure(null);
    openExternalLink(url).catch((error: unknown) => {
      setLinkFailure(describeFailure(error));
    });
  }, []);
  // "Open in external app" on a link: a document of this specification through the core's checked
  // external opening (the saved editor on macOS, else the system association); a file the document
  // links outside the specification is resolved by the core first, and opens externally unless it
  // is a document of a specification, which then opens externally the same way.
  const openLinkExternally = useCallback(
    (link: FrameLink) => {
      setLinkFailure(null);
      const failed = (error: unknown) => {
        setLinkFailure(describeFailure(error));
      };
      if (link.kind === "document") {
        openDocumentExternally(specification.id, link.path, "preferred_editor").catch(failed);
      } else if (link.kind === "citation") {
        openReference(specificationOwner(specification.id), `${link.path}#L${String(link.line)}`)
          .then((target) =>
            "Specification" in target
              ? openDocumentExternally(
                  target.Specification.specification_id,
                  target.Specification.relative_path,
                  "preferred_editor",
                )
              : undefined,
          )
          .catch(failed);
      } else {
        openExternal(link.url);
      }
    },
    [specification.id, openExternal, openReference],
  );
  const revealed = useCallback((serial: number) => {
    setReveal((current) => (current?.serial === serial ? null : current));
  }, []);
  // A heading or cited line another view asked for (a `#` reference chip, SPEC-018 REQ-121.3, or a
  // file citation) is shown like an in-document link once this reader shows its document; the
  // request is then taken.
  useEffect(() => {
    if (
      documentReveal === null ||
      documentReveal.document.specificationId !== specification.id ||
      documentReveal.document.path !== path
    ) {
      return;
    }
    takeDocumentReveal(documentReveal.serial);
    if ("anchor" in documentReveal) {
      setReveal({ path, anchor: documentReveal.anchor, serial: ++revealSerial.current });
    } else {
      setCitedLine({ path, ...documentReveal.line });
    }
  }, [documentReveal, specification.id, path, takeDocumentReveal]);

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

  // The discussions of this document: a marker on each passage an inline discussion (or an unposted
  // one) is attached to, which opens its thread in the Discussions panel, and the pointer mode that
  // starts a discussion on a target or, while one is being reattached, picks its new passage.
  const {
    anchors,
    draftAnchors,
    unposted,
    reattach,
    reveal: revealRequest,
    openId,
    canComment,
    actions: {
      beginInlineDraft,
      cancelReattach,
      forgetEmptyDraft,
      openDiscussion,
      openDraft,
      selectAtPassage,
      showDraftInDocument,
      revealed: passageRevealed,
      insertInOpenComposer,
    },
  } = useDocumentDiscussions();
  const [reattachFailure, setReattachFailure] = useState<string | null>(null);
  const [repairFailure, setRepairFailure] = useState<string | null>(null);
  const [startFailure, setStartFailure] = useState<string | null>(null);
  const [referenceFailure, setReferenceFailure] = useState<string | null>(null);
  const shownRevision = result?.kind === "text" ? result.snapshot.revision : null;
  const review = useReaderReview(specification.id, path, shownRevision, document.title, onOpenDocument);
  const shownSpans = result?.kind === "text" ? result.snapshot.source_spans : null;
  // The source map of the shown revision, built once per reading.
  const sourceMap = useMemo(
    () =>
      shownRevision === null || shownSpans === null
        ? null
        : new SourceSpanMap(path, shownRevision, shownSpans),
    [path, shownRevision, shownSpans],
  );
  // A cited line is shown, in Read and in Source, once the cited document's reading exists. A
  // reading of another revision means the document changed since the core checked the line, so the
  // line is not shown.
  useEffect(() => {
    if (citedLine === null || sourceMap === null || sourceMap.relativePath !== citedLine.path) return;
    if (shownCitation.current === citedLine) return;
    shownCitation.current = citedLine;
    if (sourceMap.revision !== citedLine.revision) return;
    if (mode === "source") {
      setSourceReveal({ byte: citedLine.start, serial: ++revealSerial.current });
      return;
    }
    // A line with no rendered text of its own (a blank line, a code fence) shows the passage nearest it.
    const span =
      sourceMap.covered(citedLine.start, citedLine.end)?.first ?? sourceMap.nearest(citedLine.start);
    if (span !== null) {
      setReveal({ path: citedLine.path, span, serial: ++revealSerial.current });
    }
  }, [citedLine, sourceMap, mode]);
  const sourceRevealed = useCallback((serial: number) => {
    setSourceReveal((current) => (current?.serial === serial ? null : current));
  }, []);
  // The passages of posted and unposted discussions in the shown revision, mapped once; markers,
  // passage ends and pins all derive from them.
  const postedPassages = useMemo(
    () => (sourceMap === null ? [] : anchoredSpans(anchors.anchors, sourceMap)),
    [anchors.anchors, sourceMap],
  );
  const draftPassages = useMemo(
    () => (sourceMap === null ? [] : anchoredSpans(draftAnchors, sourceMap)),
    [draftAnchors, sourceMap],
  );
  const { markers, endSpans } = useMemo(() => {
    const starts: Record<string, number> = {};
    const ends: Record<string, number> = {};
    for (const passage of [...postedPassages, ...draftPassages]) {
      starts[passage.id] = passage.startSpan;
      ends[passage.id] = passage.endSpan;
    }
    return { markers: starts, endSpans: ends };
  }, [postedPassages, draftPassages]);
  // In a shared or joined specification a pin shows who started its discussion, the person too.
  const sharing = useSharing(specification.id).sharing;
  const savedName = useSavedDisplayName();
  const collaborating = sharing !== null && isCollaborating(sharing.share, sharing.replica);
  const pinSelfName = collaborating ? savedName : null;
  const ownPin = useOwnKeyPin();
  // The anchored discussions in the text (SPEC-015 REQ-090.6): a pin at the end of each passage.
  const pins = useMemo(
    () =>
      discussionPins(
        [
          ...postedPassages.flatMap((anchored) => {
            const summary = anchors.summaries.get(anchored.id);
            return summary === undefined ? [] : [{ anchored, summary }];
          }),
          ...draftPassages.map((anchored) => ({ anchored, summary: null })),
        ],
        pinSelfName,
        ownPin,
      ),
    [postedPassages, draftPassages, anchors.summaries, pinSelfName, ownPin],
  );
  const reattaching = reattach?.specificationId === specification.id ? reattach : null;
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
  // and where the target is. The Discussions panel shows that discussion once it is posted.
  const viewerSelectionGeneration = useRef(0);
  const [pointedDraft, setPointedDraft] = useState<{
    path: string;
    revision: string;
    draftId: string;
    rect: TargetRect;
    kind: CommentTargetKind;
  } | null>(null);
  if (pointedDraft && (pointedDraft.path !== path || pointedDraft.revision !== shownRevision)) {
    setPointedDraft(null);
  }
  // A floating comment can disappear on navigation without an explicit Cancel.
  const forgetPointed = useRef(forgetEmptyDraft);
  useEffect(() => {
    forgetPointed.current = forgetEmptyDraft;
  }, [forgetEmptyDraft]);
  useEffect(() => {
    if (!pointedDraft) return;
    const forget = forgetPointed.current;
    const release = () => {
      forget(pointedDraft.draftId);
    };
    window.addEventListener("pagehide", release);
    return () => {
      window.removeEventListener("pagehide", release);
      release();
    };
  }, [pointedDraft]);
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
      const draftId = crypto.randomUUID();
      const generation = viewerSelectionGeneration.current;
      const isCurrent = () => viewerSelectionGeneration.current === generation;
      const start = async () => {
        const range = await resolveRenderedSelection(specification.id, path, shownRevision, target.selection);
        if (!isCurrent()) return;
        const draft = await startInlineDiscussionDraft(
          specification.id,
          draftId,
          path,
          shownRevision,
          range,
          target.diagramPlace,
        );
        const preferences = { ...draft.composer_preferences, to: { kind: target.mode } as const };
        const anchor = await preparePassage(draft, preferences, isCurrent);
        if (composers.isReplaced(draft.id) || !isCurrent()) return;
        setStartFailure(null);
        beginInlineDraft({ ...draft, composer_preferences: preferences }, anchor);
        // A target the frame could not measure opens its composer in the Discussions panel instead.
        const kind = anchor?.original.kind === "WholeDiagram" ? "diagram" : target.kind;
        if (target.rect === null) {
          setPointedDraft(null);
          openDraft(draft.id);
        } else {
          setPointedDraft({ draftId: draft.id, rect: target.rect, kind, path, revision: shownRevision });
        }
      };
      start().catch((error: unknown) => {
        if (isCurrent() && !composers.isReplaced(draftId)) setStartFailure(describeFailure(error));
      });
    },
    [shownRevision, specification.id, path, beginInlineDraft, openDraft, composers],
  );
  // Reference in message (SPEC-018 D19): the core writes the passage's reference and the open
  // discussion's composer receives it as a chip.
  const referenceSelection = useCallback(
    (selection: RenderedSelection) => {
      if (shownRevision === null) return;
      setSelection(null);
      const reference = async () => {
        const range = await resolveRenderedSelection(specification.id, path, shownRevision, selection);
        const candidate = await passageReference(specification.id, path, shownRevision, range);
        await insertInOpenComposer(insertionForReference(candidate));
        setReferenceFailure(null);
      };
      reference().catch((error: unknown) => {
        setReferenceFailure(describeFailure(error));
      });
    },
    [shownRevision, specification.id, path, insertInOpenComposer],
  );
  // Extension selections already name UTF-16 offsets of the saved source. They never use the
  // renderer's span map; the core validates their revision and creates the same source anchors.
  const viewerSnapshot =
    result?.kind === "text" && result.snapshot.viewer !== null && mode === "read" ? result.snapshot : null;
  const viewerPluginId = viewerSnapshot?.viewer?.plugin_id ?? null;
  const viewerIdentity = JSON.stringify(viewerSnapshot?.viewer);
  const peerDraft = !collaborating ? undefined : sharing.replica ? "text" : "images";
  const {
    reviewDraft,
    reviewLink,
    dialog: viewerReview,
  } = useViewerReview(
    JSON.stringify([
      specification.id,
      path,
      shownRevision,
      viewerIdentity,
      canComment,
      reattaching !== null,
      peerDraft,
    ]),
  );
  useEffect(
    () => () => {
      // Navigation, permission changes and unmounting invalidate pending presentation actions.
      viewerSelectionGeneration.current += 1;
    },
    [specification.id, path, shownRevision, canComment, reattaching, viewerIdentity, peerDraft],
  );
  const referenceViewerSelection = useCallback(
    async (selection: DocumentSelection) => {
      if (shownRevision === null || !canComment || reattaching !== null || openId === null) {
        throw new Error("Open a discussion or draft before referencing this element in chat.");
      }
      const generation = viewerSelectionGeneration.current;
      const candidate = await passageReference(specification.id, path, shownRevision, selection);
      if (viewerSelectionGeneration.current !== generation) {
        throw new Error("The document or its permissions changed. Select the element again.");
      }
      await insertInOpenComposer(insertionForReference(candidate));
    },
    [shownRevision, canComment, reattaching, openId, specification.id, path, insertInOpenComposer],
  );
  const refineViewerSelection = useCallback(
    async (selection: DocumentSelection, context?: ViewerAskContext, proposed?: ViewerDraft) => {
      if (shownRevision === null || !canComment || reattaching !== null) {
        throw new Error("This document cannot start an agent draft right now.");
      }
      const generation = viewerSelectionGeneration.current;
      const requireCurrent = () => {
        if (viewerSelectionGeneration.current !== generation) {
          throw new Error("The document or its permissions changed. Select the element again.");
        }
      };
      if (!viewerSnapshot?.viewer) throw new Error("Reopen the document to start this draft.");
      const files = proposed
        ? await reviewDraft(proposed, context, {
            extension: viewerSnapshot.viewer.plugin_name,
            path,
            passage: viewerSnapshot.source.slice(selection.start_utf16, selection.end_utf16),
          })
        : [];
      requireCurrent();
      const draftId = crypto.randomUUID();
      const peers = proposed?.recipient === "peers";
      const draft =
        context === undefined && proposed === undefined
          ? await startInlineDiscussionDraft(specification.id, draftId, path, shownRevision, selection)
          : await startViewerDraft({
              draft_id: draftId,
              owner_only: proposed?.recipient === "agent",
              specification_id: specification.id,
              plugin_id: viewerSnapshot.viewer.plugin_id,
              relative_path: path,
              expected_revision: shownRevision,
              selection,
              context: context ?? null,
              ...(proposed ? { reviewed_body: proposed.message } : {}),
            });
      if (composers.isReplaced(draft.id)) return;
      const to = peers ? ({ kind: "chat" } as const) : ({ kind: "own_agent" } as const);
      const preferences = { ...draft.composer_preferences, to };
      if (proposed) {
        // The reviewed message, recipient, source and context already committed together.
        // Queue the approved pictures against that draft even if the reader moved meanwhile.
        if (
          draft.visibility !== (peers ? "Everyone" : "OnlyMe") ||
          !sameRecipient(to, draft.composer_preferences.to)
        ) {
          throw new Error("The draft audience changed. Review the draft again.");
        }
        if (files.length > 0) composers.session(draft).addAttachments(files, false);
      }
      const anchor = await preparePassage(
        draft,
        preferences,
        () => viewerSelectionGeneration.current === generation,
      );
      requireCurrent();
      if (composers.isReplaced(draft.id)) return;
      beginInlineDraft({ ...draft, composer_preferences: preferences }, anchor);
      setPointedDraft(null);
      openDraft(draft.id);
    },
    [
      shownRevision,
      canComment,
      reattaching,
      specification.id,
      path,
      viewerSnapshot,
      reviewDraft,
      beginInlineDraft,
      openDraft,
      composers,
    ],
  );
  // Ask your agent from a viewer: the request goes to the viewer's discussion of this document in the
  // background; no composer and no panel opens. The core checks the revision and the extension.
  const viewerAskRows = useViewerAsks(specification.id, path, viewerPluginId);
  const frameAsks = useMemo(
    () => (viewerAskRows === null ? undefined : viewerAgentAsks(viewerAskRows)),
    [viewerAskRows],
  );
  // Offered only while a viewer draws the shown revision; the frame gets it only while comments are
  // possible.
  const askViewerSelection = useMemo(
    () =>
      viewerPluginId === null || shownRevision === null
        ? undefined
        : async (
            selection: DocumentSelection,
            text: string,
            conversation: ViewerConversation,
            context?: ViewerAskContext,
            snapshotTarget?: string,
          ) => {
            const receipt = await askFromViewer(
              {
                submission_id: crypto.randomUUID(),
                specification_id: specification.id,
                plugin_id: viewerPluginId,
                relative_path: path,
                expected_revision: shownRevision,
                selection,
                text,
                conversation,
                context: context ?? null,
              },
              snapshotTarget,
            );
            return {
              discussion: receipt.conversation_id,
              conversation: receipt.continued ? ("continued" as const) : ("started" as const),
            };
          },
    [shownRevision, viewerPluginId, specification.id, path],
  );
  const decideViewerChange = useCallback(
    async (discussion: string, decision: ViewerDecisionRequest["decision"]) => {
      const ask = viewerAskRows?.find((row) => row.conversation_id === discussion);
      if (ask === undefined) throw new Error("This viewer didn’t ask in that discussion.");
      await decideViewerAsk(ask, decision);
    },
    [viewerAskRows],
  );
  // One repair request per saved diagram; another click focuses its retained draft or discussion.
  const repairDrafts = useRef(new Map<string, string>());
  const repairStarting = useRef(false);
  const repairView = useRef<{
    surface: SurfaceContent | null;
    canComment: boolean;
    reattaching: typeof reattaching;
  } | null>(null);
  useEffect(() => {
    repairView.current = { surface, canComment, reattaching };
    return () => {
      repairView.current = null;
    };
  }, [surface, canComment, reattaching]);
  const repairDiagram = useCallback(
    (span: number, error: string, frameIsCurrent: () => boolean) => {
      const isCurrent = () =>
        repairView.current?.surface === surface &&
        repairView.current.canComment &&
        repairView.current.reattaching === null &&
        frameIsCurrent();
      if (
        shownRevision === null ||
        !canComment ||
        reattaching !== null ||
        !isCurrent() ||
        repairStarting.current
      )
        return;
      const repairKey = JSON.stringify([specification.id, path, shownRevision, span]);
      const existingId = repairDrafts.current.get(repairKey);
      const existing = existingId === undefined ? undefined : composers.peek(existingId);
      if (existing !== undefined && existingId !== undefined) {
        if (existing.draft.conversation_id === null) openDraft(existingId);
        else openDiscussion(existing.draft.conversation_id);
        return;
      }
      repairStarting.current = true;
      const draftId = crypto.randomUUID();
      const start = async () => {
        const model = await effectiveDiagramRepairDefaults();
        if (!isCurrent()) return;
        if (model === null)
          throw new Error("Choose a model and reasoning in Settings → Diagram repair, then try again.");
        const range = await resolveRenderedSelection(specification.id, path, shownRevision, {
          start_span: span,
          start_offset: 0,
          end_span: span,
          end_offset: 0,
        });
        if (!isCurrent()) return;
        if (range.kind !== "Diagram" || range.end_utf16 <= range.start_utf16) {
          throw new Error("The repair target is not a complete diagram in the displayed revision.");
        }
        const draft = await startInlineDiscussionDraft(specification.id, draftId, path, shownRevision, range);
        // An admitted draft stays available through navigation; only this reading may submit it.
        if (composers.isReplaced(draft.id)) return;
        const session = composers.session(draft);
        repairDrafts.current.set(repairKey, draft.id);
        const prepared = session.prepareDiagramRepair(error, model);
        const {
          projection: preparedProjection,
          to: preparedTo,
          model: preparedModel,
        } = session.getSnapshot();
        let anchor: DiscussionAnchor | null = null;
        try {
          anchor = await readDraftAnchor(draft.id);
          if (anchor === null || anchor.original.kind !== "WholeDiagram") {
            throw new Error(
              "The diagram discussion has no verified whole-diagram anchor. Your draft is retained.",
            );
          }
        } finally {
          // Expose the composer only after the asynchronous anchor check settles, including failure.
          if (!composers.isReplaced(draft.id)) {
            const retained = session.getSnapshot();
            beginInlineDraft(retained.draft, anchor);
            if (isCurrent()) {
              if (retained.draft.conversation_id === null) openDraft(draft.id);
              else openDiscussion(retained.draft.conversation_id);
            }
          }
        }
        if (composers.isReplaced(draft.id)) return;
        if (!isCurrent()) {
          await session.save();
          return;
        }
        if (!prepared) throw new Error("The diagram request could not be prepared. Your draft is retained.");
        const current = session.getSnapshot();
        // Other composer views may edit or send this session while the anchor read is pending.
        // The repair click authorizes only the prepared request; a changed draft needs a new send.
        if (current.draft.conversation_id !== null) return;
        if (
          current.projection !== preparedProjection ||
          current.to !== preparedTo ||
          current.model !== preparedModel ||
          current.posting ||
          current.submissionPending
        ) {
          throw new Error(
            "The diagram draft changed before repair could start. Your input is retained; review it and send when ready.",
          );
        }
        setRepairFailure(null);
        setPointedDraft(null);
        setPointerMode(null);
        await session.submit();
        const settled = session.getSnapshot();
        if (settled.failure !== null) throw new Error(settled.failure);
        if (isCurrent() && settled.draft.conversation_id !== null) {
          openDiscussion(settled.draft.conversation_id);
        }
      };
      start()
        .catch((error: unknown) => {
          if (isCurrent() && !composers.isReplaced(draftId)) setRepairFailure(describeFailure(error));
        })
        .finally(() => {
          repairStarting.current = false;
        });
    },
    [
      surface,
      shownRevision,
      specification.id,
      path,
      canComment,
      reattaching,
      composers,
      beginInlineDraft,
      openDraft,
      openDiscussion,
      setPointerMode,
    ],
  );
  // The discussion open in the panel, when this document holds its passage: its marker is the
  // focused one.
  const focusedId = openId !== null && openId in markers ? openId : null;
  const pointedCard =
    pointedDraft === null ? undefined : unposted.find((draft) => draft.id === pointedDraft.draftId);
  const cancelPointedDraft = useCallback(() => {
    setPointedDraft(null);
  }, []);
  // The composer became its discussion, which the panel now shows: pointing is done.
  const pointedPosted = useCallback(
    (receipt: SubmitReceipt) => {
      setPointedDraft(null);
      setPointerMode(null);
      openDiscussion(receipt.conversation_id);
    },
    [setPointerMode, openDiscussion],
  );
  const canStart = shownRevision !== null && canComment;
  // What pointing does: nothing, or choose the passage a reattachment waits for, or start a discussion.
  const interaction: "none" | "reattach" | "start" =
    shownRevision === null ? "none" : reattaching !== null ? "reattach" : canStart ? "start" : "none";
  // The frame points while the person chose a mode, and while a reattachment waits for its passage.
  // An open composer pauses it: Escape there cancels the composer first.
  const framePointerMode: PointerMode | null =
    pointedCard !== undefined || interaction === "none"
      ? null
      : interaction === "reattach"
        ? "chat"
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
      : (draftAnchors.get(pointedCard.id)?.original.selected_source ?? null);
  const offersSelection = framePointerMode === null && canStart;
  const overlay = useMemo(() => {
    if (pointedCard !== undefined && pointedDraft !== null) {
      return (
        <CommentComposer
          draft={pointedCard}
          rect={pointedDraft.rect}
          kind={pointedDraft.kind}
          diagramPlace={draftAnchors.get(pointedCard.id)?.original.diagram_place ?? null}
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
          startNewDiscussion({
            mode: chosen,
            kind: "selection",
            selection: selected.selection,
            rect,
            diagramPlace: null,
          });
        }}
        onReference={
          openId === null
            ? null
            : () => {
                referenceSelection(selected.selection);
              }
        }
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
    openId,
    referenceSelection,
    draftAnchors,
  ]);
  // A marker opens its discussion's thread (or unposted composer) in the Discussions panel.
  const openMarker = useCallback(
    (ids: readonly string[]) => {
      const first = ids[0];
      if (first === undefined) return;
      if (draftAnchors.has(first)) openDraft(first);
      else openDiscussion(first);
    },
    [draftAnchors, openDraft, openDiscussion],
  );
  const surfaceDiscussions = useMemo<ContentDiscussions>(
    () => ({
      markers,
      pins,
      endSpans,
      overviewMarkers,
      onOverviewMarker: (id: string) => {
        if (anchors.anchors.has(id)) {
          selectAtPassage(id);
        } else {
          openDraft(id);
          showDraftInDocument(id);
        }
      },
      focused: focusedId,
      reveal:
        revealRequest === null
          ? null
          : { id: revealRequest.conversationId, path: revealRequest.path, serial: revealRequest.serial },
      onRevealed: passageRevealed,
      onMarker: openMarker,
      pointerMode: framePointerMode,
      onPointerModeRequest,
      onTarget,
      onSelection,
      onRepairDiagram: repairDiagram,
      overlay,
    }),
    [
      markers,
      pins,
      endSpans,
      overviewMarkers,
      anchors.anchors,
      selectAtPassage,
      openDraft,
      showDraftInDocument,
      focusedId,
      revealRequest,
      passageRevealed,
      openMarker,
      framePointerMode,
      onPointerModeRequest,
      onTarget,
      onSelection,
      repairDiagram,
      overlay,
    ],
  );

  if (document.kind === "Unsupported") {
    return (
      <section className="document-reader" aria-label={document.title}>
        {review.toolbar}
        <UnsupportedFileView specification={specification} document={document} />
      </section>
    );
  }
  const showsSurface = document.kind === "Markdown" || document.kind === "Image";
  // An enabled extension that claims the file's suffix draws it in Read; Source is the file's text.
  // The inventory entry offers Read; the frame follows the snapshot just read, so an entry not yet
  // refreshed after the extension was turned off never draws a frame the core now refuses.
  const showsSource = mode === "source" && result?.kind === "text";
  // A rendered design or canvas is not searched by the find bar: only its source is.
  const findsShownDocument =
    canFind && ((document.kind !== "Design" && document.kind !== "Canvas") || mode === "source");
  const findShown = find.open && findsShownDocument;
  const showsDesign = document.kind === "Design" && mode === "read" && result?.kind === "text";
  const showsCanvas = document.kind === "Canvas" && mode === "read" && result?.kind === "text";

  return (
    <section
      ref={readerSection}
      className="document-reader"
      aria-label={document.title}
      tabIndex={0}
      onKeyDownCapture={(event) => {
        // Ctrl+Z (Cmd+Z) cancels a held review decision while its notice shows. It comes first, before
        // the design keys a design's surface handles below this element (SPEC-024 design §14).
        const target = event.target;
        if (target instanceof Element && target.closest("dialog")) return;
        if (
          review.undoable &&
          (event.ctrlKey || event.metaKey) &&
          !event.shiftKey &&
          !event.altKey &&
          event.key.toLowerCase() === "z" &&
          !event.nativeEvent.isComposing &&
          !inTextField(target)
        ) {
          event.preventDefault();
          review.undo();
        }
      }}
      onKeyDown={(event) => {
        const target = event.target;
        if (event.defaultPrevented || event.altKey || event.nativeEvent.isComposing || inTextField(target))
          return;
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
        } else if (event.key === "Escape") {
          // Full screen ends first, then pointing; then the find bar, which belongs to the document
          // the focus is in; then design mode (REQ-174.2).
          if (design.fullScreen) {
            event.preventDefault();
            design.setFullScreen(false);
          } else if (viewerFullScreen.fullScreen) {
            event.preventDefault();
            viewerFullScreen.setFullScreen(false);
          } else if (pointerMode !== null) {
            event.preventDefault();
            setPointerMode(null);
          } else if (findShown) {
            event.preventDefault();
            closeFind();
          } else if (design.designMode) {
            event.preventDefault();
            design.done();
          }
        }
      }}
    >
      {review.toolbar}
      {result?.kind === "failed" && (
        <>
          <InlineNotice title="Couldn’t open the document">{result.message}</InlineNotice>
          <NativeAppActions specification={specification} document={document} />
        </>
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
      {referenceFailure !== null && (
        <InlineNotice
          title="Couldn’t reference the selection"
          onDismiss={() => {
            setReferenceFailure(null);
          }}
        >
          {referenceFailure}
        </InlineNotice>
      )}
      {repairFailure !== null && (
        <InlineNotice
          title="Couldn’t repair the diagram"
          onDismiss={() => {
            setRepairFailure(null);
          }}
        >
          {repairFailure}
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
          title="Link couldn’t be opened"
          onDismiss={() => {
            setLinkFailure(null);
          }}
        >
          {linkFailure}
        </InlineNotice>
      )}
      {referenceConfirmation}
      {showsSource && document.kind === "Canvas" && (
        <CanvasSourceNotice
          specificationId={specification.id}
          path={path}
          revision={result.snapshot.revision}
        />
      )}
      <div className="reader-views">
        {result === null && <LoadingBar />}
        {result === null && <LoadingStatus>Loading document…</LoadingStatus>}
        {showsSurface && (
          <ContentSurface
            title={document.title}
            readingKind="document"
            content={surface}
            hidden={mode === "source"}
            zoom={zoom}
            positions={positions}
            reveal={reveal}
            onRevealed={revealed}
            onOpenDocument={openLink}
            onOpenFileCitation={openCitation}
            onOpenExternalLink={openExternal}
            onOpenLinkExternally={openLinkExternally}
            onFindTarget={setReadTarget}
            onEscape={findShown ? closeFind : undefined}
            suggestions={review.suggestions}
            {...(document.kind === "Markdown" ? { discussions: surfaceDiscussions } : {})}
            reading={persistedReading}
          />
        )}
        {showsDesign && (
          <DesignSurface
            specification={specification}
            documents={documents}
            path={path}
            revision={result.snapshot.revision}
            title={document.title}
            onOpenDocument={onOpenDocument}
            onEscape={escapeFromDesignFrame}
          />
        )}
        {showsCanvas && (
          <CanvasSurface
            specification={specification}
            path={path}
            revision={result.snapshot.revision}
            onShowSource={showSource}
            onOpenDocument={onOpenDocument}
          />
        )}
        {viewerReview}
        {viewerSnapshot?.viewer != null && (
          <PluginViewerFrame
            key={JSON.stringify([
              viewerSnapshot.viewer.plugin_id,
              viewerSnapshot.viewer.entry,
              viewerSnapshot.viewer.checksum,
              viewerSnapshot.viewer.private_installation,
              ...(viewerSnapshot.viewer.private_state ? [specification.id, path] : []),
            ])}
            specificationId={specification.id}
            viewer={viewerSnapshot.viewer}
            title={document.title}
            document={{ path, source: viewerSnapshot.source, revision: viewerSnapshot.revision }}
            pointerMode={framePointerMode === "own_agent" ? "own_agent" : null}
            onPointerModeRequest={onPointerModeRequest}
            onReference={
              canComment && reattaching === null && openId !== null ? referenceViewerSelection : undefined
            }
            onRefine={canComment && reattaching === null ? refineViewerSelection : undefined}
            onOpenLink={reviewLink}
            onCompose={canComment && reattaching === null ? refineViewerSelection : undefined}
            peerDraft={peerDraft}
            onAsk={canComment && reattaching === null ? askViewerSelection : undefined}
            asks={frameAsks}
            onOpenDiscussion={openDiscussion}
            onDecide={decideViewerChange}
            fullScreen={viewerFullScreen.fullScreen}
            onFullScreenRequest={viewerFullScreen.available ? viewerFullScreen.setFullScreen : undefined}
          />
        )}
        {showsSource && (
          <LazySourceView
            text={result.snapshot.source}
            documentKey={key}
            zoom={zoom}
            positions={positions}
            onFindTarget={setSourceTarget}
            reveal={sourceReveal}
            onRevealed={sourceRevealed}
          />
        )}
        {findShown && (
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

/** Leave a saved question intact on navigation. Release only a still-empty, unopened
 * passage at the revision we created if the reader moves or the anchor fails to load. */
async function preparePassage(
  draft: Draft,
  preferences: Draft["composer_preferences"],
  isCurrent: () => boolean,
): Promise<DiscussionAnchor | null> {
  let ready = false;
  try {
    if (!isCurrent()) return null;
    if (!sameRecipient(preferences.to, draft.composer_preferences.to)) {
      await saveComposerPreferences(draft.id, preferences);
      if (!isCurrent()) return null;
    }
    const anchor = await readDraftAnchor(draft.id);
    ready = isCurrent();
    return anchor;
  } finally {
    if (!ready && !draft.body && !draft.viewer_contexts.length) {
      await releaseEmptyInlineDraft(draft.id, draft.revision);
    }
  }
}

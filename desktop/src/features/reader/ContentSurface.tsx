import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import rendererProtocol from "../../../../renderer/protocol.json";
import { InlineNotice, LoadingStatus } from "../../components";
import { runForwardedShortcut } from "../../app/appCommands";
import { focusNextRegion } from "../../app/regionCycle";
import { type OpenAttachmentRequest, parseOpenAttachment } from "../../ipc/attachments";
import { checkFrameMessage, rendererDocumentUrl } from "../../ipc/content";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import { type RunFailureAction, isRunFailureAction } from "../agent/runPresentation";
import { discussionTether, useTetherActive } from "../discussions/tetherEnds";
import {
  type CommentTarget,
  type PointerMode,
  type SelectedPassage,
  parseCommentTarget,
  parsePointerMode,
  parseSelectedPassage,
} from "./commentTarget";
import { ContentFrameChannel, type FrameDiagnostic } from "./contentFrame";
import { type MessageSelection, parseMessageSelection } from "./messageSelection";
import { type DiagramReport, DiagramControls, parseDiagramReport } from "./DiagramControls";
import { copyFrameText } from "./frameCopy";
import { type FrameLink, type LinkMenuRequest, linkMenuActions, parseLinkMenu } from "./frameLinks";
import type { DiscussionPin } from "./discussionPins";
import type { FindResult, FindStep, FindTarget } from "./FindBar";
import {
  type DocumentHeightReport,
  DocumentHeightOrder,
  parseDocumentHeight,
  trailingSpace,
} from "./hostScrolling";
import { parseOpenPinReport } from "./openPinReport";
import type { DocumentKey, ReadingPositions } from "./readerState";
import { parseInlineSlots, type SlotRect } from "./inlineSlotPlacement";
import { LinkMenu } from "./LinkMenu";
import { ReaderOverview, type OverviewMark } from "./ReaderOverview";
import { framePresentation, type ReadingKind, themeFonts } from "./readingPresentation";
import { parseScrollOverview, type ScrollOverviewReport } from "./scrollOverview";
import { useReadingPreferences } from "./useReadingPreferences";

/** Diagnostics kept on screen; older ones are dropped. */
const shownDiagnostics = 3;

/** What the content surface renders: renderer markup of one document. */
export interface SurfaceContent {
  document: DocumentKey;
  markup: string;
}

/**
 * A heading (`anchor`) or the source span of a cited line (`span`, an index into the document's
 * source spans) to scroll to once `path` is shown; `serial` tells a repeated request from a stale one.
 */
export type AnchorReveal = { path: string; serial: number } & ({ anchor: string } | { span: number });

/**
 * What a content surface shows of discussions: the markers on the blocks of the shown document,
 * which discussion is open, a passage to bring into view, and the pointer mode in which the person
 * points at a word, an element or a selection to start a discussion there (or, while one is
 * reattached, to pick its new passage). The markers' placement is the shared renderer's; the app
 * only says which source span each discussion is on.
 */
export interface ContentDiscussions {
  /** Marker id (a discussion id) to the index of the source span it is on. */
  markers: Readonly<Record<string, number>>;
  /**
   * The anchored discussions drawn in the text (SPEC-015 REQ-090.6): a tinted passage with a pin at
   * its end, which chooses its marker like `onMarker`. Without pins the renderer draws block markers.
   */
  pins?: readonly DiscussionPin[];
  /** Marker id to the index of the last source span its passage covers (overview extents). */
  endSpans?: Readonly<Record<string, number>>;
  /** The markers shown on the overview track, with their names and whether they need the person. */
  overviewMarkers?: readonly { id: string; label: string; needsYou: boolean }[];
  /** Opens the discussion of an overview mark. */
  onOverviewMarker?: (id: string) => void;
  /** The marker of the open discussion, or `null`. */
  focused: string | null;
  /** Bring this discussion's block into view once `path` is shown; `serial` tells repeats apart. */
  reveal: { id: string; path: string; serial: number } | null;
  onRevealed: (serial: number) => void;
  /** The person chose a marker; every discussion id on its block, the chosen one first. */
  onMarker: (ids: readonly string[]) => void;
  /** The frame's pointer mode (REQ-090), or `null` outside it. */
  pointerMode: PointerMode | null;
  /** C, A, E or Escape pressed in the frame asked for this pointer mode (`null`: leave it). */
  onPointerModeRequest: (mode: PointerMode | null) => void;
  /** When set, the person's targets arrive here (a click, a drag or Enter in pointer mode, or C, A, E on a selection). */
  onTarget: ((target: CommentTarget) => void) | null;
  /** The reader's text selection changed (`null`: none), with its rectangle in the scroll content. */
  onSelection?: (passage: SelectedPassage | null) => void;
  /** An explicit repair action; `isCurrent` protects asynchronous work from a replaced reading. */
  onRepairDiagram?: (sourceSpan: number, error: string, isCurrent: () => boolean) => void;
  /**
   * Content laid over the document at scroll-content coordinates: the floating
   * composer at a target and the bar a selection offers. Only its own elements take pointer input.
   */
  overlay?: ReactNode;
}

/** Core inert markup in flow, with host controls in a separately reserved, unscaled slot. */
export interface ContentSuggestions {
  /** `label` names the slot's overview mark; `onOpen` reveals the slot from it. */
  slots: readonly {
    id: string;
    spanIndex: number;
    markup: string;
    controls: ReactNode;
    /** Measured host controls can reserve their full height; document decisions use 30 px. */
    controlsHeight?: number;
    label?: string;
    onOpen?: () => void;
  }[];
  reveal: { id: string; serial: number } | null;
  onRevealed: (serial: number) => void;
}

interface ContentSurfaceProps {
  title: string;
  content: SurfaceContent | null;
  /** Active transcript work bodies, refreshed within the current document generation. */
  workUpdates?: readonly { runId: string; markup: string }[];
  /** The surface stays mounted, keeping its scroll position, while another view covers it. */
  hidden: boolean;
  zoom: number;
  positions: ReadingPositions;
  reveal: AnchorReveal | null;
  onRevealed: (serial: number) => void;
  /** The user followed a link to another document of the specification; the core validated it. */
  onOpenDocument: (path: string, fragment: string | null) => void;
  /** A checked frame citation; the owning discussion resolves its authority in the core. */
  onOpenFileCitation?: (path: string, line: number) => void;
  /** The user followed a web or mail link; the owner opens it in the system's default application. */
  onOpenExternalLink?: (url: string) => void;
  /**
   * Opens what a document or file link names in an external application (the link menu's "Open in
   * external app"). Without it the surface offers no link menu: transcripts keep their own links.
   */
  onOpenLinkExternally?: (link: FrameLink) => void;
  /**
   * The text of a transcript message the person copies (`copyMessage`), as its author wrote it; the
   * surface writes it to the clipboard. Without it, copying a message fails visibly.
   */
  onCopyMessage?: (messageId: string) => Promise<string>;
  /** Opens the recorded input of the own-agent message the person chose in its hover row. */
  onShowInstructions?: (messageId: string) => void;
  /** The person chose Fork from here on an agent's message of a transcript. */
  onForkFromMessage?: ((messageId: string) => void) | undefined;
  /** The person chose the discussion the shown one was forked from. */
  onOpenForkSource?: (() => void) | undefined;
  /** Sends suggested reply `index` under the own-agent answer the person chose (`sendSuggestedReply`). */
  onSendSuggestedReply?: (messageId: string, index: number) => void;
  /** Sends the options `indices` the person chose under their own agent's latest answer (`chooseOptions`). */
  onChooseOptions?: (messageId: string, indices: number[]) => void;
  /** "Something else…" under an answer's options (`chooseOtherOption`): the owner focuses its composer. */
  onChooseOtherOption?: (messageId: string) => void;
  /**
   * The person chose the attachment with `digest` of a transcript message (`openAttachment`): an image opens the
   * preview, any other file opens in its application. The surface checks the generation and that it is shown.
   */
  onOpenAttachment?: (request: OpenAttachmentRequest) => void;
  /**
   * Retry, Open settings or Dismiss chosen in the failed state of the person's own agent turn in a
   * transcript (`runFailureAction`), for the run that work line names. Without it the choice does nothing.
   */
  onRunFailureAction?: (runId: string, action: RunFailureAction) => void;
  /**
   * Escape in the frame, when nothing in the frame used it: a transcript returns its discussion to the list, a
   * document closes its find bar while one is open.
   */
  onEscape?: (() => void) | undefined;
  /** Gives the find bar this surface's find; `null` when the surface goes away. */
  onFindTarget: (target: FindTarget | null) => void;
  /**
   * Whether the surface shows a document or a discussion's messages: the frame gets the matching
   * width setting (the line width or the discussion width).
   */
  readingKind: ReadingKind;
  /** Where a view never read before starts: at its top (documents) or its end (transcripts). */
  startAt?: "top" | "end";
  /**
   * Increases to ask a view that starts at its end to scroll there now and keep following what is
   * added (a transcript after its reader sent a message, wherever they had scrolled to).
   */
  endRequest?: number;
  discussions?: ContentDiscussions;
  suggestions?: ContentSuggestions;
  /**
   * Whether the end of the scroll content is in view (the content is scrolled to its end),
   * reported when it changes and afresh for each new content (read marking of transcripts).
   */
  onEndInView?: (visible: boolean) => void;
  /**
   * The document’s persisted reading (SPEC-015 Q2): where it was left, restored when a document
   * with no position of this window opens, and told where scrolling comes to rest.
   */
  reading?: ContentReading;
  /**
   * Content laid over a transcript at scroll-content coordinates, such as the bar a selection in a
   * message offers. Only its own elements take pointer input. A document passes its overlay through
   * `discussions` instead.
   */
  overlay?: ReactNode | undefined;
  /**
   * The person's selection inside one posted message of a transcript changed (`null`: there is none
   * any more), as the renderer reports it.
   */
  onMessageSelection?: ((selection: MessageSelection | null) => void) | undefined;
  /** The person chose a side-chat link below a message of a transcript (`openSideChat`). */
  onOpenSideChat?: ((conversationId: string) => void) | undefined;
  /**
   * A message of the transcript to bring into view, with the excerpt to highlight in it (or the whole
   * message when `excerpt` is `null` or no longer found there); `serial` tells a repeated request from a stale one.
   */
  messageReveal?: { messageId: string; excerpt: string | null; serial: number } | null | undefined;
  onMessageRevealed?: ((serial: number) => void) | undefined;
}

/** The persisted reading position of documents, in ten-thousandths of their scrollable height. */
export interface ContentReading {
  /** Where `document` was left; `null` when it was never read. */
  positionOf: (document: DocumentKey) => number | null;
  /** `document` rests at `position`. */
  onSettled: (document: DocumentKey, position: number) => void;
}

/** Further than any view scrolls; the surface clamps a saved position to the content. */
const endOfContent = rendererProtocol.limits.maximumDocumentHeight;

/**
 * How far from the end of its scroll content a view still counts as at the end: a fractional
 * display scale leaves the furthest scroll offset a fraction of a pixel short.
 */
const endTolerance = 2;

/** Whether `scroller` shows the end of its scroll content. */
function atScrollEnd(scroller: HTMLElement): boolean {
  return scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - endTolerance;
}

/** The persisted position of the end of a document. */
const endOfPersistedRange = 10_000;

/** How long scrolling rests before the reading position is kept and the frame told what it shows. */
const scrollSettleMilliseconds = 100;

function scrollBehavior(smooth: boolean): ScrollBehavior {
  return smooth && !window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "smooth" : "instant";
}

/** A rejection handler that shows what failed on the surface, like the calls that await their result. */
/** Each marker's last source span for the overview: its passage's end, or its own span without one. */
function overviewEndSpansOf(discussions: ContentDiscussions | undefined): Readonly<Record<string, number>> {
  return discussions?.endSpans ?? discussions?.markers ?? {};
}

function failureOf(report: (diagnostic: FrameDiagnostic) => void, what: string): (error: unknown) => void {
  return (error) => {
    report({ kind: "failed", message: `${what}: ${String(error)}` });
  };
}

function isFindResult(value: unknown): value is FindResult {
  const result = value as Partial<Record<keyof FindResult, unknown>> | null;
  return typeof result?.count === "number" && typeof result.current === "number";
}

function payloadField(payload: unknown, name: string): unknown {
  return typeof payload === "object" && payload !== null
    ? (payload as Record<string, unknown>)[name]
    : undefined;
}

/** The key press of a `shortcut` message, whose fields the core checked (`renderer_protocol.rs`). */
function shortcutPress(payload: unknown): KeyboardEventInit {
  return {
    key: payloadField(payload, "key") as string,
    code: payloadField(payload, "code") as string,
    shiftKey: payloadField(payload, "shift") === true,
    altKey: payloadField(payload, "alt") === true,
    ctrlKey: payloadField(payload, "control") === true,
    metaKey: payloadField(payload, "meta") === true,
  };
}

/** A report sequence the frame added to a call's result; 0 (none) when the result has none. */
function sequenceField(result: unknown, name: string): number {
  const value = payloadField(result, name);
  return typeof value === "number" && Number.isFinite(value) ? value : 0;
}

/**
 * The content surface (SPEC-008 T2.4, T2.9): the shared renderer in an opaque-origin iframe
 * (`sandbox="allow-scripts"`), loaded from the host's renderer protocol. The surface, not the frame,
 * owns vertical scrolling (`hostScrolling.ts`): the frame is as tall as its document and scrolls in
 * the surface's scroll container together with the diagram controls and the floating composer,
 * so they stay locked to the text without any message while scrolling. The frame reports its
 * document's height and asks the surface to scroll; the surface tells it what is visible.
 * This component sends the frame the theme (appearance and fonts), the magnification and the document
 * to render, keeps and restores the document's reading position, finds text in it, scrolls to a
 * heading and opens a link to another document, which the core validated. It shows what the host
 * rejected or the frame blocked. Rendering starts no other work. While the discussion tether is
 * drawn (`DiscussionTether`) and a discussion of the shown document is open, it asks the frame for
 * the open pin and hands it to the tether; otherwise the frame measures nothing for it.
 */
export function ContentSurface({
  title,
  content,
  workUpdates,
  hidden,
  zoom,
  positions,
  reveal,
  onRevealed,
  onOpenDocument,
  onOpenFileCitation,
  onOpenExternalLink,
  onOpenLinkExternally,
  onCopyMessage,
  onShowInstructions,
  onForkFromMessage,
  onOpenForkSource,
  onSendSuggestedReply,
  onChooseOptions,
  onChooseOtherOption,
  onOpenAttachment,
  onRunFailureAction,
  onEscape,
  onFindTarget,
  readingKind,
  startAt = "top",
  endRequest = 0,
  discussions,
  suggestions,
  onEndInView,
  reading,
  overlay,
  onMessageSelection,
  onOpenSideChat,
  messageReveal = null,
  onMessageRevealed,
}: ContentSurfaceProps) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const commentLayerRef = useRef<HTMLDivElement>(null);
  const getScroller = useCallback(() => scrollerRef.current, []);
  // The frame's size in the scroll content, which the frame's viewport fractions are of.
  const frameSize = useCallback(
    () => ({ width: frameRef.current?.clientWidth ?? 0, height: frameRef.current?.clientHeight ?? 0 }),
    [],
  );
  const trailingRef = useRef<HTMLDivElement>(null);
  const channelRef = useRef<ContentFrameChannel | null>(null);
  const [ready, setReady] = useState(false);
  const readyRef = useRef(false);
  const [diagnostics, setDiagnostics] = useState<FrameDiagnostic[]>([]);
  const [rendered, setRendered] = useState<DocumentKey | null>(null);
  const [renderedGeneration, setRenderedGeneration] = useState<string | null>(null);
  const [diagramReport, setDiagramReport] = useState<DiagramReport | null>(null);
  // The link menu asked for, with the content it was asked on: another document moves its place.
  const [linkMenu, setLinkMenu] = useState<{
    request: LinkMenuRequest;
    content: SurfaceContent | null;
  } | null>(null);
  const [overviewReport, setOverviewReport] = useState<ScrollOverviewReport | null>(null);
  const [slotReport, setSlotReport] = useState<{ generation: string; slots: readonly SlotRect[] } | null>(
    null,
  );
  const theme = useResolvedTheme();
  // The open discussion's pin is reported to the discussion tether while it is drawn in this window
  // and this surface shows the document of the open discussion.
  const tethers = useTetherActive() && !hidden && (discussions?.focused ?? null) !== null;
  const commentOverlay = discussions?.overlay ?? overlay;
  useLayoutEffect(() => {
    const element = commentLayerRef.current;
    const viewport = scrollerRef.current;
    if (!tethers || element === null || viewport === null) return;
    discussionTether.setOverlay({ element, viewport });
    return () => {
      discussionTether.clearOverlay(element);
    };
  }, [tethers, commentOverlay]);
  // What the frame's messages need, without recreating the channel when it changes.
  const latest = useRef({
    content,
    hidden,
    positions,
    onOpenDocument,
    onOpenFileCitation,
    onOpenExternalLink,
    onOpenLinkExternally,
    onCopyMessage,
    onShowInstructions,
    onForkFromMessage,
    onOpenForkSource,
    onSendSuggestedReply,
    onChooseOptions,
    onChooseOtherOption,
    onOpenAttachment,
    onRunFailureAction,
    onEscape,
    discussions,
    onEndInView,
    reading,
    tethers,
    onMessageSelection,
    onOpenSideChat,
  });
  useEffect(() => {
    latest.current = {
      content,
      hidden,
      positions,
      onOpenDocument,
      onOpenFileCitation,
      onOpenExternalLink,
      onOpenLinkExternally,
      onCopyMessage,
      onShowInstructions,
      onForkFromMessage,
      onOpenForkSource,
      onSendSuggestedReply,
      onChooseOptions,
      onChooseOtherOption,
      onOpenAttachment,
      onRunFailureAction,
      onEscape,
      discussions,
      onEndInView,
      reading,
      tethers,
      onMessageSelection,
      onOpenSideChat,
    };
  });
  // The newest open pin report applied; a reloaded frame counts from 1 again.
  const pinSequence = useRef(0);
  // The persisted position a newly opened document is still to be scrolled to, once its height is known.
  const restoring = useRef<number | null>(null);
  const [heightOrder] = useState(() => new DocumentHeightOrder());

  const renderedRef = useRef<DocumentKey | null>(null);
  // Renders sent and not settled: the scroll offset then belongs to no document yet.
  const pendingRenders = useRef(0);
  // The height report and scroll request the last render's result names (`heightSequence`, `scrollSequence`).
  const renderGate = useRef({ height: 0, scroll: 0 });
  // The markers the shown render holds, so an unchanged set is not sent again.
  const appliedMarkers = useRef("{}");
  const report = useCallback((diagnostic: FrameDiagnostic) => {
    setDiagnostics((shown) =>
      shown.some((item) => item.kind === diagnostic.kind && item.message === diagnostic.message)
        ? shown
        : [...shown, diagnostic].slice(-shownDiagnostics),
    );
  }, []);
  const reportReadingFailure = useCallback(
    (message: string) => {
      report({ kind: "failed", message });
    },
    [report],
  );
  const readingPreferences = useReadingPreferences(reportReadingFailure);

  // Scrolling the content moves the place a link menu was asked for, so it closes the menu.
  const closeLinkMenu = useCallback(() => {
    setLinkMenu(null);
  }, []);
  useEffect(() => {
    const scroller = scrollerRef.current;
    if (linkMenu === null || scroller === null) return;
    scroller.addEventListener("scroll", closeLinkMenu, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", closeLinkMenu);
    };
  }, [linkMenu, closeLinkMenu]);
  const openLink = (link: FrameLink): void => {
    if (link.kind === "document") onOpenDocument(link.path, link.fragment);
    else if (link.kind === "citation") onOpenFileCitation?.(link.path, link.line);
    else onOpenExternalLink?.(link.url);
  };
  const canOpenLink = (link: FrameLink): boolean =>
    link.kind === "citation"
      ? onOpenFileCitation !== undefined
      : link.kind === "external"
        ? onOpenExternalLink !== undefined
        : true;

  // A view that starts at its end (a transcript) stays there while the reader is at it: a new
  // message, or a composer that grows and shrinks the view, does not push the end out of sight.
  // Set by the reader's scrolling in the shown document; a newly shown document starts unset.
  const followingEnd = useRef(false);
  const viewportHeight = useRef<number | null>(null);
  const followsEnd = startAt === "end";
  const keepEndInView = useCallback(() => {
    const scroller = scrollerRef.current;
    if (!followsEnd || !followingEnd.current || scroller === null || atScrollEnd(scroller)) return;
    scroller.scrollTo({ top: scroller.scrollHeight, behavior: "instant" });
  }, [followsEnd]);
  // An end request goes to the end now and follows from there, so the message the reader just sent
  // is in view once it is added.
  const answeredEndRequest = useRef(endRequest);
  useEffect(() => {
    if (answeredEndRequest.current === endRequest) return;
    answeredEndRequest.current = endRequest;
    const scroller = scrollerRef.current;
    if (!followsEnd || scroller === null) return;
    followingEnd.current = true;
    scroller.scrollTo({ top: scroller.scrollHeight, behavior: "instant" });
  }, [endRequest, followsEnd]);

  // The room after the document while a discussion is open, so its last block can reach the top.
  const trailing = useRef(0);
  const updateTrailingSpace = useCallback(() => {
    const scroller = scrollerRef.current;
    const frame = frameRef.current;
    const spacer = trailingRef.current;
    if (scroller === null || frame === null || spacer === null) return;
    const shown = latest.current.discussions;
    const reserving = shown !== undefined && shown.focused !== null;
    const next = trailingSpace(
      trailing.current,
      reserving,
      scroller.scrollTop,
      scroller.clientHeight,
      frame.offsetHeight,
    );
    if (next === trailing.current) return;
    trailing.current = next;
    spacer.style.height = `${String(next)}px`;
  }, []);

  // Tells the frame which part of its document is visible, when that changed.
  const sentViewport = useRef("");
  const syncViewport = useCallback(() => {
    const channel = channelRef.current;
    const scroller = scrollerRef.current;
    if (!readyRef.current || channel === null || scroller === null) return;
    // The frame keeps its own offset until the host applied its last scroll request.
    const viewport = {
      // WebKit can report a negative scrollTop while bouncing past the top.
      y: Math.max(0, scroller.scrollTop),
      height: scroller.clientHeight,
      scrollSequence: heightOrder.appliedScroll,
    };
    const key = `${String(viewport.y)}/${String(viewport.height)}/${String(viewport.scrollSequence)}`;
    if (key === sentViewport.current) return;
    sentViewport.current = key;
    channel
      .call("setReaderViewport", viewport)
      .catch(failureOf(report, "The visible part could not be sent"));
  }, [report, heightOrder]);

  // A height report of the frame: the frame takes the document's height first, so that a scroll
  // the frame asks for (a restored reading position, a heading, a find match) is not cut short.
  const applyDocumentHeight = useCallback(
    (reported: DocumentHeightReport) => {
      const frame = frameRef.current;
      const scroller = scrollerRef.current;
      if (frame === null || scroller === null) return;
      const { height, scrollTo } = heightOrder.take(reported);
      if (height !== null) {
        frame.style.height = `${String(height)}px`;
        updateTrailingSpace();
      }
      // A transcript read at its end follows what was added to it.
      if (restoring.current === null && followingEnd.current) {
        keepEndInView();
        return;
      }
      // A document being opened at its persisted position goes there unless a real place was asked for.
      if (height !== null && restoring.current !== null && !(scrollTo !== null && scrollTo > 0)) {
        const room = Math.max(0, frame.offsetHeight - scroller.clientHeight);
        scroller.scrollTo({ top: (restoring.current / endOfPersistedRange) * room, behavior: "instant" });
        restoring.current = null;
      } else if (scrollTo !== null) {
        scroller.scrollTo({ top: scrollTo, behavior: scrollBehavior(reported.smooth) });
      }
    },
    [heightOrder, updateTrailingSpace, keepEndInView],
  );

  // Scrolling moves nothing by script. It keeps the reading position of the shown document, shrinks
  // the room after the document as the reader leaves it and, once it rests, tells the frame what it
  // shows. The offset belongs to no document while a render is pending, nor until the reports the
  // render's result names were applied: the core checks the result and those reports
  // asynchronously, so the result can arrive before the scroll that restores the new document.
  const scrollTimer = useRef<number | null>(null);
  const scrolled = () => {
    const scroller = scrollerRef.current;
    const shown = renderedRef.current;
    const gate = renderGate.current;
    // A resize can emit a scroll before ResizeObserver keeps the end in view. Preserve the
    // follow state until it handles that layout change instead of treating it as reader input.
    if (scroller !== null && scroller.clientHeight === viewportHeight.current)
      followingEnd.current = followsEnd && atScrollEnd(scroller);
    if (
      scroller !== null &&
      shown !== null &&
      pendingRenders.current === 0 &&
      heightOrder.covers(gate.height, gate.scroll)
    ) {
      const y = Math.max(0, scroller.scrollTop);
      latest.current.positions.set(shown, "read", { x: 0, y });
      const frame = frameRef.current;
      const room = frame === null ? 0 : frame.offsetHeight - scroller.clientHeight;
      if (restoring.current === null && latest.current.reading !== undefined) {
        latest.current.reading.onSettled(shown, room > 0 ? Math.min(1, y / room) * endOfPersistedRange : 0);
      }
    }
    if (trailing.current > 0) updateTrailingSpace();
    if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current);
    scrollTimer.current = window.setTimeout(() => {
      scrollTimer.current = null;
      syncViewport();
    }, scrollSettleMilliseconds);
  };
  useEffect(
    () => () => {
      if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current);
    },
    [],
  );

  // Whether the trailing space, which ends the scroll content, is in view. Each new content is
  // observed afresh, so its first report is sent even when the value did not change. The end has
  // no height and rests on the scroller's bottom edge, so the scroller's box is widened by the
  // same tolerance as the end of scrolling.
  const observesEnd = onEndInView !== undefined;
  useEffect(() => {
    const end = trailingRef.current;
    const scroller = scrollerRef.current;
    if (!observesEnd || end === null || scroller === null) return;
    let current = true;
    let reported: boolean | null = null;
    const observer = new IntersectionObserver(
      (entries) => {
        const visible = entries.at(-1)?.isIntersecting;
        if (!current || visible === undefined || visible === reported) return;
        reported = visible;
        latest.current.onEndInView?.(visible);
      },
      { root: scroller, rootMargin: `0px 0px ${String(endTolerance)}px 0px` },
    );
    observer.observe(end);
    return () => {
      current = false;
      observer.disconnect();
    };
  }, [observesEnd, content]);

  // A resized surface shows another part of the document and needs other room after it.
  useEffect(() => {
    const scroller = scrollerRef.current;
    if (scroller === null) return;
    const observer = new ResizeObserver(() => {
      viewportHeight.current = scroller.clientHeight;
      updateTrailingSpace();
      keepEndInView();
      syncViewport();
    });
    observer.observe(scroller);
    return () => {
      observer.disconnect();
    };
  }, [updateTrailingSpace, keepEndInView, syncViewport]);

  useEffect(() => {
    const channel = new ContentFrameChannel(
      () => frameRef.current?.contentWindow ?? null,
      checkFrameMessage,
      {
        // A reloaded frame counts its reports from 1 again and knows nothing of the surface.
        ready: () => {
          heightOrder.reset();
          renderGate.current = { height: 0, scroll: 0 };
          pinSequence.current = 0;
          sentViewport.current = "";
          setReady(true);
          syncViewport();
        },
        rendererMessage: (name, payload) => {
          if (name === "cycleFocus") {
            const backward = payloadField(payload, "backward");
            const shell = frameRef.current?.closest<HTMLElement>(".shell");
            if (shell !== null && shell !== undefined && typeof backward === "boolean") {
              focusNextRegion(shell, backward ? -1 : 1);
            }
          } else if (name === "escape") {
            if (
              !latest.current.hidden &&
              latest.current.content !== null &&
              payloadField(payload, "generation") === channelRef.current?.generation
            ) {
              latest.current.onEscape?.();
            }
          } else if (name === "shortcut") {
            if (payloadField(payload, "generation") === channelRef.current?.generation) {
              runForwardedShortcut(shortcutPress(payload));
            }
          } else if (name === "openDocumentLink") {
            const path = payloadField(payload, "path");
            const fragment = payloadField(payload, "fragment");
            if (typeof path === "string") {
              latest.current.onOpenDocument(path, typeof fragment === "string" ? fragment : null);
            }
          } else if (name === "openExternalLink") {
            const url = payloadField(payload, "url");
            if (typeof url === "string") latest.current.onOpenExternalLink?.(url);
          } else if (name === "linkMenu") {
            const bounds = frameRef.current?.getBoundingClientRect();
            const request = bounds === undefined ? null : parseLinkMenu(payload, bounds);
            if (
              request !== null &&
              latest.current.onOpenLinkExternally !== undefined &&
              !latest.current.hidden
            ) {
              setLinkMenu({ request, content: latest.current.content });
            }
          } else if (name === "openFileCitation") {
            const path = payloadField(payload, "path");
            const line = payloadField(payload, "line");
            if (typeof path === "string" && typeof line === "number") {
              latest.current.onOpenFileCitation?.(path, line);
            }
          } else if (name === "copyCode" || name === "copyMessage") {
            // The frame cannot write the clipboard; the surface does and tells the frame how it went.
            const copyID = payloadField(payload, "copyID");
            if (typeof copyID !== "number") return;
            const text = payloadField(payload, "text");
            const messageId = payloadField(payload, "messageID");
            const copyMessage = latest.current.onCopyMessage;
            const source =
              name === "copyCode"
                ? typeof text === "string"
                  ? Promise.resolve(text)
                  : Promise.reject(new Error("the code block sent no text"))
                : typeof messageId === "string" && copyMessage !== undefined
                  ? copyMessage(messageId)
                  : Promise.reject(new Error("this view has no messages to copy"));
            void copyFrameText(name === "copyCode" ? "code" : "message", source).then((failure) => {
              if (failure !== null) report({ kind: "failed", message: failure });
              channelRef.current
                ?.call("copyFinished", { copyID, copied: failure === null })
                .catch(failureOf(report, "The copy button could not be updated"));
            });
          } else if (name === "showInstructions" || name === "forkFromMessage") {
            const messageId = payloadField(payload, "messageID");
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden &&
              typeof messageId === "string"
            ) {
              if (name === "showInstructions") latest.current.onShowInstructions?.(messageId);
              else latest.current.onForkFromMessage?.(messageId);
            }
          } else if (name === "openForkSource") {
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden
            )
              latest.current.onOpenForkSource?.();
          } else if (name === "sendSuggestedReply") {
            const messageId = payloadField(payload, "messageID");
            const index = payloadField(payload, "index");
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden &&
              typeof messageId === "string" &&
              typeof index === "number"
            )
              latest.current.onSendSuggestedReply?.(messageId, index);
          } else if (name === "chooseOptions" || name === "chooseOtherOption") {
            const messageId = payloadField(payload, "messageID");
            const indices = payloadField(payload, "indices");
            const current =
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden &&
              typeof messageId === "string";
            if (current && name === "chooseOtherOption") latest.current.onChooseOtherOption?.(messageId);
            else if (
              current &&
              Array.isArray(indices) &&
              indices.every((index): index is number => typeof index === "number")
            )
              latest.current.onChooseOptions?.(messageId, indices);
          } else if (name === "openAttachment") {
            const request = parseOpenAttachment(payload);
            if (
              request !== null &&
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden
            )
              latest.current.onOpenAttachment?.(request);
          } else if (name === "runFailureAction") {
            const runId = payloadField(payload, "runID");
            const action = payloadField(payload, "action");
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              typeof runId === "string" &&
              isRunFailureAction(action)
            ) {
              latest.current.onRunFailureAction?.(runId, action);
            }
          } else if (name === "discussionMarker") {
            const ids = payloadField(payload, "markerIDs");
            if (Array.isArray(ids) && ids.every((id): id is string => typeof id === "string")) {
              latest.current.discussions?.onMarker(ids);
            }
          } else if (name === "commentTarget") {
            const target = parseCommentTarget(payload, frameSize());
            if (target !== null) latest.current.discussions?.onTarget?.(target);
          } else if (name === "pointerModeRequest") {
            const mode = parsePointerMode(payloadField(payload, "mode"));
            if (mode !== undefined) latest.current.discussions?.onPointerModeRequest(mode);
          } else if (name === "sourceSelection") {
            const passage = parseSelectedPassage(payload, frameSize());
            if (passage !== undefined) latest.current.discussions?.onSelection?.(passage);
          } else if (name === "messageSelection") {
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden
            ) {
              const selection = parseMessageSelection(payload, frameSize());
              if (selection !== undefined) latest.current.onMessageSelection?.(selection);
            }
          } else if (name === "openSideChat") {
            const conversationId = payloadField(payload, "conversationID");
            if (
              payloadField(payload, "generation") === channelRef.current?.generation &&
              !latest.current.hidden &&
              typeof conversationId === "string"
            )
              latest.current.onOpenSideChat?.(conversationId);
          } else if (name === "repairDiagram") {
            const generation = payloadField(payload, "generation");
            const span = payloadField(payload, "sourceSpan");
            const error = payloadField(payload, "error");
            const content = latest.current.content;
            const isCurrent = () =>
              content !== null &&
              latest.current.content === content &&
              !latest.current.hidden &&
              generation === channelRef.current?.generation;
            if (
              isCurrent() &&
              typeof span === "number" &&
              Number.isSafeInteger(span) &&
              span >= 0 &&
              typeof error === "string"
            ) {
              latest.current.discussions?.onRepairDiagram?.(span, error, isCurrent);
            }
          } else if (name === "diagramViewports") {
            setDiagramReport(parseDiagramReport(payload));
          } else if (name === "inlineSlots") {
            setSlotReport(parseInlineSlots(payload));
          } else if (name === "scrollOverview") {
            const overview = parseScrollOverview(payload);
            if (overview?.generation === channelRef.current?.generation) setOverviewReport(overview);
          } else if (name === "documentHeight") {
            const reported = parseDocumentHeight(payload);
            if (reported !== null) applyDocumentHeight(reported);
          } else if (name === "focusedDiscussionPlacement") {
            const reported = parseOpenPinReport(payload);
            const frame = frameRef.current;
            const scroller = scrollerRef.current;
            if (
              reported === null ||
              frame === null ||
              scroller === null ||
              reported.generation !== channelRef.current?.generation ||
              reported.sequence <= pinSequence.current
            )
              return;
            pinSequence.current = reported.sequence;
            const shown = latest.current;
            if (reported.pin !== null && shown.tethers && reported.markerID === shown.discussions?.focused) {
              const { columnRight, ...rect } = reported.pin;
              discussionTether.setPin({
                discussionId: reported.markerID,
                frame,
                viewport: scroller,
                rect,
                columnRight,
              });
            } else {
              discussionTether.clearPin(frame);
            }
          }
        },
        diagnostic: report,
      },
    );
    channelRef.current = channel;
    const onMessage = (event: MessageEvent) => {
      void channel.receive(event);
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
      channel.dispose();
      channelRef.current = null;
    };
  }, [report, applyDocumentHeight, heightOrder, syncViewport, frameSize]);

  // The frame starts with the visible part of the surface, and learns again whenever it reloads.
  useEffect(() => {
    readyRef.current = ready;
    if (ready) syncViewport();
  }, [ready, syncViewport]);

  // The theme and the reading preferences (font, size, line spacing and the width of this surface's
  // kind), for documents and messages alike. Sent before the first render and again when either changes. Until the saved
  // reading preferences are read the frame keeps its defaults.
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || readingPreferences === null) return;
    channel
      .call("setPresentation", {
        appearance: theme,
        ...framePresentation(readingPreferences, themeFonts(), readingKind),
      })
      .catch((error: unknown) => {
        report({ kind: "failed", message: `The document theme could not be applied: ${String(error)}` });
      });
  }, [ready, theme, readingPreferences, readingKind, report]);

  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null) return;
    channel.call("setMagnification", { factor: zoom }).catch((error: unknown) => {
      report({ kind: "failed", message: `The magnification could not be applied: ${String(error)}` });
    });
  }, [ready, zoom, report]);

  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || content === null) {
      return;
    }
    const generation = channel.beginGeneration();
    setSlotReport(null);
    setOverviewReport(null);
    // The same document again (its markup changed): keep the place in it. Another document: the
    // position it was left at, if any. The renderer asks the surface to scroll there.
    const shown = renderedRef.current;
    const sameDocument =
      shown?.specificationId === content.document.specificationId && shown.path === content.document.path;
    // A document this window never scrolled starts where it was left in an earlier reading.
    if (!sameDocument) {
      followingEnd.current = false;
      const persisted =
        positions.get(content.document, "read") === null
          ? (latest.current.reading?.positionOf(content.document) ?? null)
          : null;
      restoring.current = persisted !== null && persisted > 0 ? persisted : null;
    }
    const render = async () => {
      // The renderer measures the marked passages (`scrollOverview`) for the overview track.
      await channel.call("setOverviewScrolling", {
        enabled: latest.current.discussions !== undefined,
        endSpans: overviewEndSpansOf(latest.current.discussions),
      });
      // The place in the same document is found from what is visible now.
      syncViewport();
      const renderMarkers = latest.current.discussions?.markers ?? {};
      const result = await channel.call("render", {
        markup: content.markup,
        generationID: generation,
        discussionMarkers: renderMarkers,
        preservePosition: sameDocument,
        // A view never read before starts at its top (or its end), not where the previous one was
        // scrolled to.
        savedPosition: sameDocument
          ? null
          : (positions.get(content.document, "read") ?? { x: 0, y: startAt === "end" ? endOfContent : 0 }),
      });
      if (channel.generation === generation) {
        renderGate.current = {
          height: sequenceField(result, "heightSequence"),
          scroll: sequenceField(result, "scrollSequence"),
        };
        renderedRef.current = content.document;
        appliedMarkers.current = JSON.stringify(renderMarkers);
        setRendered(content.document);
        setRenderedGeneration(generation);
      }
    };
    pendingRenders.current += 1;
    render()
      .catch((error: unknown) => {
        if (channel.generation === generation) {
          report({ kind: "failed", message: `The document could not be rendered: ${String(error)}` });
        }
      })
      .finally(() => {
        pendingRenders.current -= 1;
      });
  }, [ready, content, positions, startAt, report, syncViewport]);

  // Work updates leave the transcript's document generation, reading position and native slots alone.
  // A newly selected discussion can report work before its messages load. The retained frame still
  // belongs to the previous content until a render completes, so wait and replay on that generation.
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      content === null ||
      renderedGeneration === null ||
      channel.generation !== renderedGeneration
    )
      return;
    let current = true;
    for (const update of workUpdates ?? []) {
      channel
        .call("setDiscussionWork", {
          runID: update.runId,
          markup: update.markup,
          generationID: renderedGeneration,
        })
        .then((updated) => {
          if (current && updated === false && channel.generation === renderedGeneration)
            report({ kind: "failed", message: "The agent activity update was rejected by the renderer." });
        })
        .catch((error: unknown) => {
          if (current && channel.generation === renderedGeneration)
            report({ kind: "failed", message: `The agent activity could not be rendered: ${String(error)}` });
        });
    }
    return () => {
      current = false;
    };
  }, [ready, content, renderedGeneration, workUpdates, report]);

  // Changing slots retains the renderer's refresh anchor. A native row reserves 30 CSS pixels
  // at actual size; dividing by zoom leaves the React controls at their 22 px host size.
  const slotDefinitions = JSON.stringify(
    (suggestions?.slots ?? []).flatMap((slot) => [
      { id: slot.id, spanIndex: slot.spanIndex, height: 0, markup: slot.markup },
      { id: `${slot.id}-actions`, spanIndex: slot.spanIndex, height: (slot.controlsHeight ?? 30) / zoom },
    ]),
  );
  // Height measurements update the reservation without unmounting focused review controls.
  // New identities, source locations or markup still wait for the renderer to place them.
  const slotPlacementKey = JSON.stringify(
    (suggestions?.slots ?? []).map(({ id, spanIndex, markup }) => ({ id, spanIndex, markup })),
  );
  const [appliedSlots, setAppliedSlots] = useState<{
    generation: string;
    definitions: string;
    placementKey: string;
  } | null>(null);
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null || pendingRenders.current > 0) return;
    const generation = channel.generation;
    let current = true;
    syncViewport();
    channel
      .call("setInlineSlots", { slots: JSON.parse(slotDefinitions) as unknown, generationID: generation })
      .then(
        (accepted) => {
          if (current && accepted === true && channel.generation === generation)
            setAppliedSlots({ generation, definitions: slotDefinitions, placementKey: slotPlacementKey });
          else if (current && accepted !== true)
            report({
              kind: "failed",
              message: "Suggestions could not be placed in the document. Review exact source.",
            });
        },
        failureOf(report, "Suggestions could not be placed"),
      );
    return () => {
      current = false;
    };
  }, [ready, rendered, renderedGeneration, slotDefinitions, slotPlacementKey, report, syncViewport]);

  const slotReveal = suggestions?.reveal;
  const onSlotRevealed = suggestions?.onRevealed;
  useEffect(() => {
    const scroller = scrollerRef.current;
    const generation = channelRef.current?.generation;
    if (
      hidden ||
      scroller === null ||
      slotReveal == null ||
      onSlotRevealed === undefined ||
      appliedSlots === null ||
      slotReport === null ||
      appliedSlots.generation !== generation ||
      appliedSlots.definitions !== slotDefinitions ||
      slotReport.generation !== generation
    )
      return;
    const rect = slotReport.slots.find((slot) => slot.id === slotReveal.id);
    if (rect === undefined) return;
    scroller.scrollTo({ top: Math.max(0, rect.top - 8), behavior: "instant" });
    onSlotRevealed(slotReveal.serial);
  }, [hidden, slotReveal, onSlotRevealed, appliedSlots, slotDefinitions, slotReport]);

  // A link's heading or a citation's line, once the linked document is on screen.
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      reveal === null ||
      rendered?.path !== reveal.path ||
      content?.document.path !== reveal.path
    ) {
      return;
    }
    if ("span" in reveal) {
      if (renderedGeneration === null || renderedGeneration !== channel.generation) return;
      channel.call("revealSpan", { spanIndex: reveal.span, generationID: renderedGeneration }).then(
        () => {
          onRevealed(reveal.serial);
        },
        (error: unknown) => {
          report({ kind: "failed", message: `The cited line could not be shown: ${String(error)}` });
          onRevealed(reveal.serial);
        },
      );
      return;
    }
    channel.call("revealAnchor", { anchor: reveal.anchor }).then(
      () => {
        onRevealed(reveal.serial);
      },
      (error: unknown) => {
        report({ kind: "failed", message: `The heading could not be shown: ${String(error)}` });
        onRevealed(reveal.serial);
      },
    );
  }, [ready, rendered, renderedGeneration, content, reveal, onRevealed, report]);

  // A message to bring into view (a quote card's source, or the parent of a side chat).
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      hidden ||
      messageReveal === null ||
      renderedGeneration === null ||
      renderedGeneration !== channel.generation
    )
      return;
    const { messageId, excerpt, serial } = messageReveal;
    channel
      .call("revealMessage", { messageID: messageId, excerpt })
      .catch((error: unknown) => {
        report({ kind: "failed", message: `The message could not be shown: ${String(error)}` });
      })
      .finally(() => {
        onMessageRevealed?.(serial);
      });
  }, [ready, hidden, messageReveal, renderedGeneration, onMessageRevealed, report]);

  // Markers that changed without a new render (a discussion changed, an anchor moved).
  const markers = discussions?.markers;
  // Passage ends for the overview that changed without a new render; a render sends them first.
  const overviewEnabled = discussions !== undefined;
  // Compared by value: a new list with the same passage ends sends nothing.
  const overviewEndSpansKey = JSON.stringify(overviewEndSpansOf(discussions));
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null) return;
    channel
      .call("setOverviewScrolling", {
        enabled: overviewEnabled,
        endSpans: overviewEndSpansOf(latest.current.discussions),
      })
      .catch(failureOf(report, "The document overview could not be updated"));
  }, [ready, rendered, overviewEnabled, overviewEndSpansKey, report]);
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      renderedGeneration === null ||
      channel.generation !== renderedGeneration ||
      markers === undefined
    )
      return;
    const serialized = JSON.stringify(markers);
    if (serialized === appliedMarkers.current) return;
    channel.call("setDiscussionMarkers", { markers, generationID: renderedGeneration }).then(
      (accepted) => {
        if (channel.generation !== renderedGeneration) return;
        if (accepted !== true) {
          report({
            kind: "failed",
            message: "The discussion locations could not be shown in this document.",
          });
        } else if (JSON.stringify(latest.current.discussions?.markers ?? {}) === serialized) {
          appliedMarkers.current = serialized;
        }
      },
      (error: unknown) => {
        report({ kind: "failed", message: `The discussion markers could not be shown: ${String(error)}` });
      },
    );
  }, [ready, renderedGeneration, markers, report]);

  // Pins are valid for the generation they are sent for, so every render sends them again.
  // Compared by value, as the passage ends are.
  const pinsKey = discussions?.pins === undefined ? null : JSON.stringify(discussions.pins);
  useEffect(() => {
    const channel = channelRef.current;
    const pins = latest.current.discussions?.pins;
    if (!ready || channel === null || renderedGeneration === null || pinsKey === null || pins === undefined)
      return;
    channel
      .call("setDiscussionPins", { pins, generationID: renderedGeneration })
      .catch(failureOf(report, "The discussions in the text could not be shown"));
  }, [ready, renderedGeneration, pinsKey, report]);

  const focused = discussions?.focused ?? null;
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null) return;
    channel
      .call("setFocusedDiscussion", { markerID: focused })
      .catch(failureOf(report, "The focused discussion could not be marked"));
  }, [ready, rendered, focused, markers, report]);
  // The frame measures the open pin only while the tether wants it; it starts without.
  const tetherSent = useRef(false);
  useEffect(() => {
    const channel = channelRef.current;
    if (!tethers) discussionTether.clearPin(frameRef.current);
    if (!ready || channel === null || tethers === tetherSent.current) return;
    tetherSent.current = tethers;
    channel
      .call("setDiscussionTether", { enabled: tethers })
      .catch(failureOf(report, "The open discussion could not be connected to its passage"));
  }, [ready, tethers, report]);
  useEffect(() => {
    const frame = frameRef.current;
    return () => {
      discussionTether.clearPin(frame);
    };
  }, []);
  // The open discussion's last block needs room to reach the top.
  const reservesSpace = focused !== null;
  useEffect(() => {
    updateTrailingSpace();
  }, [reservesSpace, updateTrailingSpace]);

  // A request to bring a discussion's block into view, once its document is shown with the marker.
  const discussionReveal = discussions?.reveal ?? null;
  const onMarkerRevealed = discussions?.onRevealed;
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      renderedGeneration === null ||
      renderedGeneration !== channel.generation ||
      discussionReveal === null ||
      onMarkerRevealed === undefined ||
      rendered?.path !== discussionReveal.path ||
      content?.document.path !== discussionReveal.path
    ) {
      return;
    }
    if (markers?.[discussionReveal.id] === undefined) {
      // A passage not attached to this revision has no source location to reveal.
      onMarkerRevealed(discussionReveal.serial);
      return;
    }
    channel
      .call("focusDiscussion", {
        markerID: discussionReveal.id,
        generationID: renderedGeneration,
        reveal: true,
        // The open discussion's passage is brought near the top, so even the last block needs room.
        reserveScrollSpace: true,
      })
      .then(
        (revealed) => {
          if (revealed !== true)
            report({
              kind: "failed",
              message: "The discussion passage could not be shown. Reopen the document and try again.",
            });
          onMarkerRevealed(discussionReveal.serial);
        },
        (error: unknown) => {
          report({ kind: "failed", message: `The discussion could not be shown: ${String(error)}` });
          onMarkerRevealed(discussionReveal.serial);
        },
      );
  }, [ready, rendered, renderedGeneration, content, discussionReveal, markers, onMarkerRevealed, report]);

  // The pointer mode (REQ-090). The frame keeps it across renders and learns it again when it
  // reloads. Entering it gives the frame keyboard focus, so Escape, Enter and the arrow keys reach it.
  const pointerMode = discussions?.pointerMode ?? null;
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null) return;
    channel
      .call("setPointerMode", { mode: pointerMode })
      .catch(failureOf(report, "Pointer mode could not be changed"));
    if (pointerMode !== null && !hidden) frameRef.current?.focus({ preventScroll: true });
  }, [ready, pointerMode, hidden, report]);

  // The find bar's view of this surface.
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null) return;
    const target: FindTarget = {
      find: async (query: string, step: FindStep) => {
        // The first match is the first at or below the top of what is visible now.
        syncViewport();
        const result = await channel.call("findInDocument", { query, step });
        if (!isFindResult(result)) throw new Error("The document view returned no find result.");
        return result;
      },
      clear: () => {
        channel.call("clearFind", {}).catch(failureOf(report, "The find highlights could not be cleared"));
      },
    };
    onFindTarget(target);
    return () => {
      onFindTarget(null);
    };
  }, [ready, onFindTarget, report, syncViewport]);

  const zoomDiagram = (diagramId: string, factor: number) => {
    const channel = channelRef.current;
    channel
      ?.call("zoomDiagram", {
        diagramID: diagramId,
        factor,
        anchorX: 0.5,
        anchorY: 0.5,
        generationID: channel.generation,
      })
      .catch((error: unknown) => {
        report({ kind: "failed", message: `The diagram could not be zoomed: ${String(error)}` });
      });
  };
  const resetDiagram = (diagramId: string) => {
    const channel = channelRef.current;
    channel
      ?.call("resetDiagram", { diagramID: diagramId, generationID: channel.generation })
      .catch((error: unknown) => {
        report({ kind: "failed", message: `The diagram could not be fitted: ${String(error)}` });
      });
  };

  const overviewMarks: OverviewMark[] = [];
  if (overviewReport !== null && overviewReport.generation === renderedGeneration && !hidden) {
    for (const marker of discussions?.overviewMarkers ?? []) {
      const extent = overviewReport.markers[marker.id];
      if (extent === undefined || markers?.[marker.id] === undefined) continue;
      overviewMarks.push({
        ...marker,
        ...extent,
        kind: "discussion",
        current: marker.id === focused,
        label: `Block discussion: ${marker.label}${marker.needsYou ? " · Needs you" : ""}`,
        onOpen: () => {
          discussions?.onOverviewMarker?.(marker.id);
        },
      });
    }
    if (
      appliedSlots?.generation === renderedGeneration &&
      appliedSlots.definitions === slotDefinitions &&
      slotReport?.generation === renderedGeneration
    ) {
      for (const slot of suggestions?.slots ?? []) {
        const rect = slotReport.slots.find((rect) => rect.id === slot.id);
        if (rect === undefined || slot.onOpen === undefined) continue;
        overviewMarks.push({
          id: slot.id,
          kind: "suggestion",
          label: slot.label ?? "Suggested change",
          start: Math.min(1, Math.max(0, rect.top / overviewReport.height)),
          end: Math.min(1, Math.max(0, (rect.top + rect.height) / overviewReport.height)),
          onOpen: slot.onOpen,
        });
      }
    }
  }

  return (
    <div className="content-surface" data-hidden={hidden || undefined}>
      {diagnostics.length > 0 && (
        <div className="content-surface-diagnostics">
          {diagnostics.map((diagnostic, index) => (
            <InlineNotice key={index} severity={diagnostic.kind === "blocked" ? "warning" : "error"}>
              {diagnostic.message}
            </InlineNotice>
          ))}
        </div>
      )}
      <div
        className="content-surface-reading-area"
        data-overview={(discussions !== undefined && !hidden) || undefined}
      >
        <div ref={scrollerRef} className="content-surface-scroller" onScroll={scrolled}>
          <div className="content-surface-canvas">
            <iframe
              ref={frameRef}
              className="content-surface-frame"
              style={{ colorScheme: theme }}
              title={title}
              src={rendererDocumentUrl()}
              sandbox="allow-scripts"
              referrerPolicy="no-referrer"
              tabIndex={hidden ? -1 : 0}
            />
            <div ref={trailingRef} className="content-surface-trailing-space" />
            {!hidden &&
              appliedSlots?.placementKey === slotPlacementKey &&
              appliedSlots.generation === renderedGeneration &&
              slotReport?.generation === appliedSlots.generation &&
              suggestions?.slots.map((slot) => {
                const rect = slotReport.slots.find((rect) => rect.id === `${slot.id}-actions`);
                return rect === undefined ? null : (
                  <div
                    key={slot.id}
                    className="reader-suggestion-control-slot"
                    style={{
                      position: "absolute",
                      left: rect.left,
                      top: rect.top,
                      width: rect.width,
                      height: rect.height,
                    }}
                  >
                    {slot.controls}
                  </div>
                );
              })}
            {diagramReport !== null && (
              <DiagramControls report={diagramReport} onZoom={zoomDiagram} onReset={resetDiagram} />
            )}
            {commentOverlay != null && !hidden && (
              <div ref={commentLayerRef} className="comment-target-layer">
                {commentOverlay}
              </div>
            )}
            {linkMenu !== null &&
              linkMenu.content === content &&
              !hidden &&
              onOpenLinkExternally !== undefined && (
                <LinkMenu
                  label="Link actions"
                  actions={linkMenuActions(linkMenu.request.link, {
                    ...(canOpenLink(linkMenu.request.link) ? { open: openLink } : {}),
                    openExternally: onOpenLinkExternally,
                  })}
                  left={linkMenu.request.left}
                  top={linkMenu.request.top}
                  onDismiss={closeLinkMenu}
                  onClose={() => {
                    closeLinkMenu();
                    frameRef.current?.focus({ preventScroll: true });
                  }}
                />
              )}
          </div>
        </div>
        {/* A new frame takes a moment to start before it draws anything. */}
        {!hidden && content !== null && rendered === null && (
          <div className="content-surface-loading">
            <LoadingStatus>
              {readingKind === "discussion" ? "Loading discussion…" : "Loading document…"}
            </LoadingStatus>
          </div>
        )}
        {discussions !== undefined && !hidden && (
          <ReaderOverview
            marks={overviewMarks}
            documentHeight={overviewReport?.generation === renderedGeneration ? overviewReport.height : null}
            scroller={getScroller}
          />
        )}
      </div>
    </div>
  );
}

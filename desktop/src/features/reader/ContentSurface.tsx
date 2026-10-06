import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { InlineNotice } from "../../components";
import type { RenderedSelection } from "../../generated/bindings";
import { checkFrameMessage, rendererDocumentUrl } from "../../ipc/content";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import {
  type BlockCardHost,
  BlockCardHostContext,
  PlacementFeed,
  parseBlockPlacement,
} from "./blockPlacement";
import { ContentFrameChannel, type FrameDiagnostic } from "./contentFrame";
import { type DiagramReport, DiagramControls, parseDiagramReport } from "./DiagramControls";
import type { FindResult, FindStep, FindTarget } from "./FindBar";
import type { DocumentKey, ReadingPositions } from "./readerState";

/** Diagnostics kept on screen; older ones are dropped. */
const shownDiagnostics = 3;

/** What the content surface renders: renderer markup of one document. */
export interface SurfaceContent {
  document: DocumentKey;
  markup: string;
}

/** A heading to scroll to once `path` is shown; `serial` tells a repeated request from a stale one. */
export interface AnchorReveal {
  path: string;
  anchor: string;
  serial: number;
}

/**
 * What a content surface shows of discussions: the markers on the blocks of the shown document,
 * which discussion is open, a passage to bring into view, and whether blocks offer to start a
 * discussion (or, while one is reattached, to pick its new block). The markers' placement is the
 * shared renderer's; the app only says which source span each discussion is on.
 */
export interface ContentDiscussions {
  /** Marker id (a discussion id) to the index of the source span it is on. */
  markers: Readonly<Record<string, number>>;
  /** The marker of the open discussion, or `null`. */
  focused: string | null;
  /** Bring this discussion's block into view once `path` is shown; `serial` tells repeats apart. */
  reveal: { id: string; path: string; serial: number } | null;
  onRevealed: (serial: number) => void;
  /** The person chose a marker; every discussion id on its block, the chosen one first. */
  onMarker: (ids: readonly string[]) => void;
  /** When set, blocks show the control that starts a discussion; the person's choice arrives here. */
  onStart: ((selection: RenderedSelection) => void) | null;
  /**
   * The card of the focused discussion, which hangs under its block and is clipped by the frame;
   * `null` when no card is wanted. It reaches the frame through `useBlockCardHost`.
   */
  card: ReactNode;
}

interface ContentSurfaceProps {
  title: string;
  content: SurfaceContent | null;
  /** The surface stays mounted, keeping its scroll position, while another view covers it. */
  hidden: boolean;
  zoom: number;
  positions: ReadingPositions;
  reveal: AnchorReveal | null;
  onRevealed: (serial: number) => void;
  /** The user followed a link to another document of the specification; the core validated it. */
  onOpenDocument: (path: string, fragment: string | null) => void;
  /** Gives the find bar this surface's find; `null` when the surface goes away. */
  onFindTarget: (target: FindTarget | null) => void;
  /** Where a view never read before starts: at its top (documents) or its end (transcripts). */
  startAt?: "top" | "end";
  discussions?: ContentDiscussions;
  /** The height the content takes when it is not scrolled, reported as it changes (transcripts only). */
  onContentHeight?: (height: number) => void;
}

/** Further than any view scrolls; the renderer clamps a saved position to the content. */
const endOfContent = 1_000_000;

/** A rejection handler that shows what failed on the surface, like the calls that await their result. */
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

/** The theme's font stacks, which the frame cannot read from the page's CSS variables. */
function themeFonts(): { fontFamily: string; monospaceFamily: string } {
  const style = getComputedStyle(document.documentElement);
  return {
    fontFamily: style.getPropertyValue("--font-family-ui").trim(),
    monospaceFamily: style.getPropertyValue("--font-family-mono").trim(),
  };
}

/**
 * The content surface (SPEC-008 T2.4, T2.9): the shared renderer in an opaque-origin iframe
 * (`sandbox="allow-scripts"`), loaded from the host's renderer protocol. The frame owns scrolling.
 * This component sends it the theme (appearance and fonts), the magnification and the document to
 * render, restores the document's reading position, finds text in it, scrolls to a heading and
 * opens a link to another document, which the core validated. It shows what the host rejected or
 * the frame blocked. Rendering starts no other work.
 */
export function ContentSurface({
  title,
  content,
  hidden,
  zoom,
  positions,
  reveal,
  onRevealed,
  onOpenDocument,
  onFindTarget,
  startAt = "top",
  discussions,
  onContentHeight,
}: ContentSurfaceProps) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const channelRef = useRef<ContentFrameChannel | null>(null);
  const [ready, setReady] = useState(false);
  const [diagnostics, setDiagnostics] = useState<FrameDiagnostic[]>([]);
  const [rendered, setRendered] = useState<DocumentKey | null>(null);
  const [diagramReport, setDiagramReport] = useState<DiagramReport | null>(null);
  const theme = useResolvedTheme();
  // What the frame's messages need, without recreating the channel when it changes.
  const latest = useRef({ positions, onOpenDocument, discussions, onContentHeight });
  useEffect(() => {
    latest.current = { positions, onOpenDocument, discussions, onContentHeight };
  });
  // The focused discussion's block, as the frame reports it, for the card hanging under it.
  const [placement] = useState(() => new PlacementFeed());
  // The document each renderer generation showed, to attribute its scroll reports.
  const generationDocuments = useRef(new Map<string, DocumentKey>());

  const renderedRef = useRef<DocumentKey | null>(null);
  // The markers the shown render holds, so an unchanged set is not sent again.
  const appliedMarkers = useRef("{}");
  const report = useCallback((diagnostic: FrameDiagnostic) => {
    setDiagnostics((shown) => [...shown, diagnostic].slice(-shownDiagnostics));
  }, []);

  useEffect(() => {
    const channel = new ContentFrameChannel(
      () => frameRef.current?.contentWindow ?? null,
      checkFrameMessage,
      {
        ready: () => {
          setReady(true);
        },
        rendererMessage: (name, payload) => {
          if (name === "openDocumentLink") {
            const path = payloadField(payload, "path");
            const fragment = payloadField(payload, "fragment");
            if (typeof path === "string") {
              latest.current.onOpenDocument(path, typeof fragment === "string" ? fragment : null);
            }
          } else if (name === "discussionMarker") {
            const ids = payloadField(payload, "markerIDs");
            if (Array.isArray(ids) && ids.every((id): id is string => typeof id === "string")) {
              latest.current.discussions?.onMarker(ids);
            }
          } else if (name === "startDiscussion") {
            const selection = payloadField(payload, "selection");
            const start = payloadField(selection, "startSpan");
            const startOffset = payloadField(selection, "startOffset");
            const end = payloadField(selection, "endSpan");
            const endOffset = payloadField(selection, "endOffset");
            if (
              typeof start === "number" &&
              typeof startOffset === "number" &&
              typeof end === "number" &&
              typeof endOffset === "number"
            ) {
              latest.current.discussions?.onStart?.({
                start_span: start,
                start_offset: startOffset,
                end_span: end,
                end_offset: endOffset,
              });
            }
          } else if (name === "focusedDiscussionPlacement") {
            const reported = parseBlockPlacement(payload);
            if (reported !== null && reported.markerId === latest.current.discussions?.focused) {
              placement.publish(reported);
            }
          } else if (name === "contentHeight") {
            const height = payloadField(payload, "height");
            if (typeof height === "number") latest.current.onContentHeight?.(height);
          } else if (name === "diagramViewports") {
            setDiagramReport(parseDiagramReport(payload));
          } else if (name === "scrollPosition") {
            const generation = payloadField(payload, "generation");
            const x = payloadField(payload, "x");
            const y = payloadField(payload, "y");
            const shown =
              typeof generation === "string" ? generationDocuments.current.get(generation) : undefined;
            if (shown !== undefined && typeof x === "number" && typeof y === "number") {
              latest.current.positions.set(shown, "read", { x, y });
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
  }, [report, placement]);

  // The theme: appearance and fonts. Sent before the first render and again when the theme changes.
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null) return;
    channel.call("setPresentation", { appearance: theme, ...themeFonts() }).catch((error: unknown) => {
      report({ kind: "failed", message: `The document theme could not be applied: ${String(error)}` });
    });
  }, [ready, theme, report]);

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
    generationDocuments.current.set(generation, content.document);
    // The same document again (its markup changed): keep the place in it. Another document: the
    // position it was left at, if any.
    const shown = renderedRef.current;
    const sameDocument =
      shown?.specificationId === content.document.specificationId && shown.path === content.document.path;
    const render = async () => {
      await channel.call("setOverviewScrolling", { enabled: false, endSpans: {} });
      await channel.call("render", {
        markup: content.markup,
        generationID: generation,
        discussionMarkers: latest.current.discussions?.markers ?? {},
        preservePosition: sameDocument,
        // A view never read before starts at its top (or its end), not where the previous one was
        // scrolled to.
        savedPosition: sameDocument
          ? null
          : (positions.get(content.document, "read") ?? { x: 0, y: startAt === "end" ? endOfContent : 0 }),
      });
      if (channel.generation === generation) {
        renderedRef.current = content.document;
        appliedMarkers.current = JSON.stringify(latest.current.discussions?.markers ?? {});
        setRendered(content.document);
      }
    };
    render().catch((error: unknown) => {
      if (channel.generation === generation) {
        report({ kind: "failed", message: `The document could not be rendered: ${String(error)}` });
      }
    });
  }, [ready, content, positions, startAt, report]);

  // A link's heading, once the linked document is on screen.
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
    channel.call("revealAnchor", { anchor: reveal.anchor }).then(
      () => {
        onRevealed(reveal.serial);
      },
      (error: unknown) => {
        report({ kind: "failed", message: `The heading could not be shown: ${String(error)}` });
        onRevealed(reveal.serial);
      },
    );
  }, [ready, rendered, content, reveal, onRevealed, report]);

  // Markers that changed without a new render (a discussion changed, an anchor moved).
  const markers = discussions?.markers;
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null || markers === undefined) return;
    const serialized = JSON.stringify(markers);
    if (serialized === appliedMarkers.current) return;
    appliedMarkers.current = serialized;
    channel
      .call("setDiscussionMarkers", { markers, generationID: channel.generation })
      .catch((error: unknown) => {
        report({ kind: "failed", message: `The discussion markers could not be shown: ${String(error)}` });
      });
  }, [ready, rendered, markers, report]);

  const focused = discussions?.focused ?? null;
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null) return;
    channel
      .call("setFocusedDiscussion", { markerID: focused })
      .catch(failureOf(report, "The focused discussion could not be marked"));
  }, [ready, rendered, focused, markers, report]);
  // A card follows one block; another block starts from no placement. A refresh of the same
  // discussion, or a switch to another discussion on the same block, keeps the last one, so the card
  // does not blink while the frame reports the new focus.
  useEffect(() => {
    if (focused !== null && placement.latest?.markerIds.includes(focused) === true) return;
    placement.clear();
  }, [focused, placement]);

  // A request to bring a discussion's block into view, once its document is shown with the marker.
  const discussionReveal = discussions?.reveal ?? null;
  const onMarkerRevealed = discussions?.onRevealed;
  useEffect(() => {
    const channel = channelRef.current;
    if (
      !ready ||
      channel === null ||
      discussionReveal === null ||
      onMarkerRevealed === undefined ||
      rendered?.path !== discussionReveal.path ||
      content?.document.path !== discussionReveal.path
    ) {
      return;
    }
    if (markers?.[discussionReveal.id] === undefined) {
      // Not on this revision of the document any more; there is nothing to bring into view.
      onMarkerRevealed(discussionReveal.serial);
      return;
    }
    channel
      .call("focusDiscussion", {
        markerID: discussionReveal.id,
        generationID: channel.generation,
        reveal: true,
        // The card hangs below the block, so even the last block needs room under it.
        reserveScrollSpace: true,
      })
      .then(
        () => {
          onMarkerRevealed(discussionReveal.serial);
        },
        (error: unknown) => {
          report({ kind: "failed", message: `The discussion could not be shown: ${String(error)}` });
          onMarkerRevealed(discussionReveal.serial);
        },
      );
  }, [ready, rendered, content, discussionReveal, markers, onMarkerRevealed, report]);

  // The control that starts a discussion on a block, offered only while the app asks for one.
  const creating = discussions?.onStart != null;
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || rendered === null) return;
    channel
      .call("setDiscussionCreationEnabled", { enabled: creating, generationID: channel.generation })
      .catch(failureOf(report, "The start control could not be updated"));
  }, [ready, rendered, creating, report]);

  // The find bar's view of this surface.
  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null) return;
    const target: FindTarget = {
      find: async (query: string, step: FindStep) => {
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
  }, [ready, onFindTarget, report]);

  // What the card under the focused block may ask of the frame.
  const cardHost = useMemo<BlockCardHost>(
    () => ({
      placement,
      reveal: (height) => {
        const channel = channelRef.current;
        const shown = placement.latest;
        if (channel === null || focused === null || shown === null || shown.viewport.height <= 0) return;
        channel
          .call("revealDiscussionCard", {
            markerID: focused,
            generationID: channel.generation,
            height,
            // The card's pixels are the frame's, so the renderer's scale is 1.
            viewportHeight: shown.viewport.height,
          })
          .catch(failureOf(report, "The discussion card could not be brought into view"));
      },
      focusMarker: () => {
        const channel = channelRef.current;
        if (channel === null || focused === null) return;
        frameRef.current?.focus();
        channel
          .call("focusDiscussionMarker", { markerID: focused, generationID: channel.generation })
          .catch(failureOf(report, "The discussion marker could not be focused"));
      },
      startOnFocusedBlock: () => {
        const channel = channelRef.current;
        if (channel === null || focused === null) return;
        const unavailable = "This source block is not available for a new discussion.";
        channel
          .call("startDiscussionOnFocusedBlock", { markerID: focused, generationID: channel.generation })
          .then(
            (started) => {
              if (started !== true) report({ kind: "failed", message: unavailable });
            },
            (error: unknown) => {
              report({ kind: "failed", message: `A new discussion could not start: ${String(error)}` });
            },
          );
      },
    }),
    [placement, focused, report],
  );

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
      <div className="content-surface-frame-area">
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
        {diagramReport !== null && (
          <DiagramControls report={diagramReport} onZoom={zoomDiagram} onReset={resetDiagram} />
        )}
        {discussions?.card != null && focused !== null && (
          <div className="discussion-card-layer">
            <BlockCardHostContext.Provider value={cardHost}>{discussions.card}</BlockCardHostContext.Provider>
          </div>
        )}
      </div>
    </div>
  );
}

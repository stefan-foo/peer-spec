import { useCallback, useEffect, useRef, useState } from "react";

import { InlineNotice } from "../../components";
import { checkFrameMessage, rendererDocumentUrl } from "../../ipc/content";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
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
}: ContentSurfaceProps) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const channelRef = useRef<ContentFrameChannel | null>(null);
  const [ready, setReady] = useState(false);
  const [diagnostics, setDiagnostics] = useState<FrameDiagnostic[]>([]);
  const [rendered, setRendered] = useState<DocumentKey | null>(null);
  const [diagramReport, setDiagramReport] = useState<DiagramReport | null>(null);
  const theme = useResolvedTheme();
  // What the frame's messages need, without recreating the channel when it changes.
  const latest = useRef({ positions, onOpenDocument });
  useEffect(() => {
    latest.current = { positions, onOpenDocument };
  });
  // The document each renderer generation showed, to attribute its scroll reports.
  const generationDocuments = useRef(new Map<string, DocumentKey>());

  const renderedRef = useRef<DocumentKey | null>(null);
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
  }, [report]);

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
        discussionMarkers: {},
        preservePosition: sameDocument,
        // A document never read before starts at its top, not where the previous one was scrolled to.
        savedPosition: sameDocument ? null : (positions.get(content.document, "read") ?? { x: 0, y: 0 }),
      });
      if (channel.generation === generation) {
        renderedRef.current = content.document;
        setRendered(content.document);
      }
    };
    render().catch((error: unknown) => {
      if (channel.generation === generation) {
        report({ kind: "failed", message: `The document could not be rendered: ${String(error)}` });
      }
    });
  }, [ready, content, positions, report]);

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
        channel.call("clearFind", {}).catch(() => undefined);
      },
    };
    onFindTarget(target);
    return () => {
      onFindTarget(null);
    };
  }, [ready, onFindTarget]);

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
      </div>
    </div>
  );
}

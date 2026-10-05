import { useEffect, useRef, useState } from "react";

import { InlineNotice } from "../../components";
import type { DocumentSnapshot } from "../../generated/bindings";
import { checkFrameMessage, rendererDocumentUrl } from "../../ipc/content";
import { ContentFrameChannel, type FrameDiagnostic } from "./contentFrame";

/** Diagnostics kept on screen; older ones are dropped. */
const shownDiagnostics = 3;

/**
 * The content surface (SPEC-008 T2.4): the shared renderer in an opaque-origin iframe
 * (`sandbox="allow-scripts"`), loaded from the host's renderer protocol. The frame owns scrolling
 * and reports geometry; this component sends it the document to render and shows what the host
 * rejected or the frame blocked. Rendering starts no other work.
 */
export function ContentSurface({ document, title }: { document: DocumentSnapshot | null; title: string }) {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const channelRef = useRef<ContentFrameChannel | null>(null);
  const [ready, setReady] = useState(false);
  const [diagnostics, setDiagnostics] = useState<FrameDiagnostic[]>([]);

  useEffect(() => {
    const channel = new ContentFrameChannel(
      () => frameRef.current?.contentWindow ?? null,
      checkFrameMessage,
      {
        ready: () => {
          setReady(true);
        },
        // Geometry and interaction messages drive the reader's overlays (T2.9); none exist yet.
        rendererMessage: () => undefined,
        diagnostic: (diagnostic) => {
          setDiagnostics((shown) => [...shown, diagnostic].slice(-shownDiagnostics));
        },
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
  }, []);

  useEffect(() => {
    const channel = channelRef.current;
    if (!ready || channel === null || document === null) {
      return;
    }
    const generation = channel.beginGeneration();
    const render = async () => {
      await channel.call("setOverviewScrolling", { enabled: false, endSpans: {} });
      await channel.call("render", {
        markup: document.html,
        generationID: generation,
        discussionMarkers: {},
        preservePosition: false,
        savedPosition: null,
      });
    };
    render().catch((error: unknown) => {
      if (channel.generation === generation) {
        setDiagnostics((shown) =>
          [
            ...shown,
            { kind: "failed" as const, message: `The document could not be rendered: ${String(error)}` },
          ].slice(-shownDiagnostics),
        );
      }
    });
  }, [ready, document]);

  return (
    <div className="content-surface">
      {diagnostics.length > 0 && (
        <div className="content-surface-diagnostics">
          {diagnostics.map((diagnostic, index) => (
            <InlineNotice key={index} severity={diagnostic.kind === "blocked" ? "warning" : "error"}>
              {diagnostic.message}
            </InlineNotice>
          ))}
        </div>
      )}
      <iframe
        ref={frameRef}
        className="content-surface-frame"
        title={title}
        src={rendererDocumentUrl()}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
      />
    </div>
  );
}

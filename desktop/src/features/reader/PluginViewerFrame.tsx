import { type ReactElement, useEffect, useRef, useState } from "react";

import type { PluginViewer } from "../../generated/bindings";
import { pluginViewerUrl } from "../../ipc/plugins";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import { isViewerReady, type ViewerDocument, viewerLoadMessage } from "./pluginViewerMessages";

/** Props of {@link PluginViewerFrame}. */
export interface PluginViewerFrameProps {
  viewer: PluginViewer;
  title: string;
  document: ViewerDocument;
}

/**
 * Draws a document with an extension's viewer (SPEC-022 D9): the viewer page runs in a sandboxed
 * frame without `allow-same-origin`, so it has an opaque origin and no access to this window. The
 * frame says `peer-spec/ready` when it can listen; the interface answers with the document and the
 * appearance, and again for every new revision or appearance. Only the frame's own window is
 * heard, and only that one message. The frame stays mounted while the document changes, so the
 * viewer keeps its state; the caller keys it by extension and entry.
 */
export function PluginViewerFrame({ viewer, title, document }: PluginViewerFrameProps): ReactElement {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const appearance = useResolvedTheme();
  // Counts the ready signals, so a frame that reloads is answered again.
  const [readySignals, setReadySignals] = useState(0);

  useEffect(() => {
    const onMessage = (event: MessageEvent): void => {
      const frame = frameRef.current?.contentWindow;
      if (frame == null || event.source !== frame || !isViewerReady(event.data)) return;
      setReadySignals((count) => count + 1);
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, []);

  const { path, source, revision } = document;
  useEffect(() => {
    if (readySignals === 0) return;
    // The frame has an opaque origin, so "*" is the only target origin that reaches it.
    frameRef.current?.contentWindow?.postMessage(
      viewerLoadMessage({ path, source, revision }, appearance),
      "*",
    );
  }, [readySignals, path, source, revision, appearance]);

  return (
    <iframe
      ref={frameRef}
      className="plugin-viewer-frame"
      style={{ colorScheme: appearance }}
      title={title}
      src={pluginViewerUrl(viewer)}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
    />
  );
}

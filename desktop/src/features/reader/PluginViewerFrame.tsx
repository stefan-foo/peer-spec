import { type ReactElement, useEffect, useRef, useState } from "react";

import type { DocumentSelection, PluginViewer } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { pluginRequest, pluginViewerUrl } from "../../ipc/plugins";
import { useResolvedTheme } from "../../theme/useResolvedTheme";
import {
  isViewerReady,
  isViewerRequest,
  maxRequestsInFlight,
  readViewerRequest,
  readViewerPointerMode,
  readViewerSelection,
  type ViewerDocument,
  type ViewerResponseMessage,
  viewerErrorResponse,
  viewerLoadMessage,
  viewerResultResponse,
} from "./pluginViewerMessages";

/** Props of {@link PluginViewerFrame}. */
export interface PluginViewerFrameProps {
  /** The specification the document belongs to, for the viewer's requests. */
  specificationId: string;
  viewer: PluginViewer;
  title: string;
  document: ViewerDocument;
  /** Enables agent pointing only while the reader permits source actions. */
  pointerMode?: "own_agent" | null;
  /** Handles mode shortcuts from the sandbox; the reader retains mode ownership. */
  onPointerModeRequest?: ((mode: "own_agent" | null) => void) | undefined;
  /** Inserts a checked source passage into the open composer, when one is available. */
  onReference?: ((selection: DocumentSelection) => Promise<void>) | undefined;
  /** Opens an unsent agent draft anchored to a checked source passage. */
  onRefine?: ((selection: DocumentSelection) => Promise<void>) | undefined;
}

/**
 * Draws a document with an extension's viewer (SPEC-022 D9): the viewer page runs in a sandboxed
 * frame without `allow-same-origin`, so it has an opaque origin and no access to this window. The
 * frame says `peer-spec/ready` when it can listen; the interface answers with the document and the
 * appearance, and again for every new revision or appearance. A viewer whose extension allows it
 * may also post `peer-spec/request`; the interface forwards it to the core for the revision shown
 * (at most {@link maxRequestsInFlight} at once) and answers `peer-spec/response` (SPEC-031 §3).
 * Only the frame's own window is heard. The frame stays mounted while the document changes, so the
 * viewer keeps its state; the caller keys it by extension and entry.
 */
export function PluginViewerFrame({
  specificationId,
  viewer,
  title,
  document,
  pointerMode = null,
  onPointerModeRequest,
  onReference,
  onRefine,
}: PluginViewerFrameProps): ReactElement {
  const frameRef = useRef<HTMLIFrameElement>(null);
  const appearance = useResolvedTheme();
  // Counts the ready signals, so a frame that reloads is answered again.
  const [readySignals, setReadySignals] = useState(0);
  // What a request is about: the document shown when it arrives.
  const requestTarget = useRef({
    specificationId,
    viewer,
    document,
    onReference,
    onRefine,
    onPointerModeRequest,
  });
  useEffect(() => {
    requestTarget.current = {
      specificationId,
      viewer,
      document,
      onReference,
      onRefine,
      onPointerModeRequest,
    };
  }, [specificationId, viewer, document, onReference, onRefine, onPointerModeRequest]);

  useEffect(() => {
    let inFlight = 0;
    let mounted = true;
    const answer = (message: ViewerResponseMessage): void => {
      // The frame has an opaque origin, so "*" is the only target origin that reaches it.
      if (mounted) frameRef.current?.contentWindow?.postMessage(message, "*");
    };
    const onMessage = (event: MessageEvent): void => {
      const frame = frameRef.current?.contentWindow;
      if (frame == null || event.source !== frame) return;
      if (isViewerReady(event.data)) {
        setReadySignals((count) => count + 1);
        return;
      }
      const target = requestTarget.current;
      const pointing = readViewerPointerMode(event.data, target.document);
      if (pointing !== null) {
        if (pointing.mode === null || target.onRefine !== undefined) {
          target.onPointerModeRequest?.(pointing.mode);
        }
        return;
      }
      const selection = readViewerSelection(event.data, target.document);
      if (selection !== null) {
        if ("type" in selection) {
          answer(selection);
          return;
        }
        const action = selection.action === "reference" ? target.onReference : target.onRefine;
        if (action === undefined) {
          answer(
            viewerErrorResponse(
              selection.id,
              selection.action === "reference"
                ? "Open a discussion or draft before referencing this element in chat."
                : "This document cannot start an agent draft right now.",
            ),
          );
          return;
        }
        if (inFlight >= maxRequestsInFlight) {
          answer(
            viewerErrorResponse(selection.id, "Too many requests at once. Wait for an answer and try again."),
          );
          return;
        }
        inFlight += 1;
        Promise.resolve()
          .then(() => action(selection.selection))
          .then(
            () => {
              answer(viewerResultResponse(selection.id, null));
            },
            (error: unknown) => {
              answer(viewerErrorResponse(selection.id, describeFailure(error)));
            },
          )
          .finally(() => {
            inFlight -= 1;
          });
        return;
      }
      const read = readViewerRequest(event.data);
      if (read === null) return;
      if (!isViewerRequest(read)) {
        answer(read);
        return;
      }
      if (!target.viewer.requests) {
        answer(viewerErrorResponse(read.id, "This viewer cannot make requests."));
        return;
      }
      if (inFlight >= maxRequestsInFlight) {
        answer(viewerErrorResponse(read.id, "Too many requests at once. Wait for an answer and try again."));
        return;
      }
      inFlight += 1;
      pluginRequest(
        target.specificationId,
        target.viewer.plugin_id,
        target.document.path,
        target.document.revision,
        read.method,
        read.params,
      )
        .then(
          (result) => {
            answer(viewerResultResponse(read.id, result));
          },
          (error: unknown) => {
            answer(viewerErrorResponse(read.id, describeFailure(error)));
          },
        )
        .finally(() => {
          inFlight -= 1;
        });
    };
    window.addEventListener("message", onMessage);
    return () => {
      mounted = false;
      window.removeEventListener("message", onMessage);
    };
  }, []);

  const { path, source, revision } = document;
  // Only availability reaches the viewer; new callback identities must not resend the load.
  const canReference = onReference !== undefined;
  const canRefine = onRefine !== undefined;
  useEffect(() => {
    if (readySignals === 0) return;
    // The frame has an opaque origin, so "*" is the only target origin that reaches it.
    frameRef.current?.contentWindow?.postMessage(
      viewerLoadMessage(
        { path, source, revision },
        appearance,
        { reference: canReference, refine: canRefine },
        canRefine ? pointerMode : null,
      ),
      "*",
    );
  }, [readySignals, path, source, revision, appearance, canReference, canRefine, pointerMode]);

  return (
    <iframe
      ref={frameRef}
      className="plugin-viewer-frame"
      style={{ colorScheme: appearance }}
      aria-label={title}
      src={pluginViewerUrl(viewer)}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
    />
  );
}

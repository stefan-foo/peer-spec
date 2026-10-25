/** The document an extension viewer is asked to draw. */
export interface ViewerDocument {
  path: string;
  source: string;
  revision: string;
}

/** What the interface answers a viewer that is ready (SPEC-022 D9). */
export interface ViewerLoadMessage {
  type: "peer-spec/load";
  version: 1;
  document: ViewerDocument;
  appearance: "light" | "dark";
}

/**
 * Whether a message a viewer frame posted is its ready signal. Any other message, from the frame
 * or not, is ignored; the caller has already checked that the sender is the frame's own window.
 */
export function isViewerReady(data: unknown): boolean {
  return typeof data === "object" && data !== null && (data as { type?: unknown }).type === "peer-spec/ready";
}

/** The load message for a document and the appearance in effect. */
export function viewerLoadMessage(
  document: ViewerDocument,
  appearance: ViewerLoadMessage["appearance"],
): ViewerLoadMessage {
  return { type: "peer-spec/load", version: 1, document, appearance };
}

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

/** A viewer's question for its extension's program (SPEC-031 §3). */
export interface ViewerRequest {
  id: string;
  method: string;
  params: unknown;
}

/** What the interface answers a viewer request: the program's result or why there is none. */
export type ViewerResponseMessage =
  | { type: "peer-spec/response"; id: string; result: unknown }
  | { type: "peer-spec/response"; id: string; error: { message: string } };

/** How many requests of one frame may wait for their answer at once. */
export const maxRequestsInFlight = 4;

const maxRequestIdLength = 64;
const maxParamsBytes = 1024 * 1024;
const methodPattern = /^[a-z][a-z0-9_.-]{0,63}$/;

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

/**
 * Reads a `peer-spec/request` message a viewer frame posted. `null` when it is not a request or
 * has no usable `id` (nothing can be answered); a request whose method or parameters break the
 * rules becomes the error response to send back at once. The core checks the same rules again.
 */
export function readViewerRequest(data: unknown): ViewerRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, method, params } = data as Record<string, unknown>;
  if (type !== "peer-spec/request" || typeof id !== "string" || id === "" || id.length > maxRequestIdLength) {
    return null;
  }
  if (typeof method !== "string" || !methodPattern.test(method)) {
    return viewerErrorResponse(id, "The request method is not valid.");
  }
  let json: string;
  try {
    json = JSON.stringify(params ?? null);
  } catch {
    // A structured clone can carry what JSON cannot, such as a cycle or a BigInt.
    return viewerErrorResponse(id, "The request parameters are not JSON.");
  }
  if (new TextEncoder().encode(json).length > maxParamsBytes) {
    return viewerErrorResponse(id, "The request parameters are larger than 1 MiB.");
  }
  return { id, method, params: params ?? null };
}

/** Whether {@link readViewerRequest} read a request to forward rather than an answer to send. */
export function isViewerRequest(read: ViewerRequest | ViewerResponseMessage): read is ViewerRequest {
  return !("type" in read);
}

/** The answer carrying the program's `result`. */
export function viewerResultResponse(id: string, result: unknown): ViewerResponseMessage {
  return { type: "peer-spec/response", id, result };
}

/** The answer saying why a request has no result. */
export function viewerErrorResponse(id: string, message: string): ViewerResponseMessage {
  return { type: "peer-spec/response", id, error: { message } };
}

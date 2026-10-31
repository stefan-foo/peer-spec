import type { DocumentSelection } from "../../generated/bindings";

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
  capabilities: ViewerCapabilities;
  /** Agent pointing in the reader; absent in older hosts. */
  pointerMode?: "own_agent" | null;
  /**
   * What the viewer last saved with `peer-spec/view-state` for this extension, specification and
   * path during this app session; `null` when nothing is kept. Absent in older hosts.
   */
  viewState?: unknown;
  /**
   * The JSON object the extension last saved with `peer-spec/preferences`, shared by all its
   * documents and kept across restarts; `null` when none is saved or not read yet. Absent in older
   * hosts.
   */
  preferences?: ViewerPreferences | null;
}

/** An extension's saved preferences: a JSON object. */
export type ViewerPreferences = Record<string, unknown>;

/** A view state a viewer saved for the document at `path`. */
export interface ViewerViewState {
  path: string;
  state: unknown;
}

/** Source actions currently available in the containing reader. */
export interface ViewerCapabilities {
  reference: boolean;
  refine: boolean;
}

/** A source-bound action initiated from an extension viewer. */
export interface ViewerSelectionRequest {
  id: string;
  action: "reference" | "refine";
  selection: DocumentSelection;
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
/** The largest view state kept, as JSON text in UTF-8 bytes. */
export const maxViewStateBytes = 256 * 1024;
/** The largest preferences saved, as JSON text in UTF-8 bytes; the core enforces the same limit. */
export const maxPreferencesBytes = 16 * 1024;

/**
 * `value` as JSON text when it is JSON of at most `limit` UTF-8 bytes; `null` otherwise. A
 * structured clone can carry what JSON cannot, such as a cycle, a BigInt or `undefined`.
 */
function boundedJson(value: unknown, limit: number): string | null {
  // `undefined` (and functions or symbols) stringify to `undefined`, which the typings omit.
  let json: unknown;
  try {
    json = JSON.stringify(value);
  } catch {
    return null;
  }
  if (typeof json !== "string" || new TextEncoder().encode(json).length > limit) return null;
  return json;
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
  capabilities: ViewerCapabilities = { reference: false, refine: false },
  pointerMode: ViewerLoadMessage["pointerMode"] = null,
  viewState: unknown = null,
  preferences: ViewerPreferences | null = null,
): ViewerLoadMessage {
  return {
    type: "peer-spec/load",
    version: 1,
    document,
    appearance,
    capabilities,
    pointerMode,
    viewState,
    preferences,
  };
}

/**
 * Reads a `peer-spec/view-state` message: the state (any JSON value of at most 256 KiB) the viewer
 * keeps for the document at `path`, as a JSON copy. `null` for any other message or a state that
 * is not JSON or too large; such a state is not kept.
 */
export function readViewerViewState(data: unknown): ViewerViewState | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, path, state } = data as Record<string, unknown>;
  if (type !== "peer-spec/view-state" || typeof path !== "string" || path === "") return null;
  const json = boundedJson(state, maxViewStateBytes);
  return json === null ? null : { path, state: JSON.parse(json) as unknown };
}

/**
 * Reads a `peer-spec/preferences` message: the extension's preferences, a JSON object of at most
 * 16 KiB, as a JSON copy. `null` for any other message, or preferences that are not a JSON object
 * or too large; such preferences are not saved.
 */
export function readViewerPreferences(data: unknown): ViewerPreferences | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, preferences } = data as Record<string, unknown>;
  if (type !== "peer-spec/preferences") return null;
  const json = boundedJson(preferences, maxPreferencesBytes);
  if (json === null) return null;
  // Checked on the JSON copy: an object such as a Date becomes a string in JSON.
  const copy = JSON.parse(json) as unknown;
  return typeof copy === "object" && copy !== null && !Array.isArray(copy)
    ? (copy as ViewerPreferences)
    : null;
}

/** A viewer can change pointing only for the exact document it is currently displaying. */
export function readViewerPointerMode(
  data: unknown,
  document: ViewerDocument,
): { mode: "own_agent" | null } | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, path, revision, mode } = data as Record<string, unknown>;
  if (
    type !== "peer-spec/pointer-mode" ||
    path !== document.path ||
    revision !== document.revision ||
    (mode !== null && mode !== "own_agent")
  )
    return null;
  return { mode };
}

/**
 * Reads a viewer action against the exact source it was shown. The frame cannot supply another
 * document or invented source text; the core checks this revision again when creating the anchor.
 */
export function readViewerSelection(
  data: unknown,
  document: ViewerDocument,
): ViewerSelectionRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, action, path, revision, selection } = data as Record<string, unknown>;
  if (
    type !== "peer-spec/selection" ||
    typeof id !== "string" ||
    id === "" ||
    id.length > maxRequestIdLength
  ) {
    return null;
  }
  if (action !== "reference" && action !== "refine") {
    return viewerErrorResponse(id, "This viewer action is not supported.");
  }
  if (path !== document.path || revision !== document.revision) {
    return viewerErrorResponse(id, "The document changed. Select the element again in the current model.");
  }
  if (typeof selection !== "object" || selection === null) {
    return viewerErrorResponse(id, "Select a nonempty passage of the displayed document.");
  }
  const { start_utf16: start, end_utf16: end } = selection as Record<string, unknown>;
  const splitsSurrogate = (offset: number): boolean => {
    const before = document.source.charCodeAt(offset - 1);
    const after = document.source.charCodeAt(offset);
    return before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff;
  };
  if (
    typeof start !== "number" ||
    typeof end !== "number" ||
    !Number.isSafeInteger(start) ||
    !Number.isSafeInteger(end) ||
    start < 0 ||
    end <= start ||
    end > document.source.length ||
    splitsSurrogate(start) ||
    splitsSurrogate(end)
  ) {
    return viewerErrorResponse(id, "Select a nonempty passage of the displayed document.");
  }
  return { id, action, selection: { start_utf16: start, end_utf16: end, kind: "Text" } };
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

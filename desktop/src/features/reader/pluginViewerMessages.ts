import type { DocumentSelection, ViewerAsk, ViewerAskContext } from "../../generated/bindings";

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
  /** Whether the viewer fills the window (full screen); absent in older hosts. */
  fullScreen?: boolean;
  /** The open discussions this viewer asked in on the document, newest first; absent in older hosts. */
  asks?: ViewerAgentAsk[];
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
  /** An unsent viewer draft can retain private source context. */
  refineContext?: boolean;
  /** `peer-spec/selection` with action `ask`: a request for your own agent in the background. */
  ask: boolean;
  /** Separate private context on an ask, without adding it to the person's message. */
  askContext?: boolean;
  /** `peer-spec/full-screen`: the viewer may fill the window. */
  fullScreen: boolean;
  /**
   * `peer-spec/edit` and `peer-spec/undo-edit`: the viewer may change the document as the person's
   * own change through its program (the core decides, `PluginViewer.edits`).
   */
  edit: boolean;
  /** Native reveal of an artifact resolved by the installed program; absent in older hosts. */
  revealArtifact?: boolean;
}

/** Which discussion a viewer's request goes to. */
export type ViewerConversation = "continue" | "new";

/** A source-bound action initiated from an extension viewer. */
export type ViewerSelectionRequest =
  | { id: string; action: "reference"; selection: DocumentSelection }
  | { id: string; action: "refine"; selection: DocumentSelection; context?: ViewerAskContext }
  | {
      id: string;
      action: "ask";
      selection: DocumentSelection;
      /** The person's request as the viewer wrote it; the core refuses blank or overlong text. */
      text: string;
      conversation: ViewerConversation;
      context?: ViewerAskContext;
    };

/**
 * The longest request text the frame forwards, in UTF-16 code units: a transport bound well above
 * the core's limit on the request itself, which the core checks.
 */
export const maxAskTextLength = 64 * 1024;

/** What the viewer is told about one discussion it asked in (`peer-spec/agent`). */
export interface ViewerAgentAsk {
  discussion: string;
  /** The agent's turns: one runs or waits, or how the latest ended. */
  state: "cooking" | "done" | "failed" | "stopped";
  /** The newest change of the discussion, or `null` before the agent made one. */
  result: {
    state: "ready" | "applied" | "kept" | "discarded" | "undone";
    /** It changes other files too, so Keep opens its review instead. */
    otherFiles: boolean;
  } | null;
  /** The core says the newest change can be taken back with `decide(…, "undo")`. */
  undo: boolean;
}

/** The frame's form of the core's viewer asks; the decisions are the core's. */
export function viewerAgentAsks(asks: readonly ViewerAsk[]): ViewerAgentAsk[] {
  return asks.map((ask) => ({
    discussion: ask.conversation_id,
    state: ask.turn,
    result: ask.result === null ? null : { state: ask.result.state, otherFiles: ask.result.other_files },
    undo: ask.decisions.undo !== null,
  }));
}

/** What `peer-spec/agent` tells the frame: a listed discussion's state, or that it left the list. */
export type ViewerAgentMessage =
  | ({ type: "peer-spec/agent" } & ViewerAgentAsk)
  | { type: "peer-spec/agent"; discussion: string; state: "closed"; result: null; undo: false };

/** Host to frame: the state of one discussion the viewer asked in changed. */
export function viewerAgentMessage(ask: ViewerAgentAsk): ViewerAgentMessage {
  return { type: "peer-spec/agent", ...ask };
}

/**
 * Host to frame: a discussion the viewer was told about is no longer listed (resolved, deleted, or
 * older than the listed ones), so the viewer drops it.
 */
export function viewerAgentClosedMessage(discussion: string): ViewerAgentMessage {
  return { type: "peer-spec/agent", discussion, state: "closed", result: null, undo: false };
}

/** Host to frame: the viewer entered or left full screen. */
export function viewerFullScreenMessage(on: boolean): { type: "peer-spec/full-screen"; on: boolean } {
  return { type: "peer-spec/full-screen", on };
}

/** A decision a viewer asks for on the newest change of one of its discussions. */
export interface ViewerDecisionRequest {
  id: string;
  discussion: string;
  decision: "keep" | "discard" | "undo";
}

/** A viewer's edit: its program computes the person's own change of the document at `revision`. */
export interface ViewerEditRequest {
  id: string;
  revision: string;
  method: string;
  params: unknown;
}

/** A viewer's undo of the own change `change` (a local history entry) it made in the shown document. */
export interface ViewerUndoEditRequest {
  id: string;
  change: number;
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
  capabilities: ViewerCapabilities = {
    reference: false,
    refine: false,
    ask: false,
    fullScreen: false,
    edit: false,
  },
  pointerMode: ViewerLoadMessage["pointerMode"] = null,
  viewState: unknown = null,
  preferences: ViewerPreferences | null = null,
  fullScreen = false,
  asks: ViewerAgentAsk[] = [],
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
    fullScreen,
    asks,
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
 * Only an ask may carry an empty range; the core accepts one only on an empty document.
 */
export function readViewerSelection(
  data: unknown,
  document: ViewerDocument,
): ViewerSelectionRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, action, path, revision, selection, text, conversation, context } = data as Record<
    string,
    unknown
  >;
  if (
    type !== "peer-spec/selection" ||
    typeof id !== "string" ||
    id === "" ||
    id.length > maxRequestIdLength
  ) {
    return null;
  }
  if (action !== "reference" && action !== "refine" && action !== "ask") {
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
    end < start ||
    (end === start && action !== "ask") ||
    end > document.source.length ||
    splitsSurrogate(start) ||
    splitsSurrogate(end)
  ) {
    return viewerErrorResponse(id, "Select a nonempty passage of the displayed document.");
  }
  const checked: DocumentSelection = { start_utf16: start, end_utf16: end, kind: "Text" };
  let checkedContext: ViewerAskContext | undefined;
  if (action !== "reference" && context !== undefined && context !== null) {
    if (typeof context !== "object" || Array.isArray(context))
      return viewerErrorResponse(id, "The agent context is invalid.");
    const { label, instructions } = context as Record<string, unknown>;
    if (
      typeof label !== "string" ||
      !label.trim() ||
      Array.from(label).length > 160 ||
      typeof instructions !== "string" ||
      !instructions.trim() ||
      new TextEncoder().encode(instructions).length > 16 * 1024
    ) {
      return viewerErrorResponse(
        id,
        "Agent context needs a readable label (at most 160 characters) and instructions (at most 16 KiB).",
      );
    }
    checkedContext = { label, instructions };
  }
  const extra = checkedContext === undefined ? {} : { context: checkedContext };
  if (action === "reference") return { id, action, selection: checked };
  if (action === "refine") return { id, action, selection: checked, ...extra };
  if (typeof text !== "string" || text.length > maxAskTextLength) {
    return viewerErrorResponse(id, "The request text is missing or too long to send.");
  }
  if (conversation !== "continue" && conversation !== "new") {
    return viewerErrorResponse(id, "Say whether the request continues the discussion or starts a new one.");
  }
  return { id, action, selection: checked, text, conversation, ...extra };
}

/** Reads a `peer-spec/open-discussion` message: the discussion the viewer wants shown. */
export function readViewerOpenDiscussion(data: unknown): { discussion: string } | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, discussion } = data as Record<string, unknown>;
  if (type !== "peer-spec/open-discussion" || typeof discussion !== "string" || discussion === "")
    return null;
  return { discussion };
}

/**
 * Reads a `peer-spec/full-screen` message: whether the viewer asks to fill the window while it
 * shows `document`. `null` for any other message, or one about another document.
 */
export function readViewerFullScreen(data: unknown, document: ViewerDocument): { on: boolean } | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, on, path } = data as Record<string, unknown>;
  if (type !== "peer-spec/full-screen" || typeof on !== "boolean" || path !== document.path) return null;
  return { on };
}

/**
 * Reads a `peer-spec/decision` message: Keep, Discard or Undo of the newest change of a discussion
 * the viewer asked in. `null` without a usable `id`; a malformed decision becomes its error answer.
 */
export function readViewerDecision(data: unknown): ViewerDecisionRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, discussion, decision } = data as Record<string, unknown>;
  if (
    type !== "peer-spec/decision" ||
    typeof id !== "string" ||
    id === "" ||
    id.length > maxRequestIdLength
  ) {
    return null;
  }
  if (typeof discussion !== "string" || discussion === "") {
    return viewerErrorResponse(id, "Name the discussion of the change.");
  }
  if (decision !== "keep" && decision !== "discard" && decision !== "undo") {
    return viewerErrorResponse(id, "This decision is not supported.");
  }
  return { id, discussion, decision };
}

/**
 * Reads a `peer-spec/edit` message: the program method, its parameters and the revision the viewer
 * changes. `null` without a usable `id`; a malformed edit becomes its error answer. The core checks
 * the revision, the method and the parameters again.
 */
export function readViewerEdit(data: unknown): ViewerEditRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, revision, method, params } = data as Record<string, unknown>;
  if (type !== "peer-spec/edit" || typeof id !== "string" || id === "" || id.length > maxRequestIdLength) {
    return null;
  }
  if (typeof revision !== "string" || revision === "") {
    return viewerErrorResponse(id, "Name the revision of the document the edit changes.");
  }
  const request = readViewerRequest({ type: "peer-spec/request", id, method, params });
  if (request === null || !isViewerRequest(request)) return request;
  return { id, revision, method: request.method, params: request.params };
}

/**
 * Reads a `peer-spec/undo-edit` message: the local history entry of an edit of `document` to undo.
 * `null` without a usable `id`; a malformed undo, or one about another document, becomes its error
 * answer.
 */
export function readViewerUndoEdit(
  data: unknown,
  document: ViewerDocument,
): ViewerUndoEditRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, change, path } = data as Record<string, unknown>;
  if (
    type !== "peer-spec/undo-edit" ||
    typeof id !== "string" ||
    id === "" ||
    id.length > maxRequestIdLength
  ) {
    return null;
  }
  if (path !== document.path) {
    return viewerErrorResponse(id, "The document changed. Undo the change in its own document.");
  }
  if (typeof change !== "number" || !Number.isSafeInteger(change) || change < 1) {
    return viewerErrorResponse(id, "Name the change to undo.");
  }
  return { id, change };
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

/** Reads an opaque artifact id only; the frame cannot name a path or a program method. */
export function readViewerRevealArtifact(
  data: unknown,
): { id: string; artifactId: string } | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, artifactId } = data as Record<string, unknown>;
  if (
    type !== "peer-spec/reveal-artifact" ||
    typeof id !== "string" ||
    id === "" ||
    id.length > maxRequestIdLength
  )
    return null;
  if (
    typeof artifactId !== "string" ||
    !/^[A-Za-z0-9_-]{1,128}$/.test(artifactId) ||
    Object.keys(data).some((key) => !["type", "id", "artifactId"].includes(key))
  )
    return viewerErrorResponse(id, "Reveal needs only an artifact id, not a file path or method.");
  return { id, artifactId };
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

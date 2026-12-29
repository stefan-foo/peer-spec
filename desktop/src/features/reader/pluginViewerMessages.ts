import rendererProtocol from "../../../../renderer/protocol.json";
import type { DocumentSelection, ViewerAsk, ViewerAskContext } from "../../generated/bindings";
import { maxAttachments } from "../composer/attachmentFiles";
import { isDraftImage, maxDraftImagesBytes } from "./viewerDraftImage";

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
  /** Opaque document handle, present only when the live viewer can keep private data. */
  privateStateScope?: string;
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
  /** The reader reviews proposed messages before opening its unsent composer. */
  compose?: boolean;
  openLink?: boolean;
  peerDraft?: "text" | "images";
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
  privateState?: boolean;
}

/** Which discussion a viewer's request goes to. */
export type ViewerConversation = "continue" | "new";

/** Plain text and still images for an unsent draft. Only the host sets visibility and recipient. */
export interface ViewerDraft {
  recipient: "agent" | "peers";
  message: string;
  images: Blob[];
}

function readDraft(data: unknown): ViewerDraft | null {
  if (typeof data !== "object" || !data) return null;
  const { recipient, message, images } = data as Record<string, unknown>;
  if (
    (recipient !== "agent" && recipient !== "peers") ||
    typeof message !== "string" ||
    !message.trim() ||
    message.includes("\0") ||
    new TextEncoder().encode(message).length > 16 * 1024 ||
    !Array.isArray(images) ||
    images.length > maxAttachments
  )
    return null;
  const accepted: Blob[] = [];
  let total = 0;
  for (const image of images) {
    if (!isDraftImage(image)) return null;
    total += image.size;
    if (total > maxDraftImagesBytes) return null;
    accepted.push(image);
  }
  return { recipient, message, images: accepted };
}

/** A source-bound action initiated from an extension viewer. */
export type ViewerSelectionRequest =
  | { id: string; action: "openLink"; url: string }
  | { id: string; action: "reference"; selection: DocumentSelection }
  | { id: string; action: "refine"; selection: DocumentSelection; context?: ViewerAskContext }
  | {
      id: string;
      action: "compose";
      selection: DocumentSelection;
      draft: ViewerDraft;
      context?: ViewerAskContext;
    }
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

/** A viewer can select a complete source token, never supply a destination of its own.
 * Check the literal before URL can erase empty user information, stray slashes or controls.
 * The browser opens the same canonical address that the host will display. */
function selectedHttpsUrl(source: string, start: number, end: number): string | null {
  const limit = rendererProtocol.limits.maximumExternalUrlBytes;
  if (end - start > limit) return null;
  const before = source[start - 1];
  const after = source[end];
  const wrapped = (before === "(" && after === ")") || (before === "'" && after === "'");
  if (
    !wrapped &&
    ((before !== undefined && !/[\s"<]/u.test(before)) || (after !== undefined && !/[\s">]/u.test(after)))
  )
    return null;

  const literal = source.slice(start, end);
  if (
    !/^https:\/\//iu.test(literal) ||
    /[\s\\"<>\p{Cc}\p{Cf}\p{Cs}]/u.test(literal) ||
    new TextEncoder().encode(literal).length > limit
  )
    return null;
  const authority = literal.slice("https://".length).split(/[/?#]/u, 1)[0];
  if (!authority || /[@%]/u.test(authority) || authority.endsWith(":")) return null;

  const path = literal.slice("https://".length + authority.length).split(/[?#]/u, 1)[0] ?? "";
  if (/\/(?:\.|%2e){1,2}(?=\/|$)/iu.test(path)) return null;

  let target: URL;
  try {
    target = new URL(literal);
  } catch {
    return null;
  }
  if (
    target.protocol !== "https:" ||
    !target.hostname ||
    target.username ||
    target.password ||
    new TextEncoder().encode(target.href).length > limit
  )
    return null;
  // A shortened or non-decimal IPv4 literal may resolve to an unrelated-looking address.
  if (/^[0-9.]+$/u.test(target.hostname) && authority.split(":", 1)[0] !== target.hostname) return null;
  return target.href;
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
  const { type, id, action, path, revision, selection, text, conversation, context, draft } = data as Record<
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
  if (
    action !== "reference" &&
    action !== "refine" &&
    action !== "ask" &&
    action !== "compose" &&
    action !== "openLink"
  ) {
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
  if (action === "openLink") {
    const url = selectedHttpsUrl(document.source, start, end);
    return url === null
      ? viewerErrorResponse(id, "Select a complete HTTPS link without account details.")
      : { id, action, url };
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
  if (action === "compose") {
    const proposed = readDraft(draft);
    if (!proposed) return viewerErrorResponse(id, "Check the draft recipient, message and images.");
    if (proposed.recipient === "agent" && checkedContext === undefined) {
      return viewerErrorResponse(id, "Include source context for the private question.");
    }
    if (proposed.recipient === "peers" && checkedContext !== undefined) {
      return viewerErrorResponse(id, "A group message cannot include private agent context.");
    }
    return { id, action, selection: checked, draft: proposed, ...extra };
  }
  if (draft !== undefined) return viewerErrorResponse(id, "Only an unsent composer can receive a draft.");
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

export interface ViewerResource {
  digest: string;
  bytes: Blob;
}

/** The core verifies actual contents, the document reference and the current package. */
export function isViewerResource(value: unknown): value is ViewerResource {
  if (typeof value !== "object" || value === null || !("digest" in value) || !("bytes" in value))
    return false;
  const { digest, bytes } = value;
  return (
    typeof digest === "string" &&
    /^[a-f0-9]{64}$/.test(digest) &&
    bytes instanceof Blob &&
    bytes.size > 0 &&
    bytes.size <= 32 * 1024 * 1024
  );
}

type PrivateStateRequest = { id: string; scope: string } & (
  | { action: "read" }
  | { action: "save"; expected: string | null; value: string | null }
  | { action: "autosave"; value: string }
  | { action: "readFile"; digest: string }
  | ({ action: "saveFile" } & ViewerResource)
);

/** Structured cloning preserves Blobs, Maps and undefined fields that JSON silently loses.
 * Check every value before replacing a saved answer. A lower bound on the encoded length
 * stops expansion of shared subtrees before stringification. The final limit is exact UTF-8. */
function privateDocumentJson(value: object): string | null {
  const limit = 8 * 1024 * 1024;
  let remaining = limit;
  const visit = (item: unknown, depth: number): boolean => {
    if (--remaining < 0) return false;
    if (item === null || typeof item === "boolean") return true;
    if (typeof item === "number") return Number.isFinite(item);
    if (typeof item === "string") {
      remaining -= item.length;
      return remaining >= 0 && !/\p{Cs}/u.test(item);
    }
    // Match the core JSON parser's recursion limit. This also terminates cycles.
    if (typeof item !== "object" || depth >= 127) return false;
    if (Array.isArray(item)) {
      if (item.length > remaining || Object.keys(item).length !== item.length) return false;
      for (const entry of item) {
        if (!visit(entry, depth + 1)) return false;
      }
      return true;
    }
    const prototype: unknown = Object.getPrototypeOf(item);
    if (prototype !== Object.prototype && prototype !== null) return false;
    const fields = item as Record<string, unknown>;
    for (const key of Object.keys(fields)) {
      remaining -= key.length;
      if (remaining < 0 || /\p{Cs}/u.test(key) || !visit(fields[key], depth + 1)) return false;
    }
    return true;
  };
  return visit(value, 0) ? boundedJson(value, limit) : null;
}

/** Only a short-lived handle identifies the displayed document. A frame never supplies a path. */
export function readViewerPrivateState(data: unknown): PrivateStateRequest | ViewerResponseMessage | null {
  if (typeof data !== "object" || data === null) return null;
  const { type, id, scope, action, expected, value } = data as Record<string, unknown>;
  if (type !== "peer-spec/private-state" || typeof id !== "string" || !id || id.length > maxRequestIdLength)
    return null;
  const invalid = () => viewerErrorResponse(id, "Invalid private document data request.");
  if (typeof scope !== "string" || !scope || scope.length > 64) return invalid();
  const keys = Object.keys(data);
  if (
    action === "readFile" &&
    keys.length === 5 &&
    "digest" in data &&
    typeof data.digest === "string" &&
    /^[a-f0-9]{64}$/.test(data.digest)
  ) {
    return { action, id, scope, digest: data.digest };
  }
  if (action === "saveFile" && keys.length === 6 && isViewerResource(data)) {
    return { action, id, scope, digest: data.digest, bytes: data.bytes };
  }
  if (action === "read" && keys.length === 4) return { action, id, scope };
  if (action !== "autosave" && action !== "save") return invalid();
  if (action === "autosave" && (keys.length !== 5 || value === null)) return invalid();
  if (action === "save" && keys.length !== 6) return invalid();
  const version = action === "save" ? expected : null;
  if (version !== null && (typeof version !== "string" || !version || version.length > 128)) return invalid();
  if (value === null && action === "save") return { action, id, scope, expected: version, value };
  if (typeof value !== "object" || value === null || Array.isArray(value)) return invalid();
  const json = privateDocumentJson(value);
  if (json === null) {
    return viewerErrorResponse(
      id,
      "Private data must be a JSON object up to 8 MiB. Encode images as text and avoid circular or deeply nested values.",
    );
  }
  if (action === "autosave") return { action, id, scope, value: json };
  return { action, id, scope, expected: version, value: json };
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

/** Appearance the host currently uses; also set as `document.documentElement.dataset.appearance`. */
export type PeerSpecAppearance = "light" | "dark";

/** The document the host asks the viewer to draw. */
export interface PeerSpecViewerDocument {
  /** Path of the file within its project. */
  path: string;
  /** The file's saved text. */
  source: string;
  /** Content digest of `source`; changes whenever the saved bytes change. */
  revision: string;
}

/** An extension's saved preferences: a JSON object of at most 16 KiB. */
export type PeerSpecViewerPreferences = Record<string, unknown>;

/** What the containing reader allows for the shown document now; older hosts omit `ask`, `fullScreen` and `edit`. */
export interface PeerSpecCapabilities {
  /** `reference`: a chat composer is open to insert a passage reference into. */
  reference: boolean;
  /** `refine` and agent pointing: an unsent agent draft can be opened. */
  refine: boolean;
  /** `refine` accepts separate agent context; older hosts omit this capability. */
  refineContext?: boolean;
  /** The host can review a suggested answer-only draft before opening the composer. */
  compose?: boolean;
  /** The user may open a literal HTTPS address in the displayed source after review. */
  openLink?: boolean;
  /** Available only for a shared discussion. Joined guests have text-only peer drafts. */
  peerDraft?: "text" | "images";
  /** `ask`: a request can go to the person's own agent in the background. */
  ask: boolean;
  /** `ask` accepts separate agent context; older hosts omit this capability. */
  askContext?: boolean;
  /** `setFullScreen`: the viewer can fill the window. */
  fullScreen: boolean;
  /**
   * `edit` and `undoEdit`: the viewer opts in with `edits = true` in `plugin.toml` and the document
   * takes the person's own changes now (not a guest's copy, no agent result on screen).
   */
  edit: boolean;
  /** Reveals a program-resolved raster artifact in the file manager; absent in older hosts. */
  revealArtifact?: boolean;
  /** Private data for this document only. */
  privateState?: boolean;
}

/** Agent pointing in the reader. */
export type PeerSpecPointerMode = "own_agent" | null;

/** A source passage in UTF-16 offsets of the document's text, `[start_utf16, end_utf16)`. */
export interface PeerSpecSelection {
  start_utf16: number;
  end_utf16: number;
}

/** Private agent instructions about the selected source; only the readable label appears in chat. */
export interface PeerSpecAskContext {
  /** A nonblank human label, at most 160 Unicode characters. */
  label: string;
  /** Nonblank untrusted context, at most 16 KiB of UTF-8. Never part of the person's message text. */
  instructions: string;
}

/** Which discussion a request goes to: the viewer's ongoing one of the document, or a new one. */
export type PeerSpecConversation = "continue" | "new";

/** The agent's turns of a discussion the viewer asked in: one runs or waits, or how the latest ended. */
export type PeerSpecAgentState = "cooking" | "done" | "failed" | "stopped";

/** What became of the newest change of a discussion the viewer asked in. */
export interface PeerSpecAgentResult {
  /**
   * `ready`: it waits for Keep or Discard (the discussion reviews changes first); `applied`: the
   * agent changed the files directly; `kept`: accepted after review; `discarded`; `undone`.
   */
  state: "ready" | "applied" | "kept" | "discarded" | "undone";
  /** It changes files other than the shown document, so Keep is done in the discussion's review. */
  otherFiles: boolean;
}

/** One open discussion the viewer asked in on the shown document. */
export interface PeerSpecAgentAsk {
  discussion: string;
  state: PeerSpecAgentState;
  /** `null` until the agent made a change. */
  result: PeerSpecAgentResult | null;
  /** The newest change is in the files (applied or kept), so `decide(discussion, "undo")` may take it back. */
  undo: boolean;
}

/**
 * A discussion the viewer was told about that is no longer listed: resolved, deleted or older
 * than the listed ones. It is dropped from the latest load's `asks`.
 */
export interface PeerSpecClosedAsk {
  discussion: string;
  state: "closed";
  result: null;
  undo: false;
}

/** What `ask` resolves with: the discussion the request went to and whether it continued one. */
export interface PeerSpecAskReceipt {
  discussion: string;
  conversation: "continued" | "started";
}

/** What `onLoad` callbacks receive. */
export interface PeerSpecViewerLoad {
  document: PeerSpecViewerDocument;
  appearance: PeerSpecAppearance;
  capabilities: PeerSpecCapabilities;
  /** Null in previews and on hosts that do not grant this capability. */
  privateState: PeerSpecPrivateState | null;
  pointerMode: PeerSpecPointerMode;
  /**
   * What `saveViewState` last kept for this document during this app session; `null` when
   * nothing is kept (or the host is older).
   */
  viewState: unknown;
  /**
   * What `savePreferences` last saved for this extension; `null` when nothing is saved, the host
   * has not read them yet (a later load carries them), or the host is older.
   */
  preferences: PeerSpecViewerPreferences | null;
  /** Whether the viewer fills the window now; `onFullScreen` hears later changes. */
  fullScreen: boolean;
  /** The open discussions the viewer asked in on the document, newest first; `onAgent` hears changes. */
  asks: PeerSpecAgentAsk[];
}

/** Frame to host, posted once at startup. */
export interface PeerSpecReadyMessage {
  type: "peer-spec/ready";
}

/** Host to frame, sent after `ready` and again on every new revision or appearance. */
export interface PeerSpecLoadMessage {
  type: "peer-spec/load";
  version: 1;
  document: PeerSpecViewerDocument;
  appearance: PeerSpecAppearance;
  capabilities?: PeerSpecCapabilities;
  privateStateScope?: string;
  pointerMode?: PeerSpecPointerMode;
  viewState?: unknown;
  preferences?: PeerSpecViewerPreferences | null;
  fullScreen?: boolean;
  asks?: PeerSpecAgentAsk[];
}

/** Frame to host: keep `state` (JSON, at most 256 KiB) for the document at `path` until the app quits. */
export interface PeerSpecViewStateMessage {
  type: "peer-spec/view-state";
  path: string;
  state: unknown;
}

/** Frame to host: save `preferences` (a JSON object, at most 16 KiB) for the extension. */
export interface PeerSpecPreferencesMessage {
  type: "peer-spec/preferences";
  preferences: PeerSpecViewerPreferences;
}

/** Frame to host: a question for the extension's program (needs `requests = true`). */
export interface PeerSpecRequestMessage {
  type: "peer-spec/request";
  /** At most 64 characters; the response carries it back. */
  id: string;
  /** Matches `^[a-z][a-z0-9_.-]{0,63}$`. */
  method: string;
  /** JSON, at most 1 MiB. */
  params: unknown;
}

/** Frame to host: reveal an installed-program-resolved artifact; never carries a filesystem path. */
export interface PeerSpecRevealArtifactMessage {
  type: "peer-spec/reveal-artifact";
  /** At most 64 characters; the normal response carries it back. */
  id: string;
  /** 1–128 ASCII letters, digits, underscores or hyphens. */
  artifactId: string;
}

/**
 * Frame to host: a source action on a passage of the shown revision. `ask` also carries `text`
 * (at most 4000 characters, not blank) and `conversation`, and is answered with a
 * {@link PeerSpecAskReceipt}; `reference`, `refine` and `compose` are answered with `null`.
 */
export type PeerSpecSelectionMessage = {
  type: "peer-spec/selection";
  id: string;
  path: string;
  revision: string;
  selection: PeerSpecSelection;
} & (
  | { action: "reference" }
  | { action: "openLink" }
  | { action: "compose"; draft: { recipient: "agent"; message: string; images: Blob[] }; context: PeerSpecAskContext }
  | { action: "compose"; draft: { recipient: "peers"; message: string; images: Blob[] }; context?: never }
  | { action: "refine"; context?: PeerSpecAskContext }
  | { action: "ask"; text: string; conversation: PeerSpecConversation; context?: PeerSpecAskContext }
);

/** Host to frame: the state of one discussion the viewer asked in changed, or it closed. */
export type PeerSpecAgentMessage = { type: "peer-spec/agent" } & (PeerSpecAgentAsk | PeerSpecClosedAsk);

/** Frame to host: show a discussion the viewer asked in, in the Discussions panel. */
export interface PeerSpecOpenDiscussionMessage {
  type: "peer-spec/open-discussion";
  discussion: string;
}

/** Frame to host: Keep, Discard or Undo the newest change of a discussion the viewer asked in; answered with `null`. */
export interface PeerSpecDecisionMessage {
  type: "peer-spec/decision";
  id: string;
  discussion: string;
  decision: "keep" | "discard" | "undo";
}

/**
 * Both ways: the frame asks to enter or leave full screen for the document at `path` (another
 * document's request is ignored); the host says what it decided, without `path`.
 */
export interface PeerSpecFullScreenMessage {
  type: "peer-spec/full-screen";
  on: boolean;
  path?: string;
}

/** Frame to host: undo the own change `change` of the document at `path`; answered with `null`. */
export interface PeerSpecUndoEditMessage {
  type: "peer-spec/undo-edit";
  id: string;
  path: string;
  change: number;
}

/** Host to frame: the program's result, or why there is none. */
export type PeerSpecResponseMessage =
  | { type: "peer-spec/response"; id: string; result: unknown }
  | { type: "peer-spec/response"; id: string; error: { message: string } };

/** What `edit` resolves with. */
export interface PeerSpecEditReceipt {
  /** The program changed the document and the change was written. */
  changed: boolean;
  /** The local history entry of the change, for `undoEdit`; `null` when nothing changed. */
  change: number | null;
  /** The summary shown in Version history when it changed; otherwise the program's, if any. */
  summary: string | null;
}

/** What the extension's program answers an edit's method (its `result`). */
export interface PeerSpecEditAnswer {
  /** The document's whole new text. */
  source: string;
  /** Whether `source` differs from the text the program was sent; nothing is written when false. */
  changed: boolean;
  /** A short summary for Version history (at most 200 characters are kept). */
  summary?: string;
}

/** A serializable private record uses JSON values only. All numbers must be finite. */
export type PeerSpecJson = null | boolean | number | string | PeerSpecJson[] | PeerSpecRecord;
export interface PeerSpecRecord {
  [key: string]: PeerSpecJson;
}

/** Only a handle from the current document and viewer can access this scope. */
export type PeerSpecPrivateStateMessage = {
  type: "peer-spec/private-state";
  id: string;
  scope: string;
} & (
  | { action: "read" }
  | { action: "readFile"; digest: string }
  | ({ action: "saveFile" } & PeerSpecResource)
  | { action: "autosave"; value: PeerSpecRecord }
  | { action: "save"; expected: string | null; value: PeerSpecRecord | null }
);

export interface PeerSpecImportMessage extends PeerSpecImport {
  type: "peer-spec/import";
  version: 1;
  session: string;
}

export interface PeerSpecImportPreviewMessage {
  type: "peer-spec/import-preview";
  session: string;
  result: PeerSpecImportPreview | null;
}

export interface PeerSpecImportCancelMessage {
  type: "peer-spec/import-cancel";
  session: string;
}

/** A cleared value can still have a version. Pass the returned version unchanged to save. */
export interface PeerSpecPrivateSnapshot {
  version: string | null;
  value: PeerSpecRecord | null;
  /** A failed autosave for this exact revision in this window. Reconcile before saving. */
  unsaved?: PeerSpecRecord;
}

/** The handle expires on navigation or revision change. Save refuses conflicting writes. */
export interface PeerSpecPrivateState {
  readonly scope: string;
  read(): Promise<PeerSpecPrivateSnapshot>;
  /** Returns a retained, digest-verified local file or null. No path access. */
  readFile(digest: string): Promise<Blob | null>;
  /** Retains 1 byte to 32 MiB under the quoted SHA-256 present in this document. */
  saveFile(digest: string, bytes: Blob): Promise<void>;
  /** After read(), queue a complete replacement. Pending snapshots coalesce.
   * Conflicts require another read. Never reuse a handle after navigation. */
  autosave(value: PeerSpecRecord): Promise<{version:string}>;
  save(expected: string | null, value: PeerSpecRecord | null): Promise<PeerSpecPrivateSnapshot>;
}

/** Import frames receive the chosen title and optional current document, never device paths. */
export interface PeerSpecImport {
  title: string;
  source: string | null;
  maxBytes: number;
  appearance: PeerSpecAppearance;
}

export interface PeerSpecResource {
  /** Lowercase SHA-256, quoted in the reviewed source document. */
  digest: string;
  bytes: Blob;
}

export interface PeerSpecImportPreview {
  /** Optional verified local copies. Not included in shared documents or replica data. */
  files?: readonly PeerSpecResource[];
  source: string;
  summary: string;
}

export interface PeerSpecViewerApi {
  /** Runs only in the project import dialog, never in a document reader. */
  onImport(callback: (input: PeerSpecImport) => void): void;
  /** Propose a result or withdraw it. The person reviews and confirms in PeerSpec. */
  prepareImport(result: PeerSpecImportPreview | null): void;
  /**
   * Registers a callback for every load message. A callback registered after a
   * load already arrived is called at once with the latest load.
   */
  onLoad(callback: (load: PeerSpecViewerLoad) => void): void;

  /**
   * Asks the extension's program to answer `method` with `params` about the
   * document shown. Resolves with the program's result; rejects with an `Error`
   * whose message says why there is none. At most 4 requests wait at once.
   */
  request<Result = unknown>(method: string, params?: unknown): Promise<Result>;

  /** Reveals an opaque artifact id (1–128 ASCII letters, digits, underscores or hyphens).
   * Needs `capabilities.revealArtifact`; never accepts a path. Rejects on unsupported hosts. */
  revealArtifact(id: string): Promise<void>;

  /**
   * Changes the document shown as the person's own change, at once and with no agent turn: the
   * extension's program answers `method` with `params` about the document (the rules and limits
   * of `request`) with a {@link PeerSpecEditAnswer}, and a changed `source` is written at the
   * shown revision and kept in Version history. A new load with the new revision follows. Needs
   * `capabilities.edit`; rejects with an `Error` that says why nothing was written (the document
   * changed, a malformed answer, the program's own error…).
   */
  edit(method: string, params?: unknown): Promise<PeerSpecEditReceipt>;

  /**
   * Undoes the own change `change` (from `edit`) of the document shown, as Undo in the app does.
   * Rejects with an `Error` that says why not, for example a change of another document, one
   * already undone, or a document changed since.
   */
  undoEdit(change: number): Promise<null>;

  /** Requests agent pointing when refine or compose is available. The host confirms the mode in a load. */
  setPointerMode(mode: PeerSpecPointerMode): void;

  /** Select an HTTPS URL in the current source. The host requires a separate confirmation. */
  openLink(selection: PeerSpecSelection): Promise<null>;

  /** Inserts a source passage into the open chat composer (needs `capabilities.reference`). */
  reference(selection: PeerSpecSelection): Promise<null>;

  /**
   * Opens an unsent agent draft anchored to the source passage (needs `capabilities.refine`).
   * Optional private `context` is retained with the draft and requires `refineContext`;
   * unsupported hosts reject instead of discarding the context. No message or turn is sent.
   */
  refine(selection: PeerSpecSelection, options?: { context?: PeerSpecAskContext }): Promise<null>;

  /**
   * Reviews a suggested draft in the host. A private agent question uses /ask. A peer draft
   * addresses the people in a shared specification. Neither action posts a message.
   * The visible message is limited to 16 KiB UTF-8. Images are up to ten JPEG or PNG Blobs,
   * at most 2 MiB each and 6 MiB combined. A cancellation or unavailable recipient rejects.
   */
  compose(selection: PeerSpecSelection, draft: {
    message: string;
    images?: readonly Blob[];
  } & ({ recipient: "agent"; context: PeerSpecAskContext } | { recipient: "peers"; context?: never })): Promise<null>;

  /**
   * Sends `text` about the source passage to the person's own agent in the background; no
   * composer or panel opens. `conversation` defaults to `"continue"`: the viewer's ongoing
   * discussion of the document (the newest open one it started), or a new one when there is
   * none. A new discussion applies the agent's changes directly. Needs `capabilities.ask`;
   * rejects with an `Error` that says why nothing was sent (no agent set up, the document
   * changed, a turn still cooking in that discussion…).
   * Optional `context` is retained as private untrusted agent input; its readable label alone
   * appears in chat. It requires `capabilities.askContext`, and is never silently discarded.
   */
  ask(
    selection: PeerSpecSelection,
    text: string,
    options?: { conversation?: PeerSpecConversation; context?: PeerSpecAskContext },
  ): Promise<PeerSpecAskReceipt>;

  /**
   * Registers a callback for each state change of a discussion the viewer asked in, and for its
   * closing (state `closed`) once it is no longer listed.
   */
  onAgent(callback: (ask: PeerSpecAgentAsk | PeerSpecClosedAsk) => void): void;

  /** Shows a discussion the viewer asked in, in the Discussions panel; others are ignored. */
  openDiscussion(discussion: string): void;

  /**
   * Keeps or discards a `ready` change, or undoes an `applied` or `kept` one, of a discussion the
   * viewer asked in. Rejects with an `Error` that says why not, for example when the person has
   * to review it in the discussion (a change of several files) or edited the file since.
   */
  decide(discussion: string, decision: "keep" | "discard" | "undo"): Promise<null>;

  /**
   * Asks the host to show the viewer full screen (`true`) or to leave it. The host decides and
   * calls `onFullScreen`. Does nothing without `capabilities.fullScreen`. Keys pressed in the
   * frame never reach the host, so the viewer calls this for F11 (Ctrl+Cmd+F on macOS) and for
   * Escape while in full screen.
   */
  setFullScreen(on: boolean): void;

  /** Registers a callback for each change of full screen. */
  onFullScreen(callback: (on: boolean) => void): void;

  /**
   * Keeps `state` (JSON, at most 256 KiB; larger is ignored) for the document shown until the app
   * quits; that document's later loads return it as `viewState`. Does nothing before the first load.
   */
  saveViewState(state: unknown): void;

  /**
   * Saves `preferences` (a plain JSON object, at most 16 KiB; larger is ignored) for this
   * extension, shared by all its documents and windows, kept across restarts and removed on
   * uninstall. Throws a `TypeError` unless it is a plain object.
   */
  savePreferences(preferences: PeerSpecViewerPreferences): void;
}

declare global {
  interface Window {
    PeerSpecViewer: PeerSpecViewerApi;
  }
  const PeerSpecViewer: PeerSpecViewerApi;
}

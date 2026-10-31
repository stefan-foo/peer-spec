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

/** What `onLoad` callbacks receive. */
export interface PeerSpecViewerLoad {
  document: PeerSpecViewerDocument;
  appearance: PeerSpecAppearance;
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
  viewState?: unknown;
  preferences?: PeerSpecViewerPreferences | null;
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

/** Host to frame: the program's result, or why there is none. */
export type PeerSpecResponseMessage =
  | { type: "peer-spec/response"; id: string; result: unknown }
  | { type: "peer-spec/response"; id: string; error: { message: string } };

export interface PeerSpecViewerApi {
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

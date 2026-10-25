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

/** What `onLoad` callbacks receive. */
export interface PeerSpecViewerLoad {
  document: PeerSpecViewerDocument;
  appearance: PeerSpecAppearance;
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
}

export interface PeerSpecViewerApi {
  /**
   * Registers a callback for every load message. A callback registered after a
   * load already arrived is called at once with the latest load.
   */
  onLoad(callback: (load: PeerSpecViewerLoad) => void): void;
}

declare global {
  interface Window {
    PeerSpecViewer: PeerSpecViewerApi;
  }
  const PeerSpecViewer: PeerSpecViewerApi;
}

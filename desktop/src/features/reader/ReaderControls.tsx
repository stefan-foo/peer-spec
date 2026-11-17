import { type ReactNode, createContext, useCallback, useContext, useMemo, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import type { DocumentKind, PluginViewer } from "../../generated/bindings";
import type { PointerMode } from "./commentTarget";
import { type DocumentKey, type ReaderMode, ReadingPositions, steppedZoom, zoomLimits } from "./readerState";

/** A Find next or Find previous request for an open find bar. */
/** Takes a find request ("open" for Ctrl+F) before the reader; returns whether it handled it. */
export type FindOverride = (request: "open" | FindStepRequest["direction"]) => boolean;

/**
 * Takes Zoom in, Zoom out and Actual size for a view with its own magnification (a canvas, whose
 * zoom is its stage's scale) instead of the reader's zoom.
 */
export type ZoomOverride = (request: "in" | "out" | "actual") => void;

export interface FindStepRequest {
  serial: number;
  direction: "next" | "previous";
}

/** The document the reader area shows, as the toolbar and the commands need to know it. */
export interface ReaderDocument {
  key: DocumentKey;
  kind: DocumentKind;
  /** The extension viewer that draws it in Read, from the inventory entry; `null` for none. */
  viewer: PluginViewer | null;
}

/** What the toolbar, the menu and the reader share about how the shown document is presented. */
export interface ReaderControls {
  /** The document the reader shows, or `null` when it shows none. */
  document: ReaderDocument | null;
  /** The presentation of the shown document. */
  mode: ReaderMode;
  /**
   * Whether the user can switch between Read and Source (only a document that has both: Markdown,
   * and a source file an extension's viewer draws in Read).
   */
  canSwitchMode: boolean;
  /** Sets the presentation of the shown document, or of a destination about to open. */
  setMode: (mode: ReaderMode, target?: DocumentKey) => void;
  /** Magnification of every document view of this window (1 is actual size). */
  zoom: number;
  /** Whether the shown document can be magnified. */
  canZoom: boolean;
  zoomIn: () => void;
  zoomOut: () => void;
  zoomActual: () => void;
  /** Whether the shown document can be searched (not an extension's viewer in Read). */
  canFind: boolean;
  /**
   * Lets the shown view take the zoom commands (SPEC-024 REQ-232.2: a canvas zooms its stage);
   * `null` gives them back to the reader. The view that set it removes it when it closes.
   */
  setZoomOverride: (handler: ZoomOverride | null) => void;
  /** Whether a view took the zoom commands, so the reader's zoom value does not apply. */
  zoomOverridden: boolean;
  /**
   * The find bar: `focusRequest` increases each time find is requested again, and `step` is the
   * latest Find next or Find previous (its `serial` increases with each).
   */
  find: { open: boolean; focusRequest: number; step: FindStepRequest | null };
  /** Opens the reader's find bar, or focuses it when it is open. */
  openFind: () => void;
  /**
   * Lets another view (a discussion transcript) take find, Find next and Find previous first:
   * `handler` returns whether it handled the request. Several views may register; the first that
   * handles it wins. Call the returned function to remove the handler.
   */
  addFindOverride: (handler: FindOverride) => () => void;
  closeFind: () => void;
  /** Where each document view was scrolled to, for this window's lifetime. */
  positions: ReadingPositions;
  /**
   * The pointer mode of the shown document (REQ-090): C, A or E point at a word, an element or a
   * selection to comment or ask there; `null` outside it. Markdown supports both modes; extension
   * viewers support agent pointing. Showing another document or its source leaves it.
   */
  pointerMode: PointerMode | null;
  /** Whether the shown document supports pointing in Read. */
  canPoint: boolean;
  /** Chat pointing needs rendered Markdown; extension viewers support agent drafts. */
  canPointChat: boolean;
  setPointerMode: (mode: PointerMode | null) => void;
  /**
   * A heading or a cited line another view asked the reader to show (a `#` reference chip or a file
   * citation in a message, SPEC-018 REQ-121.3): the reader of that document scrolls to it as to an
   * in-document link and then takes the request; `null` while there is none.
   */
  documentReveal: DocumentReveal | null;
  /** Asks the reader of `document` to scroll to the heading `anchor` once it shows that document. */
  revealHeading: (document: DocumentKey, anchor: string) => void;
  /** Asks the reader of `document` to scroll to a line the core verified, once it shows that revision. */
  revealCitedLine: (document: DocumentKey, line: CitedLine) => void;
  /** The reader took the request with `serial`; a newer request stays. */
  takeDocumentReveal: (serial: number) => void;
}

/** The source bytes `start..end` of one revision of a document, which the core resolved a citation to. */
export interface CitedLine {
  revision: string;
  start: number;
  end: number;
}

/** A heading (`anchor`) or a cited line (`line`) to show in a document; `serial` tells a repeated request from a taken one. */
export type DocumentReveal = { document: DocumentKey; serial: number } & (
  { anchor: string } | { line: CitedLine }
);

const ReaderControlsContext = createContext<ReaderControls | null>(null);

/**
 * How a kind of document can be presented: its available mode, and whether Read is one of two. A
 * source file drawn by an extension's viewer has both, like Markdown.
 */
function presentationOf(
  kind: DocumentKind | null,
  drawnByViewer: boolean,
): { fixed: ReaderMode | null; canZoom: boolean } {
  switch (kind) {
    // A design is rendered in its frame (Read) or shown as its source; the Read | Source control switches.
    case "Markdown":
    case "Design":
      return { fixed: null, canZoom: true };
    // A canvas is drawn by the canvas surface (Read) or shown as its source (SPEC-024 REQ-232).
    case "Canvas":
      return { fixed: null, canZoom: true };
    case "SourceText":
      return { fixed: drawnByViewer ? null : "source", canZoom: true };
    case "Image":
      return { fixed: "read", canZoom: true };
    case "Unsupported":
    case null:
      return { fixed: "read", canZoom: false };
  }
}

function modeKey(document: DocumentKey): string {
  return `${document.specificationId}\u0000${document.path}`;
}

/**
 * Owns the reader's presentation state for the window (T2.9): the mode of each document (kept in
 * memory per document, as in the native app), the magnification, the find bar, the reading
 * positions, the pointer mode and a heading another view asked it to show. It registers the zoom and find commands of the keymap, so the keyboard, the host menu
 * and the toolbar all reach it the same way.
 */
export function ReaderControlsProvider({
  document,
  children,
}: {
  document: ReaderDocument | null;
  children: ReactNode;
}) {
  const [modes, setModes] = useState<ReadonlyMap<string, ReaderMode>>(new Map());
  const [zoom, setZoom] = useState<number>(zoomLimits.actual);
  const [find, setFind] = useState<ReaderControls["find"]>({ open: false, focusRequest: 0, step: null });
  const [positions] = useState(() => new ReadingPositions());
  const [documentReveal, setDocumentReveal] = useState<DocumentReveal | null>(null);
  // Never reused, so a late take of an earlier request cannot remove a newer one.
  const documentRevealSerial = useRef(0);
  const revealHeading = useCallback((target: DocumentKey, anchor: string) => {
    documentRevealSerial.current += 1;
    setDocumentReveal({ document: target, anchor, serial: documentRevealSerial.current });
  }, []);
  const revealCitedLine = useCallback((target: DocumentKey, line: CitedLine) => {
    documentRevealSerial.current += 1;
    setDocumentReveal({ document: target, line, serial: documentRevealSerial.current });
  }, []);
  const takeDocumentReveal = useCallback((serial: number) => {
    setDocumentReveal((current) => (current?.serial === serial ? null : current));
  }, []);
  // The pointer mode with the document it was chosen in.
  const [pointer, setPointer] = useState<{ document: string; mode: PointerMode } | null>(null);

  const drawnByViewer = document !== null && document.viewer !== null;
  const presentation = presentationOf(document?.kind ?? null, drawnByViewer);
  const mode: ReaderMode =
    presentation.fixed ?? (document === null ? "read" : (modes.get(modeKey(document.key)) ?? "read"));
  const canSwitchMode = document !== null && presentation.fixed === null;
  // The viewer is a frame the person cannot magnify or search; its source can be.
  const viewerShown = drawnByViewer && mode === "read";

  const setMode = useCallback(
    (next: ReaderMode, target = document?.key) => {
      if (target === undefined) return;
      setModes((current) => new Map(current).set(modeKey(target), next));
    },
    [document],
  );
  const canPointChat = document?.kind === "Markdown" && mode === "read" && !viewerShown;
  const canPoint = canPointChat || viewerShown;
  const shownKey = document === null ? null : modeKey(document.key);
  const pointerMode = canPoint && pointer !== null && pointer.document === shownKey ? pointer.mode : null;
  const setPointerMode = useCallback(
    (next: PointerMode | null) => {
      setPointer(
        next === null || !canPoint || (next === "chat" && !canPointChat) || shownKey === null
          ? null
          : { document: shownKey, mode: next },
      );
    },
    [canPoint, canPointChat, shownKey],
  );
  // Another document, or this one's source, leaves the mode for good: coming back does not restore it.
  const pointerScope = canPoint ? shownKey : null;
  const [shownScope, setShownScope] = useState(pointerScope);
  if (shownScope !== pointerScope) {
    setShownScope(pointerScope);
    setPointer(null);
  }
  const zoomOverride = useRef<ZoomOverride | null>(null);
  const [zoomOverridden, setZoomOverridden] = useState(false);
  const setZoomOverride = useCallback((handler: ZoomOverride | null) => {
    zoomOverride.current = handler;
    setZoomOverridden(handler !== null);
  }, []);
  const canZoom = (presentation.canZoom && !viewerShown) || zoomOverridden;
  const zoomIn = useCallback(() => {
    if (zoomOverride.current !== null) zoomOverride.current("in");
    else if (canZoom) setZoom((current) => steppedZoom(current, 1));
  }, [canZoom]);
  const zoomOut = useCallback(() => {
    if (zoomOverride.current !== null) zoomOverride.current("out");
    else if (canZoom) setZoom((current) => steppedZoom(current, -1));
  }, [canZoom]);
  const zoomActual = useCallback(() => {
    if (zoomOverride.current !== null) zoomOverride.current("actual");
    else if (canZoom) setZoom(zoomLimits.actual);
  }, [canZoom]);
  // A document with text, rendered or as source, can be searched; an image or a file that cannot be
  // previewed has none, and neither has an extension's viewer in Read.
  const canFind =
    (document?.kind === "Markdown" ||
      document?.kind === "SourceText" ||
      document?.kind === "Design" ||
      document?.kind === "Canvas") &&
    !viewerShown;
  const findOverrides = useRef(new Set<FindOverride>());
  const addFindOverride = useCallback((handler: FindOverride) => {
    findOverrides.current.add(handler);
    return () => {
      findOverrides.current.delete(handler);
    };
  }, []);
  const overridden = useCallback(
    (request: Parameters<FindOverride>[0]) => [...findOverrides.current].some((handler) => handler(request)),
    [],
  );
  const openFind = useCallback(() => {
    if (overridden("open")) return;
    if (canFind) setFind((current) => ({ ...current, open: true, focusRequest: current.focusRequest + 1 }));
  }, [canFind, overridden]);
  const closeFind = useCallback(() => {
    setFind((current) => ({ ...current, open: false }));
  }, []);
  // Find next and previous (Ctrl+G, Ctrl+Shift+G): step an open find bar, or open it.
  const stepFind = useCallback(
    (direction: "next" | "previous") => {
      if (overridden(direction)) return;
      if (!canFind) return;
      setFind((current) =>
        current.open
          ? { ...current, step: { serial: (current.step?.serial ?? 0) + 1, direction } }
          : { ...current, open: true, focusRequest: current.focusRequest + 1 },
      );
    },
    [canFind, overridden],
  );
  const findNext = useCallback(() => {
    stepFind("next");
  }, [stepFind]);
  const findPrevious = useCallback(() => {
    stepFind("previous");
  }, [stepFind]);
  const readMode = useCallback(() => {
    if (canSwitchMode) setMode("read");
  }, [canSwitchMode, setMode]);
  const sourceMode = useCallback(() => {
    if (canSwitchMode) setMode("source");
  }, [canSwitchMode, setMode]);

  useAppCommand("zoom_in", zoomIn);
  useAppCommand("zoom_out", zoomOut);
  useAppCommand("zoom_actual", zoomActual);
  useAppCommand("find_in_document", openFind);
  useAppCommand("find_next", findNext);
  useAppCommand("find_previous", findPrevious);
  useAppCommand("read_mode", readMode);
  useAppCommand("source_mode", sourceMode);

  const value = useMemo<ReaderControls>(
    () => ({
      document,
      mode,
      canSwitchMode,
      setMode,
      zoom,
      canZoom,
      zoomIn,
      zoomOut,
      zoomActual,
      setZoomOverride,
      zoomOverridden,
      canFind,
      find,
      openFind,
      addFindOverride,
      closeFind,
      positions,
      pointerMode,
      canPoint,
      canPointChat,
      setPointerMode,
      documentReveal,
      revealHeading,
      revealCitedLine,
      takeDocumentReveal,
    }),
    [
      document,
      mode,
      canSwitchMode,
      setMode,
      zoom,
      canZoom,
      zoomIn,
      zoomOut,
      zoomActual,
      setZoomOverride,
      zoomOverridden,
      canFind,
      find,
      openFind,
      addFindOverride,
      closeFind,
      positions,
      pointerMode,
      canPoint,
      canPointChat,
      setPointerMode,
      documentReveal,
      revealHeading,
      revealCitedLine,
      takeDocumentReveal,
    ],
  );
  return <ReaderControlsContext.Provider value={value}>{children}</ReaderControlsContext.Provider>;
}

/** The reader's shared presentation state; use inside a {@link ReaderControlsProvider}. */
export function useReaderControls(): ReaderControls {
  const controls = useContext(ReaderControlsContext);
  if (controls === null) {
    throw new Error("useReaderControls needs a ReaderControlsProvider");
  }
  return controls;
}

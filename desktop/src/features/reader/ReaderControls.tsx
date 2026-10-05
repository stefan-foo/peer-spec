import { type ReactNode, createContext, useCallback, useContext, useMemo, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import type { DocumentKind } from "../../generated/bindings";
import { type DocumentKey, type ReaderMode, ReadingPositions, steppedZoom, zoomLimits } from "./readerState";

/** The document the reader area shows, as the toolbar and the commands need to know it. */
export interface ReaderDocument {
  key: DocumentKey;
  kind: DocumentKind;
}

/** What the toolbar, the menu and the reader share about how the shown document is presented. */
export interface ReaderControls {
  /** The document the reader shows, or `null` when it shows none. */
  document: ReaderDocument | null;
  /** The presentation of the shown document. */
  mode: ReaderMode;
  /** Whether the user can switch between Read and Source (only a document that has both). */
  canSwitchMode: boolean;
  setMode: (mode: ReaderMode) => void;
  /** Magnification of every document view of this window (1 is actual size). */
  zoom: number;
  /** Whether the shown document can be magnified. */
  canZoom: boolean;
  zoomIn: () => void;
  zoomOut: () => void;
  zoomActual: () => void;
  /** The find bar: `focusRequest` increases each time find is requested again. */
  find: { open: boolean; focusRequest: number };
  /** Opens the reader's find bar, or focuses it when it is open. */
  openFind: () => void;
  /**
   * Lets another view (a discussion transcript) take the find request first: `handler` returns
   * whether it handled it. Several views may register; the first that handles it wins. Call the
   * returned function to remove the handler.
   */
  addFindOverride: (handler: () => boolean) => () => void;
  closeFind: () => void;
  /** Where each document view was scrolled to, for this window's lifetime. */
  positions: ReadingPositions;
}

const ReaderControlsContext = createContext<ReaderControls | null>(null);

/** How a kind of document can be presented: its available mode, and whether Read is one of two. */
function presentationOf(kind: DocumentKind | null): { fixed: ReaderMode | null; canZoom: boolean } {
  switch (kind) {
    case "Markdown":
      return { fixed: null, canZoom: true };
    case "SourceText":
      return { fixed: "source", canZoom: true };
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
 * memory per document, as in the native app), the magnification, the find bar and the reading
 * positions. It registers the zoom and find commands of the keymap, so the keyboard, the host menu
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
  const [find, setFind] = useState({ open: false, focusRequest: 0 });
  const [positions] = useState(() => new ReadingPositions());

  const presentation = presentationOf(document?.kind ?? null);
  const mode: ReaderMode =
    presentation.fixed ?? (document === null ? "read" : (modes.get(modeKey(document.key)) ?? "read"));
  const canSwitchMode = document !== null && presentation.fixed === null;

  const setMode = useCallback(
    (next: ReaderMode) => {
      if (document === null) return;
      setModes((current) => new Map(current).set(modeKey(document.key), next));
    },
    [document],
  );
  const canZoom = presentation.canZoom;
  const zoomIn = useCallback(() => {
    if (canZoom) setZoom((current) => steppedZoom(current, 1));
  }, [canZoom]);
  const zoomOut = useCallback(() => {
    if (canZoom) setZoom((current) => steppedZoom(current, -1));
  }, [canZoom]);
  const zoomActual = useCallback(() => {
    if (canZoom) setZoom(zoomLimits.actual);
  }, [canZoom]);
  // A document with text, rendered or as source, can be searched; an image or a file that cannot be
  // previewed has none.
  const canFind = document?.kind === "Markdown" || document?.kind === "SourceText";
  const findOverrides = useRef(new Set<() => boolean>());
  const addFindOverride = useCallback((handler: () => boolean) => {
    findOverrides.current.add(handler);
    return () => {
      findOverrides.current.delete(handler);
    };
  }, []);
  const openFind = useCallback(() => {
    if ([...findOverrides.current].some((handler) => handler())) return;
    if (canFind) setFind((current) => ({ open: true, focusRequest: current.focusRequest + 1 }));
  }, [canFind]);
  const closeFind = useCallback(() => {
    setFind((current) => ({ ...current, open: false }));
  }, []);

  useAppCommand("zoom_in", zoomIn);
  useAppCommand("zoom_out", zoomOut);
  useAppCommand("zoom_actual", zoomActual);
  useAppCommand("find_in_document", openFind);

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
      find,
      openFind,
      addFindOverride,
      closeFind,
      positions,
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
      find,
      openFind,
      addFindOverride,
      closeFind,
      positions,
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

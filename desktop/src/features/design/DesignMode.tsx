import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import { openDesignInBrowser } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { useSharing } from "../collaboration/useSharing";
import { useReaderControls } from "../reader/ReaderControls";
import { type DesignSize, declaredWidthSize, fitWidth } from "./designSizes";

/** What the document bar, the shell and the reader share about the shown design (SPEC-024 REQ-174, REQ-175). */
export interface DesignMode {
  /** The shown document is a design in Read: the button offers Design (or Done). */
  available: boolean;
  /** Design mode is on for the shown design: the design bar shows. */
  designMode: boolean;
  /** Full screen is on: the navigator, document bar and Discussions panel are hidden. */
  fullScreen: boolean;
  enter: () => void;
  /** Leaves design mode, and full screen with it. */
  done: () => void;
  setFullScreen: (on: boolean) => void;
  /**
   * The size of the shown design (REQ-175.2): the one chosen for it while the app runs, in view
   * only too; else the width its viewport meta declares; else the size last used in its
   * specification; else Fit width.
   */
  size: DesignSize;
  setSize: (size: DesignSize) => void;
  /**
   * The shown design has a Version history: it is a design in Read and this device is not a guest of
   * its specification (D60); Version history… is in the Design menu only then.
   */
  historyAvailable: boolean;
  /** The Version history panel is open for the shown design. */
  historyOpen: boolean;
  /** Opens the panel, or closes it when it is open (Version history… and Ctrl+Shift+H). */
  toggleHistory: () => void;
  closeHistory: () => void;
  /** Opens the shown design's saved file in the default web browser (the Design menu). */
  openInBrowser: () => void;
  /** Why the last Open in browser failed, or `null`; the design surface shows it. */
  openInBrowserFailure: string | null;
  dismissOpenInBrowserFailure: () => void;
  /** Records the viewport width a design declares (`null` when it declares none), as its view registers. */
  declareViewportWidth: (specificationId: string, path: string, width: number | null) => void;
}

const DesignModeContext = createContext<DesignMode | null>(null);

function keyOf(document: { specificationId: string; path: string }): string {
  return `${document.specificationId}\u0000${document.path}`;
}

/**
 * Owns the design state of the window: which design is in design mode, full screen, and each
 * design's size. Design mode and full screen belong to one design in Read; showing another
 * document, or the design's source, leaves them (as pointer mode does). Registers the full screen
 * command of the keymap (F11, Ctrl+Cmd+F on macOS). Sizes are interface state like the reader's
 * view state: they last while the app runs.
 */
export function DesignModeProvider({ children }: { children: ReactNode }) {
  const { document, mode, setMode } = useReaderControls();
  const shown = document?.kind === "Design" && mode === "read" ? keyOf(document.key) : null;
  const [active, setActive] = useState<{ key: string; fullScreen: boolean } | null>(null);
  const [sizes, setSizes] = useState<ReadonlyMap<string, DesignSize>>(new Map());
  const [lastSizes, setLastSizes] = useState<ReadonlyMap<string, DesignSize>>(new Map());
  const [declaredWidths, setDeclaredWidths] = useState<ReadonlyMap<string, number>>(new Map());

  const [historyFor, setHistoryFor] = useState<string | null>(null);

  // Another document, or this one's source, ends design mode for good: coming back does not restore it.
  const [shownScope, setShownScope] = useState(shown);
  if (shownScope !== shown) {
    setShownScope(shown);
    setActive(null);
    setHistoryFor(null);
  }

  const designMode = shown !== null && active?.key === shown;
  const fullScreen = designMode && active.fullScreen;

  const enter = useCallback(() => {
    if (document?.kind !== "Design") return;
    setMode("read");
    setActive({ key: keyOf(document.key), fullScreen: false });
  }, [document, setMode]);
  const done = useCallback(() => {
    setActive(null);
  }, []);
  const setFullScreen = useCallback(
    (on: boolean) => {
      setActive((current) => (current !== null && current.key === shown ? { ...current, fullScreen: on } : current));
    },
    [shown],
  );
  const toggleFullScreen = useCallback(() => {
    setFullScreen(!fullScreen);
  }, [setFullScreen, fullScreen]);
  useAppCommand("toggle_design_full_screen", toggleFullScreen, designMode);

  // A guest has no Version history, Undo or Restore (D60, REQ-240.6); it is not offered until the sharing is known.
  const sharing = useSharing(document?.key.specificationId ?? null).sharing;
  const historyAvailable = shown !== null && sharing !== null && sharing.replica === null;
  const historyOpen = historyAvailable && historyFor === shown;
  const toggleHistory = useCallback(() => {
    setHistoryFor((current) => (current === shown ? null : shown));
  }, [shown]);
  const closeHistory = useCallback(() => {
    setHistoryFor(null);
  }, []);
  useAppCommand("version_history", toggleHistory, historyAvailable);

  const [openInBrowserFailure, setOpenInBrowserFailure] = useState<string | null>(null);
  const openInBrowser = useCallback(() => {
    if (document?.kind !== "Design") return;
    setOpenInBrowserFailure(null);
    openDesignInBrowser(document.key.specificationId, document.key.path).catch((error: unknown) => {
      setOpenInBrowserFailure(describeFailure(error));
    });
  }, [document]);
  const dismissOpenInBrowserFailure = useCallback(() => {
    setOpenInBrowserFailure(null);
  }, []);

  const specificationId = document?.key.specificationId;
  const declaredWidth = shown === null ? undefined : declaredWidths.get(shown);
  const declaredSize = declaredWidth === undefined ? null : declaredWidthSize(declaredWidth);
  const chosenSize = shown === null ? undefined : sizes.get(shown);
  const lastSize = specificationId === undefined ? undefined : lastSizes.get(specificationId);
  const size = chosenSize ?? declaredSize ?? lastSize ?? fitWidth;
  const setSize = useCallback(
    (next: DesignSize) => {
      if (shown === null || specificationId === undefined) return;
      setSizes((current) => new Map(current).set(shown, next));
      setLastSizes((current) => new Map(current).set(specificationId, next));
    },
    [shown, specificationId],
  );
  const declareViewportWidth = useCallback((specification: string, path: string, width: number | null) => {
    const key = keyOf({ specificationId: specification, path });
    setDeclaredWidths((current) => {
      if (current.get(key) === (width ?? undefined)) return current;
      const next = new Map(current);
      if (width === null) next.delete(key);
      else next.set(key, width);
      return next;
    });
  }, []);

  const value = useMemo<DesignMode>(
    () => ({
      available: shown !== null,
      designMode,
      fullScreen,
      enter,
      done,
      setFullScreen,
      size,
      setSize,
      historyAvailable,
      historyOpen,
      toggleHistory,
      closeHistory,
      openInBrowser,
      openInBrowserFailure,
      dismissOpenInBrowserFailure,
      declareViewportWidth,
    }),
    [
      shown,
      designMode,
      fullScreen,
      enter,
      done,
      setFullScreen,
      size,
      setSize,
      historyAvailable,
      historyOpen,
      toggleHistory,
      closeHistory,
      openInBrowser,
      openInBrowserFailure,
      dismissOpenInBrowserFailure,
      declareViewportWidth,
    ],
  );
  return <DesignModeContext.Provider value={value}>{children}</DesignModeContext.Provider>;
}

/** The shown design's state; use inside a {@link DesignModeProvider}. */
export function useDesignMode(): DesignMode {
  const value = useContext(DesignModeContext);
  if (value === null) {
    throw new Error("useDesignMode needs a DesignModeProvider");
  }
  return value;
}

import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import { useReaderControls } from "../reader/ReaderControls";
import { type DesignSize, fitWidth } from "./designSizes";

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
  /** The size of the shown design: kept per design while the app runs, in view only too. */
  size: DesignSize;
  setSize: (size: DesignSize) => void;
}

const DesignModeContext = createContext<DesignMode | null>(null);

function keyOf(document: { specificationId: string; path: string }): string {
  return `${document.specificationId}\u0000${document.path}`;
}

/**
 * Owns the design state of the window: which design is in design mode, full screen, and each
 * design's size. Design mode and full screen belong to one design in Read; showing another
 * document, or the design's source, leaves them (as pointer mode does). Registers the full screen
 * command of the keymap (F11, Ctrl+Cmd+F on macOS).
 */
export function DesignModeProvider({ children }: { children: ReactNode }) {
  const { document, mode, setMode } = useReaderControls();
  const shown = document?.kind === "Design" && mode === "read" ? keyOf(document.key) : null;
  const [active, setActive] = useState<{ key: string; fullScreen: boolean } | null>(null);
  const [sizes, setSizes] = useState<ReadonlyMap<string, DesignSize>>(new Map());

  // Another document, or this one's source, ends design mode for good: coming back does not restore it.
  const [shownScope, setShownScope] = useState(shown);
  if (shownScope !== shown) {
    setShownScope(shown);
    setActive(null);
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

  const size = (shown === null ? undefined : sizes.get(shown)) ?? fitWidth;
  const setSize = useCallback(
    (next: DesignSize) => {
      if (shown !== null) setSizes((current) => new Map(current).set(shown, next));
    },
    [shown],
  );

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
    }),
    [shown, designMode, fullScreen, enter, done, setFullScreen, size, setSize],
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

import { type ReactNode, createContext, useCallback, useContext, useMemo, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import { useReaderControls } from "./ReaderControls";

/** Full screen of the shown extension viewer: the window shows only its frame. */
export interface ViewerFullScreen {
  /** The shown document is drawn by an extension viewer in Read, so it can fill the window. */
  available: boolean;
  /** The viewer fills the window: the navigator, the document bar and the docked panel are hidden. */
  fullScreen: boolean;
  setFullScreen: (on: boolean) => void;
}

const ViewerFullScreenContext = createContext<ViewerFullScreen | null>(null);

/**
 * Owns full screen of extension viewers, as `DesignModeProvider` owns it for designs: it
 * belongs to one document drawn by a viewer in Read, and showing another document or its source
 * ends it for good (coming back does not restore it). Registers the full screen command (F11 on
 * Windows and Linux, Ctrl+Cmd+F on macOS) while a viewer is shown. The viewer frame asks for it
 * too (`peer-spec/full-screen`); the frame is told the state, never decides it.
 */
export function ViewerFullScreenProvider({ children }: { children: ReactNode }) {
  const { document, mode } = useReaderControls();
  const shown =
    document !== null && document.viewer !== null && mode === "read"
      ? `${document.key.specificationId}\u0000${document.key.path}`
      : null;
  const [active, setActive] = useState<string | null>(null);
  const [shownScope, setShownScope] = useState(shown);
  if (shownScope !== shown) {
    setShownScope(shown);
    setActive(null);
  }
  const fullScreen = shown !== null && active === shown;
  const setFullScreen = useCallback(
    (on: boolean) => {
      setActive(on ? shown : null);
    },
    [shown],
  );
  const toggle = useCallback(() => {
    setFullScreen(!fullScreen);
  }, [setFullScreen, fullScreen]);
  useAppCommand("toggle_design_full_screen", toggle, shown !== null);
  const value = useMemo(
    () => ({ available: shown !== null, fullScreen, setFullScreen }),
    [shown, fullScreen, setFullScreen],
  );
  return <ViewerFullScreenContext.Provider value={value}>{children}</ViewerFullScreenContext.Provider>;
}

/** The shown viewer's full screen; use inside a {@link ViewerFullScreenProvider}. */
export function useViewerFullScreen(): ViewerFullScreen {
  const value = useContext(ViewerFullScreenContext);
  if (value === null) {
    throw new Error("useViewerFullScreen needs a ViewerFullScreenProvider");
  }
  return value;
}

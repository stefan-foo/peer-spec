import { useEffect, useState } from "react";

import { closeWindow, isWindowMaximized, minimizeWindow, toggleMaximizeWindow } from "../ipc/window";

/**
 * The Windows caption buttons at the end of the title bar, drawn because the window has no system
 * title bar (D36): minimize, maximize or restore, and close, 46 px wide and the full bar height,
 * with the system's own Segoe Fluent Icons glyphs and the red close hover of Windows 11. As in the
 * system title bar they are not tab stops; the keyboard uses the system shortcuts (Alt+F4,
 * Windows+Up and Down).
 */
export function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    let current = true;
    const update = () => {
      void isWindowMaximized().then((value) => {
        if (current) {
          setMaximized(value);
        }
      });
    };
    update();
    // Maximizing, restoring and snapping all resize the page.
    window.addEventListener("resize", update);
    return () => {
      current = false;
      window.removeEventListener("resize", update);
    };
  }, []);

  return (
    <div className="window-controls" role="group" aria-label="Window">
      <button
        type="button"
        className="window-control"
        tabIndex={-1}
        aria-label="Minimize"
        title="Minimize"
        onClick={() => void minimizeWindow()}
      >
        {""}
      </button>
      <button
        type="button"
        className="window-control"
        tabIndex={-1}
        aria-label={maximized ? "Restore" : "Maximize"}
        title={maximized ? "Restore down" : "Maximize"}
        onClick={() => void toggleMaximizeWindow()}
      >
        {maximized ? "" : ""}
      </button>
      <button
        type="button"
        className="window-control window-control-close"
        tabIndex={-1}
        aria-label="Close"
        title="Close"
        onClick={() => void closeWindow()}
      >
        {""}
      </button>
    </div>
  );
}

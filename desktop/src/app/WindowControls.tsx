import { useEffect, useState } from "react";

import { Tooltip } from "../components";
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
      <Tooltip label="Minimize">
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="window-control"
            tabIndex={-1}
            aria-label="Minimize"
            aria-describedby={describedBy}
            onClick={() => void minimizeWindow()}
          >
            {""}
          </button>
        )}
      </Tooltip>
      <Tooltip label={maximized ? "Restore down" : "Maximize"}>
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="window-control"
            tabIndex={-1}
            aria-label={maximized ? "Restore" : "Maximize"}
            aria-describedby={describedBy}
            onClick={() => void toggleMaximizeWindow()}
          >
            {maximized ? "" : ""}
          </button>
        )}
      </Tooltip>
      <Tooltip label="Close">
        {({ ref, describedBy }) => (
          <button
            ref={ref}
            type="button"
            className="window-control window-control-close"
            tabIndex={-1}
            aria-label="Close"
            aria-describedby={describedBy}
            onClick={() => void closeWindow()}
          >
            {""}
          </button>
        )}
      </Tooltip>
    </div>
  );
}

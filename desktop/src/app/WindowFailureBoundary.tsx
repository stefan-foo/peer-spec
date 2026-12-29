import { Component, type ReactNode } from "react";

import { Button, Icon } from "../components";
import { currentPlatform } from "../theme/platform";
import { QuitDialogs } from "./QuitFlowDialogs";
import { dragRegion } from "./TitleBar";
import { WindowControls } from "./WindowControls";
import { useAppCommandSources } from "./appCommands";
import { windowChromeFor } from "./windowChrome";

import "./TitleBar.css";
import "./startup.css";

interface WindowFailureBoundaryProps {
  /** The main window, whose Quit must keep working; a detached discussion window only closes. */
  main: boolean;
  children: ReactNode;
}

/** Shows what failed and a way to reload when the interface cannot be drawn, instead of an empty window. */
export class WindowFailureBoundary extends Component<WindowFailureBoundaryProps, { failure: string | null }> {
  override state: { failure: string | null } = { failure: null };

  static getDerivedStateFromError(error: unknown) {
    return { failure: error instanceof Error ? error.message : String(error) };
  }

  override render() {
    const { failure } = this.state;
    if (failure === null) return this.props.children;
    return <WindowFailureScreen main={this.props.main} failure={failure} />;
  }
}

function WindowFailureScreen({ main, failure }: { main: boolean; failure: string }) {
  const chrome = main ? windowChromeFor(currentPlatform) : "system";
  return (
    <div className="startup" data-chrome={chrome}>
      <header className="titlebar titlebar-startup" {...dragRegion(chrome)}>
        <span className="toolbar-app-name">PeerSpec</span>
        <div className="toolbar-flexible-space" />
        {chrome === "custom" && <WindowControls />}
      </header>
      <main className="startup-body">
        <section className="startup-card" role="alert" aria-labelledby="window-failure-title">
          <span className="startup-icon">
            <Icon name="warning" size={40} />
          </span>
          <h1 id="window-failure-title" className="startup-title">
            This window could not be shown
          </h1>
          <p className="startup-explanation">Sessions keep running and saved work is not affected.</p>
          <pre className="startup-detail">{failure}</pre>
          <div className="startup-actions">
            <Button
              variant="prominent"
              onClick={() => {
                window.location.reload();
              }}
            >
              Reload
            </Button>
          </div>
        </section>
      </main>
      {main && <FailedWindowQuit />}
    </div>
  );
}

/** Quit still asks before it interrupts work. The composers are gone, so no open draft is left to save. */
function FailedWindowQuit() {
  useAppCommandSources();
  return <QuitDialogs prepareDrafts={noDrafts} />;
}

const noDrafts = () => Promise.resolve(true);

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "../theme/tokens.css";
import "./shell.css";
import "../theme/inputModality.css";

import { DiscussionWindow } from "../features/discussions/DiscussionWindow";
import { installInputModality } from "../theme/inputModality";
import { applyPlatform } from "../theme/platform";
import { App } from "./App";
import { StartupGate } from "./StartupGate";
import { WindowFailureBoundary } from "./WindowFailureBoundary";
import { windowRouteFrom } from "./windowRoute";

// The per-OS conventions (font, focus ring) apply before the first render.
applyPlatform(document.documentElement, navigator.userAgent);
// Focus rings follow whether the pointer or the keyboard was used last.
installInputModality(document.documentElement, window);

const container = document.getElementById("root");
if (container === null) {
  throw new Error("index.html has no #root element");
}
// The host opens the main window and each detached discussion window on this one page; the
// address says which this is.
const route = windowRouteFrom(window.location.search);
createRoot(container).render(
  <StrictMode>
    <WindowFailureBoundary main={route.kind !== "discussion"}>
      {route.kind === "discussion" ? (
        <DiscussionWindow conversationId={route.conversationId} />
      ) : (
        <StartupGate>{(appearance) => <App appearance={appearance} />}</StartupGate>
      )}
    </WindowFailureBoundary>
  </StrictMode>,
);

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "../theme/tokens.css";
import "./shell.css";

import { applyPlatform } from "../theme/platform";
import { App } from "./App";
import { StartupGate } from "./StartupGate";

// The per-OS conventions (font, focus ring) apply before the first render.
applyPlatform(document.documentElement, navigator.userAgent);

const container = document.getElementById("root");
if (container === null) {
  throw new Error("index.html has no #root element");
}
createRoot(container).render(
  <StrictMode>
    <StartupGate>
      <App />
    </StartupGate>
  </StrictMode>,
);

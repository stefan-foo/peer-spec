import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { applyPlatform } from "../theme/platform";
import "../theme/tokens.css";

import { Gallery } from "./Gallery";

applyPlatform(document.documentElement, navigator.userAgent);

const root = document.getElementById("root");
if (root === null) throw new Error("gallery.html has no #root element.");
createRoot(root).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);

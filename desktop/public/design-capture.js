// The capture page of the look-again pass (SPEC-024 design §10, §11). The host shows one design
// view at a time in a sandboxed frame like the design frame (`sandbox="allow-scripts"`, or no
// scripts at all in a project not marked trusted), filling the page, whose size the host emulates
// as the request's size. `show` resolves once the design can be captured: with the probe's
// `ready` envelope after its fonts loaded (the host has the core check it), with `loaded` when the
// view runs no scripts, or with `timedOut`. It resolves after two more frames, so what it reports
// is painted. The page holds no state but the current frame and calls no command.
"use strict";

(() => {
  let frame = null;

  /** Calls `next` once the frame after the next one was painted. */
  function afterPaint(next) {
    window.requestAnimationFrame(() => window.requestAnimationFrame(next));
  }

  function show(url, scripts, timeoutMilliseconds) {
    return new Promise((resolve) => {
      clear();
      const shown = document.createElement("iframe");
      shown.setAttribute("sandbox", scripts ? "allow-scripts" : "");
      shown.setAttribute("referrerpolicy", "no-referrer");
      shown.setAttribute("title", "Design");
      Object.assign(shown.style, {
        position: "fixed",
        inset: "0",
        width: "100vw",
        height: "100vh",
        border: "0",
        background: "white",
      });
      let settled = false;
      const finish = (outcome) => {
        if (settled) return;
        settled = true;
        window.removeEventListener("message", onMessage);
        window.clearTimeout(timer);
        afterPaint(() => resolve(outcome));
      };
      // Only the shown frame's report counts; the host checks the envelope with the core.
      const onMessage = (event) => {
        if (event.source !== shown.contentWindow) return;
        const data = event.data;
        if (data !== null && typeof data === "object" && data.kind === "message" && data.name === "ready") {
          if (data.payload !== null && typeof data.payload === "object" && data.payload.fontsReady === true) {
            finish({ ready: data });
          }
        }
      };
      window.addEventListener("message", onMessage);
      if (!scripts) shown.addEventListener("load", () => finish({ loaded: true }), { once: true });
      const timer = window.setTimeout(() => finish({ timedOut: true }), timeoutMilliseconds);
      shown.src = url;
      document.body.append(shown);
      frame = shown;
    });
  }

  function clear() {
    if (frame !== null) frame.remove();
    frame = null;
  }

  document.documentElement.style.margin = "0";
  window.addEventListener("DOMContentLoaded", () => {
    document.body.style.margin = "0";
  });
  window.peerSpecDesignCapture = Object.freeze({ show, clear });
})();

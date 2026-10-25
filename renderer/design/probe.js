(function (protocol) {
  // The design probe (SPEC-024 design §6). The desktop host serves this function expression,
  // called with the design protocol (`renderer/design/protocol.json`), as the first script of a
  // design's served copy, so it runs before the design's own scripts and keeps what it needs in
  // this closure as it was at start. It is served only to views whose project is trusted (D24).
  //
  // It reports view state only: `ready` (the document's size and whether its fonts loaded),
  // `blocked` (loads the frame's policy refused), `key` (Esc, F6, F11 and Ctrl/Cmd shortcuts the
  // frame does not keep) and `link` (a link it kept from navigating the frame). The design's own
  // scripts can post the same messages, so the host validates every one in the core
  // (`check_design_message`) and never acts on anything but view state.
  "use strict";

  const host = window.parent;
  // An opaque-origin frame must name the window it posts to; its only parent is the application window.
  const hostOrigin = window.location.ancestorOrigins ? window.location.ancestorOrigins[0] : undefined;
  if (host === window || typeof hostOrigin !== "string" || hostOrigin === "null") return;
  const postToHost = host.postMessage.bind(host);
  const listen = EventTarget.prototype.addEventListener;
  const then = Promise.prototype.then;
  const microtask = window.queueMicrotask.bind(window);
  const encoder = new TextEncoder();

  const versionKey = protocol.frame.versionKey;
  const version = protocol.protocolVersion;
  const limits = protocol.limits;
  const viewID = window.location.pathname.split("/")[1] || "";
  const here = new URL(window.location.href);

  function send(name, payload) {
    postToHost({ [versionKey]: version, kind: "message", name, payload }, hostOrigin);
  }

  /** `text` cut to at most `limit` UTF-8 bytes. */
  function bounded(text, limit) {
    let value = String(text);
    while (encoder.encode(value).length > limit) {
      value = value.slice(0, Math.floor(Math.min(value.length - 1, limit) * 0.9));
    }
    return value;
  }

  function size(value) {
    return Math.min(Math.max(Number(value) || 0, 0), limits.maximumGeometryMagnitude);
  }

  // Ready: once the document loaded, and again when its fonts finish.
  function reportReady() {
    const root = document.documentElement;
    const body = document.body;
    const fontsReady = !document.fonts || document.fonts.status === "loaded";
    send("ready", {
      viewID,
      width: size(Math.max(root ? root.scrollWidth : 0, body ? body.scrollWidth : 0)),
      height: size(Math.max(root ? root.scrollHeight : 0, body ? body.scrollHeight : 0)),
      fontsReady,
    });
    return fontsReady;
  }
  listen.call(window, "load", () => {
    if (!reportReady()) then.call(document.fonts.ready, reportReady);
  }, { once: true });

  // Blocked: policy violations, sent together once the current task ends.
  const blockedKinds = new Map([
    ["script", "script"], ["style", "style"], ["font", "font"], ["img", "image"], ["media", "media"],
    ["connect", "connection"], ["frame", "frame"], ["child", "frame"], ["form", "form"], ["worker", "worker"],
  ]);
  function blockedKind(directive) {
    const name = directive === "form-action" ? "form" : directive.split("-")[0];
    return blockedKinds.get(name) || "other";
  }
  let pending = [];
  function flushBlocked() {
    const entries = pending;
    pending = [];
    if (entries.length > 0) send("blocked", { entries });
  }
  listen.call(window, "securitypolicyviolation", event => {
    if (pending.length >= limits.maximumBlockedEntries) return;
    const directive = String(event.effectiveDirective || event.violatedDirective || "");
    pending.push({
      kind: blockedKind(directive),
      url: bounded(event.blockedURI || "", limits.maximumUrlBytes),
      directive: bounded(directive, limits.maximumDirectiveBytes),
    });
    if (pending.length === 1) microtask(flushBlocked);
  }, true);

  // Keys: Esc, F6 and F11, and Ctrl or Cmd shortcuts except the editing keys the frame keeps
  // (select all, copy, paste, cut, undo, redo), as the renderer's frame forwards them. Tool keys
  // come with the tools (SPEC-024 T2.4).
  const frameEditingKeys = new Set(["a", "c", "v", "x", "y", "z"]);
  function forwarded(event) {
    const primary = event.ctrlKey || event.metaKey;
    switch (event.key) {
      case "Escape":
      case "F11":
        return !primary && !event.altKey && !event.shiftKey;
      case "F6":
        return !primary && !event.altKey;
      default:
        return primary && !event.getModifierState("AltGraph") && event.key.length === 1
          && (event.shiftKey || event.altKey || !frameEditingKeys.has(event.key.toLowerCase()));
    }
  }
  listen.call(window, "keydown", event => {
    if (event.isComposing || event.defaultPrevented || !forwarded(event)) return;
    send("key", {
      key: bounded(event.key, limits.maximumKeyBytes),
      code: bounded(event.code, limits.maximumKeyBytes),
      shift: event.shiftKey,
      alt: event.altKey,
      control: event.ctrlKey,
      meta: event.metaKey,
    });
    // The design's own Esc (closing its dialog) keeps working; the app decides what Esc does.
    if (event.key !== "Escape") event.preventDefault();
  }, true);

  // Links: a fragment of this design scrolls as in a browser; any other link the design does not
  // handle itself is kept from navigating the frame and reported (REQ-173.6).
  function linkTarget(anchor) {
    const href = typeof anchor.href === "string" ? anchor.href
      : anchor.getAttribute("href") || anchor.getAttribute("xlink:href");
    if (!href) return null;
    try {
      return new URL(href, document.baseURI);
    } catch {
      return null;
    }
  }
  listen.call(window, "click", event => {
    if (event.defaultPrevented || event.button !== 0 || !(event.target instanceof Element)) return;
    const anchor = event.target.closest("a[href], area[href]");
    const url = anchor ? linkTarget(anchor) : null;
    if (url === null) return;
    const sameDocument = url.origin === here.origin && url.pathname === here.pathname && url.search === here.search;
    if (sameDocument && url.hash !== "") return;
    event.preventDefault();
    if (url.origin === here.origin) {
      send("link", { kind: "design", url: bounded(url.pathname + url.hash, limits.maximumUrlBytes) });
    } else {
      send("link", { kind: "other", url: bounded(url.href, limits.maximumUrlBytes) });
    }
  });
})

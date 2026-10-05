"use strict";

// Tauri host shim (SPEC-008 design §7.3). The Tauri desktop app serves the renderer from its renderer
// protocol into an opaque-origin iframe (sandbox="allow-scripts") whose CSP header allows packaged scripts
// only. host-definitions.js, which the app generates, runs first and defines window.peerSpecProtocol (the
// content of protocol.json) and window.peerSpecTauriOrigins. Like hosts/webkit.js, this file supplies
// window.peerSpecHost for the shared renderer. The host window cannot call renderer functions directly, so
// everything crosses the frame boundary as protocol.json "frame" envelopes through postMessage:
//   post(name, payload)      sends a "message" envelope to the parent window;
//   a "call" envelope        from the parent runs the renderer function protocol.hostMessages names and is
//                            answered with a "result" envelope of the same id;
//   a blocked load or script (securitypolicyviolation) is reported as a "violation" envelope (SCN-236);
//   "ready"                  once the scripts have loaded, naming every Tauri bridge global this frame can
//                            see, which must be none (SPEC-008 D37).
// The host validates every envelope (source window, generation, schema and limits) and reports rejections.
//
// The shim also implements the host messages the native macOS app does not need (its web view follows the
// system and magnifies itself): peerSpecSetPresentation, peerSpecSetMagnification, peerSpecFindInDocument and
// peerSpecClearFind. It posts "openDocumentLink" when a document link is followed and "scrollPosition" while
// the document scrolls. Nothing here changes the shared renderer's scripts.
(function () {
  const protocol = window.peerSpecProtocol;
  const origins = window.peerSpecTauriOrigins;
  if (!protocol || !protocol.frame || !protocol.hostMessages || !origins || typeof origins.asset !== "string") {
    console.error("Peer Spec Tauri host: host-definitions.js did not define the renderer protocol and origins.");
    return;
  }
  if (window.peerSpecHost) {
    console.error("Peer Spec Tauri host: window.peerSpecHost is already defined.");
    return;
  }

  const versionKey = protocol.frame.versionKey;
  const maximumDiagnosticCharacters = protocol.limits.maximumDiagnosticCharacters;
  // An opaque-origin frame must name the window it posts to; its only parent is the application window.
  const parentOrigin = window.location.ancestorOrigins ? window.location.ancestorOrigins[0] : undefined;
  // Globals through which Tauri's JavaScript bridge would be reachable. CEF also installs window.ipc in
  // every frame; without the bridge's invoke key and the Isolation key its messages are refused (D37).
  const bridgeGlobals = ["__TAURI__", "__TAURI_INTERNALS__", "__TAURI_IPC__", "__TAURI_POST_MESSAGE__",
    "__TAURI_INVOKE_KEY__", "__TAURI_ISOLATION_HOOK__", "isTauri"];

  function diagnostic(value) {
    return String(value).slice(0, maximumDiagnosticCharacters);
  }

  function send(kind, fields) {
    if (window.parent === window || typeof parentOrigin !== "string" || parentOrigin === "null") {
      console.error(`Peer Spec Tauri host: no application window to send "${kind}" to.`);
      return false;
    }
    try {
      window.parent.postMessage({ [versionKey]: protocol.protocolVersion, kind, ...fields }, parentOrigin);
      return true;
    } catch (error) {
      console.error(`Peer Spec Tauri host: "${kind}" could not be sent: ${String(error && error.message ? error.message : error)}`);
      return false;
    }
  }

  // Percent-encodes UTF-8 bytes, keeping only the unreserved characters A-Z a-z 0-9 - . _ ~, as hosts/webkit.js.
  function encode(value) {
    return encodeURIComponent(value).replace(/[!'()*]/g, character =>
      "%" + character.charCodeAt(0).toString(16).toUpperCase());
  }

  Object.defineProperty(window, "peerSpecHost", {
    value: Object.freeze({
      post(name, payload) {
        send("message", { name, payload });
      },
      // { specification, path, revision } -> <asset origin>/<encoded id>/<encoded path>?revision=<sha-256>,
      // the grammar the app's asset protocol parses (crates/peer-spec-desktop/src/content/asset_url.rs).
      assetURL(reference) {
        const path = reference.path.split("/").map(encode).join("/");
        return `${origins.asset}/${encode(reference.specification)}/${path}?revision=${reference.revision}`;
      },
      // Document and citation references keep the scheme-neutral form of hosts/webkit.js. They are never
      // loaded: activating a link is intercepted below.
      documentURL(reference) {
        const fragment = reference.fragment === null ? "" : `#${encode(reference.fragment)}`;
        return `peerspec-document:///${encode(reference.path)}${fragment}`;
      },
      citationURL(reference) {
        return `peerspec-document:///citation/${encode(reference.path)}#L${reference.line}`;
      }
    })
  });

  window.addEventListener("message", event => {
    if (event.source !== window.parent) return;
    const call = event.data;
    if (!call || typeof call !== "object" || call[versionKey] !== protocol.protocolVersion || call.kind !== "call"
        || !Number.isSafeInteger(call.id) || call.id < 0) {
      console.error("Peer Spec Tauri host: a message from the application window is not a call envelope; it was ignored.");
      return;
    }
    const id = call.id;
    const fail = reason => send("result", { id, ok: false, value: null, error: diagnostic(reason) });
    const definition = Object.prototype.hasOwnProperty.call(protocol.hostMessages, call.name)
      ? protocol.hostMessages[call.name] : null;
    if (!definition) {
      fail(`"${String(call.name)}" is not a host message in protocol.json`);
      return;
    }
    const names = definition.arguments.map(argument => argument.name);
    const values = call.arguments;
    if (!values || typeof values !== "object" || Array.isArray(values) || Object.keys(values).length !== names.length
        || !names.every(name => Object.prototype.hasOwnProperty.call(values, name))) {
      fail(`the arguments of "${call.name}" are not exactly: ${names.join(", ")}`);
      return;
    }
    const target = window[definition.function];
    if (typeof target !== "function") {
      fail(`window.${definition.function} is not defined`);
      return;
    }
    // A render replaces the document: scroll reports pause until it settles, and then name its generation.
    const rendering = call.name === "render";
    if (rendering) pendingRenders++;
    const settled = () => {
      if (rendering) pendingRenders--;
    };
    Promise.resolve()
      .then(() => target(...names.map(name => values[name])))
      .then(
        value => {
          settled();
          if (rendering && value && !value.superseded) {
            renderedGeneration = String(values.generationID);
            markUnavailableImages();
          }
          if (!send("result", { id, ok: true, value: value === undefined ? null : value, error: null })) {
            fail(`the result of "${call.name}" could not be sent`);
          }
        },
        error => {
          settled();
          fail(error && error.message ? error.message : error);
        }
      );
  });

  document.addEventListener("securitypolicyviolation", event => {
    send("violation", { directive: diagnostic(event.effectiveDirective), blockedURI: diagnostic(event.blockedURI) });
  });

  // --- Links ------------------------------------------------------------------------------------------------
  // A followed link would navigate this frame away from the renderer (or hand an unknown scheme to the OS), so
  // no link is ever followed here. In-document "#" links keep working. A link to another document of the
  // specification is reported to the host as an "openDocumentLink" message, which the host validates and
  // answers by opening the document. External links stay inert, as in the native reader, and say so in a
  // tooltip. File citations appear only in messages, which the host opens with `open_reference` (T1.26).
  const documentAttribute = protocol.references.document.attribute;
  const fragmentAttribute = protocol.references.document.fragmentAttribute;
  const inertLinkTitle = "External links are unavailable in the local reader";

  function followedLink(event) {
    const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
    return link && !link.getAttribute("href").startsWith("#") ? link : null;
  }

  document.addEventListener("click", event => {
    const link = followedLink(event);
    if (!link) return;
    event.preventDefault();
    const path = link.getAttribute(documentAttribute);
    if (path !== null && renderedGeneration !== "") {
      send("message", {
        name: "openDocumentLink",
        payload: { generation: renderedGeneration, path, fragment: link.getAttribute(fragmentAttribute) }
      });
    }
  }, true);
  document.addEventListener("auxclick", event => {
    if (followedLink(event)) event.preventDefault();
  }, true);
  document.addEventListener("mouseover", event => {
    const link = followedLink(event);
    if (link && !link.hasAttribute(documentAttribute) && link.title === "") link.title = inertLinkTitle;
  });

  // --- Unavailable images (SCN-220) --------------------------------------------------------------------------
  // An image the asset protocol refused (changed on disk, not downloaded), or one the core left without a
  // reference because the file is not in the inventory, becomes a visible placeholder instead of the engine's
  // broken-image glyph.
  function showUnavailable(image) {
    const alternative = image.getAttribute("alt") || "";
    const placeholder = document.createElement("span");
    placeholder.className = "image-unavailable";
    placeholder.setAttribute("role", "img");
    placeholder.textContent = alternative === "" ? "Image unavailable" : `Image unavailable: ${alternative}`;
    placeholder.setAttribute("aria-label", placeholder.textContent);
    image.replaceWith(placeholder);
  }

  document.addEventListener("error", event => {
    if (event.target instanceof HTMLImageElement) showUnavailable(event.target);
  }, true);

  // Images that already failed, or have no source at all, when a render settles.
  function markUnavailableImages() {
    document.querySelectorAll("#document img").forEach(image => {
      if (!image.hasAttribute("src") || (image.complete && image.naturalWidth === 0)) showUnavailable(image);
    });
  }

  // --- Presentation and magnification ------------------------------------------------------------------------
  const root = document.documentElement;
  let magnification = 1;

  // The host's theme: its appearance (which may differ from the system's) and font stacks.
  window.peerSpecSetPresentation = function (appearance, fontFamily, monospaceFamily) {
    if (appearance !== "light" && appearance !== "dark") {
      throw new Error(`the appearance "${String(appearance)}" is neither light nor dark`);
    }
    root.style.colorScheme = appearance;
    root.dataset.appearance = appearance;
    root.style.setProperty("--host-font-family", String(fontFamily));
    root.style.setProperty("--host-monospace-family", String(monospaceFamily));
    return true;
  };

  // Page magnification, as the native web view's: the layout reflows at the zoomed width. The reading position
  // keeps its fraction of the document height.
  window.peerSpecSetMagnification = function (factor) {
    if (typeof factor !== "number" || !Number.isFinite(factor) || factor <= 0) {
      throw new Error(`the magnification ${String(factor)} is not a positive number`);
    }
    const scrollable = () => Math.max(1, document.scrollingElement.scrollHeight - window.innerHeight);
    const fraction = window.scrollY / scrollable();
    magnification = factor;
    root.style.zoom = String(factor);
    window.scrollTo({ left: 0, top: fraction * scrollable(), behavior: "instant" });
    return true;
  };

  // --- Reading position --------------------------------------------------------------------------------------
  // The scroll offset is reported (throttled) for the generation that is on screen, so the host can restore it
  // when the document is shown again. Nothing is reported while a render is pending: the old document is
  // still on screen and the new one's position is its own.
  let renderedGeneration = "";
  let pendingRenders = 0;
  let scrollTimer = null;

  function reportScrollPosition() {
    scrollTimer = null;
    if (pendingRenders === 0 && renderedGeneration !== "") {
      send("message", {
        name: "scrollPosition",
        payload: { generation: renderedGeneration, x: window.scrollX, y: window.scrollY }
      });
    }
  }

  window.addEventListener("scroll", () => {
    if (scrollTimer === null) scrollTimer = window.setTimeout(reportScrollPosition, 100);
  }, { passive: true });

  // --- Find in document --------------------------------------------------------------------------------------
  // Matches are found in the document's text (across inline elements, case-insensitively), painted with the CSS
  // Custom Highlight API (no change to the document's DOM) and counted. The selected match is scrolled to the
  // middle of the view.
  const maximumMatches = 5000;
  const blockSelector = "p, li, h1, h2, h3, h4, h5, h6, pre, td, th, blockquote, figure, div, tr";
  let find = { query: "", ranges: [], current: -1 };

  function documentText() {
    const container = document.getElementById("document");
    const chunks = [];
    let text = "";
    let previousBlock = null;
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT, {
      acceptNode: node => node.nodeValue !== "" && !node.parentElement.closest("svg, script, style")
        ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT
    });
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const block = node.parentElement.closest(blockSelector);
      if (previousBlock !== null && block !== previousBlock) text += "\n";
      previousBlock = block;
      chunks.push({ node, start: text.length });
      text += node.nodeValue;
    }
    return { text, chunks };
  }

  function positionAt(chunks, offset, isEnd) {
    let low = 0;
    let high = chunks.length - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (chunks[middle].start <= offset - (isEnd ? 1 : 0)) low = middle; else high = middle - 1;
    }
    return { node: chunks[low].node, offset: offset - chunks[low].start };
  }

  function matchesOf(query) {
    const { text, chunks } = documentText();
    if (chunks.length === 0) return [];
    const folded = text.toLowerCase();
    // A case mapping that changes the text's length would shift offsets; compare exactly then.
    const haystack = folded.length === text.length ? folded : text;
    const needle = haystack === folded ? query.toLowerCase() : query;
    const ranges = [];
    for (let at = haystack.indexOf(needle); at !== -1 && ranges.length < maximumMatches;
         at = haystack.indexOf(needle, at + needle.length)) {
      const start = positionAt(chunks, at, false);
      const end = positionAt(chunks, at + needle.length, true);
      const range = document.createRange();
      range.setStart(start.node, start.offset);
      range.setEnd(end.node, Math.min(end.offset, end.node.nodeValue.length));
      ranges.push(range);
    }
    return ranges;
  }

  function paintFind() {
    if (typeof CSS === "undefined" || !CSS.highlights) return;
    CSS.highlights.delete("peer-spec-find");
    CSS.highlights.delete("peer-spec-find-current");
    if (find.ranges.length === 0) return;
    CSS.highlights.set("peer-spec-find", new Highlight(...find.ranges));
    if (find.current >= 0) CSS.highlights.set("peer-spec-find-current", new Highlight(find.ranges[find.current]));
  }

  window.peerSpecClearFind = function () {
    find = { query: "", ranges: [], current: -1 };
    paintFind();
    return true;
  };

  window.peerSpecFindInDocument = function (query, step) {
    if (typeof query !== "string" || !["first", "next", "previous"].includes(step)) {
      throw new Error("a find needs a query and a step of first, next or previous");
    }
    if (query === "") {
      window.peerSpecClearFind();
      return { count: 0, current: 0 };
    }
    const stale = find.ranges.length > 0 && !find.ranges[0].startContainer.isConnected;
    if (step === "first" || query !== find.query || stale) {
      const ranges = matchesOf(query);
      // The first match at or below the top of the view, else the first of the document.
      const below = ranges.findIndex(range => range.getBoundingClientRect().bottom > 0);
      find = { query, ranges, current: ranges.length === 0 ? -1 : Math.max(below, 0) };
    } else if (find.ranges.length > 0) {
      const count = find.ranges.length;
      find.current = (find.current + (step === "next" ? 1 : count - 1)) % count;
    }
    paintFind();
    if (find.current >= 0) {
      // Scrolled by hand: scrollIntoView would also scroll the application window around this frame.
      const rectangle = find.ranges[find.current].getBoundingClientRect();
      if (rectangle.top < 0 || rectangle.bottom > window.innerHeight) {
        window.scrollTo({ left: window.scrollX,
          top: window.scrollY + rectangle.top + rectangle.height / 2 - window.innerHeight / 2, behavior: "instant" });
      }
    }
    return { count: find.ranges.length, current: find.current + 1 };
  };

  document.addEventListener("DOMContentLoaded", () => {
    send("ready", { bridge: bridgeGlobals.filter(name => name in window) });
  }, { once: true });
})();

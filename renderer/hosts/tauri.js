"use strict";

// Tauri host shim (SPEC-008 design §7.3). The Tauri desktop app serves the renderer from its renderer
// protocol into an opaque-origin iframe (sandbox="allow-scripts") whose CSP header allows packaged scripts
// only. host-definitions.js, which the app generates, runs first and defines window.peerSpecProtocol (the
// content of protocol.json) and window.peerSpecTauriOrigins. This file supplies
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
// The shim also implements the host messages for presentation, magnification, find and the viewport:
// peerSpecSetPresentation, peerSpecSetMagnification, peerSpecFindInDocument, peerSpecClearFind and
// peerSpecSetReaderViewport. It posts "openDocumentLink", "openFileCitation" or
// "openExternalLink" when a link is followed, "linkMenu" when one is asked for its menu, and "documentHeight"
// when the document's layout changes or it asks the host to scroll: the host window owns scrolling
// (peerSpecHost.viewport, see "Host-owned scrolling"). Nothing here changes the renderer's scripts.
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

  // Percent-encodes UTF-8 bytes, keeping only the unreserved characters A-Z a-z 0-9 - . _ ~.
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
      // { digest } -> <asset origin>/attachment/<sha-256>, the message attachment route of the app's asset
      // protocol (crates/peer-spec-desktop/src/content/asset_url.rs).
      attachmentURL(reference) {
        return `${origins.asset}/attachment/${encode(reference.digest)}`;
      },
      // Document, citation and external references keep a scheme-neutral form. They are never loaded: activating a link is intercepted below.
      documentURL(reference) {
        const fragment = reference.fragment === null ? "" : `#${encode(reference.fragment)}`;
        return `peerspec-document:///${encode(reference.path)}${fragment}`;
      },
      citationURL(reference) {
        return `peerspec-document:///citation/${encode(reference.path)}#L${reference.line}`;
      },
      externalURL(reference) {
        return `peerspec-external:///${encode(reference.url)}`;
      },
      // The host owns scrolling; see "Host-owned scrolling" below.
      viewport: Object.freeze({
        offset: () => ({ x: window.scrollX, y: hostOffset }),
        height: () => hostHeight,
        scrollTo: (x, y) => requestScroll(x, y, false)
      })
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
    // A render replaces the document: while it is pending, what this frame posts names the generation it
    // renders, which the host already expects; once it settles, the generation it rendered.
    const rendering = call.name === "render";
    if (rendering) {
      pendingRenders++;
      renderingGeneration = String(values.generationID);
    }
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
            reportDocumentHeight(null, false, true);
            // The host keeps the new document's reading position only once it applied these reports: the
            // core checks this result and them asynchronously, so the result can arrive first.
            value = { ...value, heightSequence, scrollSequence: scrollRequestSequence };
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
  // no link is ever followed here. A "#" link to a heading of this document scrolls the host to it. A link to
  // another document of the specification is reported to the host as an "openDocumentLink" message, which the
  // host validates and answers by opening the document; a file citation (a message's, or a document link to a
  // file outside the specification) as "openFileCitation", which the host has the core resolve (T1.26); a web
  // or mail link as "openExternalLink", which the host checks again before it opens the system's application.
  // Asking for a link's menu (right click, the context-menu key, Shift+F10) is reported as "linkMenu" with the
  // place to show it. Any other link stays inert, as in the native reader, and says so in a tooltip.
  const documentAttribute = protocol.references.document.attribute;
  const fragmentAttribute = protocol.references.document.fragmentAttribute;
  const citationAttribute = protocol.references.citation.attribute;
  const citationLineAttribute = protocol.references.citation.lineAttribute;
  const externalAttribute = protocol.references.external.attribute;
  const inertLinkTitle = "External links are unavailable in the local reader";

  function linkOf(event) {
    return event.target instanceof Element ? event.target.closest("a[href]") : null;
  }

  function followedLink(event) {
    const link = linkOf(event);
    return link && !link.getAttribute("href").startsWith("#") ? link : null;
  }

  // What a link opens, in the terms of the "linkMenu" message, or null for a link that opens nothing.
  function linkReference(link) {
    const citation = link.getAttribute(citationAttribute);
    if (citation !== null) {
      return { kind: "citation", target: citation, fragment: null, line: Number(link.getAttribute(citationLineAttribute)) };
    }
    const path = link.getAttribute(documentAttribute);
    if (path !== null) return { kind: "document", target: path, fragment: link.getAttribute(fragmentAttribute), line: null };
    const url = link.getAttribute(externalAttribute);
    if (url !== null) return { kind: "external", target: url, fragment: null, line: null };
    return null;
  }

  // The heading a "#" link names, or null. Only the ids the core gives headings are followed here; other
  // anchors (footnotes) keep the browser's own behaviour.
  function headingOfAnchorLink(event) {
    const link = linkOf(event);
    const href = link ? link.getAttribute("href") : null;
    if (href === null || !href.startsWith("#")) return null;
    try {
      return decodeURIComponent(href.slice(1));
    } catch {
      return null;
    }
  }

  document.addEventListener("click", event => {
    const heading = headingOfAnchorLink(event);
    if (heading !== null) {
      if (typeof window.peerSpecRevealAnchor === "function" && window.peerSpecRevealAnchor(heading)) event.preventDefault();
      return;
    }
    const link = followedLink(event);
    if (!link) return;
    event.preventDefault();
    const reference = linkReference(link);
    if (reference === null || renderedGeneration === "") return;
    if (reference.kind === "citation") {
      send("message", {
        name: "openFileCitation",
        payload: { generation: renderedGeneration, path: reference.target, line: reference.line }
      });
    } else if (reference.kind === "document") {
      send("message", {
        name: "openDocumentLink",
        payload: { generation: renderedGeneration, path: reference.target, fragment: reference.fragment }
      });
    } else {
      send("message", { name: "openExternalLink", payload: { generation: renderedGeneration, url: reference.target } });
    }
  }, true);
  document.addEventListener("auxclick", event => {
    if (followedLink(event)) event.preventDefault();
  }, true);
  document.addEventListener("contextmenu", event => {
    const link = followedLink(event);
    const reference = link ? linkReference(link) : null;
    if (reference === null || renderedGeneration === "") return;
    event.preventDefault();
    // A pointer places the menu at the pointer; the keyboard (context-menu key, Shift+F10) at the link's lower
    // left corner. Both are fractions of the frame's viewport, as every reported place is.
    const pointed = typeof event.pointerType === "string"
      ? event.pointerType !== "" : event.clientX !== 0 || event.clientY !== 0;
    const bounds = link.getBoundingClientRect();
    const fraction = (value, extent) => extent > 0 ? Math.min(1, Math.max(0, value / extent)) : 0;
    send("message", {
      name: "linkMenu",
      payload: {
        generation: renderedGeneration,
        ...reference,
        x: fraction(pointed ? event.clientX : bounds.left, window.innerWidth),
        y: fraction(pointed ? event.clientY : bounds.bottom, window.innerHeight)
      }
    });
  }, true);
  document.addEventListener("mouseover", event => {
    const link = followedLink(event);
    if (!link || link.title !== "") return;
    if (link.hasAttribute(externalAttribute)) link.title = link.getAttribute(externalAttribute);
    else if (!link.hasAttribute(documentAttribute) && !link.hasAttribute(citationAttribute)) link.title = inertLinkTitle;
  });

  // --- Unavailable images (SCN-220) --------------------------------------------------------------------------
  // An image the asset protocol refused (changed on disk, not downloaded), or one the core left without a
  // reference because the file is not in the inventory, becomes a visible placeholder instead of the engine's
  // broken-image glyph. A message attachment's image is left to the renderer, which marks its tile failed.
  const attachmentAttribute = protocol.references.attachment.attribute;

  function showUnavailable(image) {
    if (image.hasAttribute(attachmentAttribute)) return;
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

  // The reading presentation (REQ-094.3): line width as a count of characters, line spacing as a line height.
  // Settings' live preview and the thread chrome use the same presets.
  // "full" sets no maximum: the column fills the frame (tauri.html caps the width at 100%).
  // "fluid" (discussions) is the centred fluid column of the project pages: 75% of the frame, at least 640 px and
  // at most 1040 px, and never wider than the frame (tauri.html caps it at 100%).
  const measures = { narrow: "60ch", medium: "70ch", wide: "100ch", full: "100%", fluid: "clamp(640px, 75%, 1040px)" };
  const lineSpacings = { compact: "1.45", comfortable: "1.6" };

  // The host's theme: its appearance (which may differ from the system's), font stacks and reading
  // presentation. `fontFamily` is the reading font's stack.
  window.peerSpecSetPresentation = function (appearance, fontFamily, monospaceFamily, fontSize, measure, lineSpacing, widthPercent = null) {
    if (appearance !== "light" && appearance !== "dark") {
      throw new Error(`the appearance "${String(appearance)}" is neither light nor dark`);
    }
    if (typeof fontSize !== "number" || !(fontSize >= protocol.limits.minimumReaderSize && fontSize <= protocol.limits.maximumReaderSize)) {
      throw new Error(`the text size ${String(fontSize)} is outside ${protocol.limits.minimumReaderSize} to ${protocol.limits.maximumReaderSize}`);
    }
    if (!Object.prototype.hasOwnProperty.call(measures, measure)) {
      throw new Error(`the line width "${String(measure)}" is not one of ${Object.keys(measures).join(", ")}`);
    }
    if (!Object.prototype.hasOwnProperty.call(lineSpacings, lineSpacing)) {
      throw new Error(`the line spacing "${String(lineSpacing)}" is not one of ${Object.keys(lineSpacings).join(", ")}`);
    }
    if (widthPercent !== null && (!Number.isInteger(widthPercent) || widthPercent < 30 || widthPercent > 100)) {
      throw new Error("the custom reading width is outside 30 to 100 percent");
    }
    root.style.colorScheme = appearance;
    root.dataset.appearance = appearance;
    root.style.setProperty("--host-font-family", String(fontFamily));
    root.style.setProperty("--host-monospace-family", String(monospaceFamily));
    root.style.setProperty("--host-font-size", `${fontSize}px`);
    root.style.setProperty("--host-line-height", lineSpacings[lineSpacing]);
    root.style.setProperty("--host-measure", widthPercent === null ? measures[measure] : `${widthPercent}%`);
    root.style.setProperty("--host-document-width", widthPercent === null ? `calc(${measures[measure]} + 96px)` : `${widthPercent}%`);
    return true;
  };

  // Page magnification, as the native web view's: the layout reflows at the zoomed width. The reading position
  // keeps its fraction of the scrollable height.
  window.peerSpecSetMagnification = function (factor) {
    if (typeof factor !== "number" || !Number.isFinite(factor) || factor <= 0) {
      throw new Error(`the magnification ${String(factor)} is not a positive number`);
    }
    const scrollable = () => Math.max(1, documentHeight() - hostHeight);
    const fraction = hostOffset / scrollable();
    magnification = factor;
    root.style.zoom = String(factor);
    requestScroll(0, fraction * scrollable(), false);
    return true;
  };

  // --- Host-owned scrolling ----------------------------------------------------------------------------------
  // The host window owns vertical scrolling (desktop/DESIGN.md, "Improvements" 56): it sizes this frame to the
  // document and scrolls the frame together with the controls laid over it (suggestion controls, the floating
  // comment composer) in one scroll container, so the compositor moves them together and none lags behind. This frame never scrolls vertically
  // (tauri.html hides its vertical overflow). It posts "documentHeight" when the document's layout changes,
  // never because the host scrolled, and with scrollTo when it asks the host to scroll. The host tells it the
  // visible range (peerSpecSetReaderViewport) when scrolling rests. This frame's own scroll requests are the
  // one source of the offset until the host says it applied the latest of them (scrollSequence): an earlier
  // report still shows where the host was before, and would undo steps of a held key. The host keeps the
  // reading positions.
  let renderedGeneration = "";
  let renderingGeneration = "";
  let pendingRenders = 0;
  let hostOffset = 0;
  let hostHeight = window.innerHeight;
  let heightSequence = 0;
  let scrollRequestSequence = 0;
  let reportedHeight = -1;
  const maximumGeometryMagnitude = protocol.limits.maximumGeometryMagnitude;

  // The document's height in this frame's CSS pixels, independent of the frame's own height.
  function documentHeight() {
    const main = document.getElementById("document");
    // A horizontal scrollbar of the frame (a document wider than it) takes height as well.
    const scrollbar = Math.max(0, window.innerHeight - document.documentElement.clientHeight);
    const height = Math.ceil(main.getBoundingClientRect().bottom + window.scrollY + scrollbar);
    return Math.min(maximumGeometryMagnitude, Math.max(0, height));
  }

  // Posts the document's height when it changed (or `force`), and where to scroll when `scrollTo` is a number.
  function reportDocumentHeight(scrollTo, smooth, force) {
    const generation = pendingRenders > 0 ? renderingGeneration : renderedGeneration;
    if (generation === "") return;
    const height = documentHeight();
    if (scrollTo === null && !force && height === reportedHeight) return;
    reportedHeight = height;
    heightSequence++;
    if (scrollTo !== null) scrollRequestSequence = heightSequence;
    send("message", {
      name: "documentHeight",
      payload: { generation, sequence: heightSequence, height, scrollTo, smooth }
    });
  }

  // Asks the host to scroll to `y` (document CSS pixels); the host clamps it to what it can scroll.
  function requestScroll(x, y, smooth) {
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    if (x !== window.scrollX) window.scrollTo({ left: x, top: 0, behavior: "instant" });
    const target = Math.min(maximumGeometryMagnitude, Math.max(0, y));
    hostOffset = Math.min(target, Math.max(0, documentHeight() - hostHeight));
    reportDocumentHeight(target, smooth, true);
  }

  window.peerSpecSetReaderViewport = function (y, height, scrollSequence) {
    if (typeof y !== "number" || !Number.isFinite(y) || y < 0
        || typeof height !== "number" || !Number.isFinite(height) || height < 0
        || !Number.isInteger(scrollSequence) || scrollSequence < 0) {
      throw new Error("a reader viewport needs a non-negative offset, height and scroll sequence");
    }
    if (scrollSequence >= scrollRequestSequence) hostOffset = y;
    hostHeight = height;
    return true;
  };

  document.addEventListener("DOMContentLoaded", () => {
    new ResizeObserver(() => reportDocumentHeight(null, false, false)).observe(document.getElementById("document"));
  }, { once: true });

  // Keyboard scrolling with focus in this frame, which cannot scroll itself: the keys a browser scrolls with,
  // unless a control or editable text takes them, scroll the host, smoothly as the browser would. Shift with an
  // arrow, page or Home/End key extends a selection, and a selection is kept, as in a browser: only Shift+Space
  // (a page up) scrolls with Shift.
  const lineStep = 40;
  const frameEditingKeys = new Set(["a", "c", "v", "x", "y", "z"]);
  const isShellShortcut = event => {
    if (event.key === "Tab" || event.key === "Enter") return true;
    if (event.key.length !== 1) return false;
    return event.shiftKey || event.altKey || !frameEditingKeys.has(event.key.toLowerCase());
  };
  window.addEventListener("keydown", event => {
    // Keys inside the opaque frame do not bubble to the shell. F6 is shell navigation even when
    // a document control or a selection has focus; the core checks this frame and its generation.
    if (event.key === "F6" && !event.ctrlKey && !event.altKey && !event.metaKey && !event.isComposing && !event.defaultPrevented) {
      const generation = pendingRenders > 0 ? renderingGeneration : renderedGeneration;
      if (generation !== "" && send("message", { name: "cycleFocus", payload: { generation, backward: event.shiftKey } })) {
        event.preventDefault();
      }
      return;
    }
    if (event.key === "Escape" && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && !event.isComposing && !event.defaultPrevented) {
      const generation = pendingRenders > 0 ? renderingGeneration : renderedGeneration;
      if (generation !== "" && send("message", { name: "escape", payload: { generation } })) {
        event.preventDefault();
      }
      return;
    }
    // Ctrl and Cmd shortcuts belong to the shell (next file, find, zoom), which owns the keymap. The frame keeps
    // copy, cut, paste, select all, undo and redo, and the keys it scrolls or selects with.
    if ((event.ctrlKey || event.metaKey) && !event.isComposing && !event.defaultPrevented
        && isShellShortcut(event) && !event.getModifierState("AltGraph")) {
      const generation = pendingRenders > 0 ? renderingGeneration : renderedGeneration;
      const payload = {
        generation, key: event.key, code: event.code,
        shift: event.shiftKey, alt: event.altKey, control: event.ctrlKey, meta: event.metaKey
      };
      if (generation !== "" && send("message", { name: "shortcut", payload })) {
        event.preventDefault();
      }
      return;
    }
    if (event.defaultPrevented || event.altKey || event.metaKey || event.isComposing) return;
    if (event.shiftKey && event.key !== " ") return;
    if (window.getSelection()?.isCollapsed === false) return;
    const target = event.target instanceof Element ? event.target : null;
    if (target && target.closest("input, textarea, select, [contenteditable]:not([contenteditable='false'])")) return;
    const page = Math.max(lineStep, hostHeight * 0.875);
    const control = target !== null && target.closest("button, [role='button'], summary") !== null;
    let y = null;
    if (event.key === "ArrowDown" && !event.ctrlKey) y = hostOffset + lineStep;
    else if (event.key === "ArrowUp" && !event.ctrlKey) y = hostOffset - lineStep;
    else if (event.key === "PageDown") y = hostOffset + page;
    else if (event.key === "PageUp") y = hostOffset - page;
    else if (event.key === " " && !event.ctrlKey && !control) y = hostOffset + (event.shiftKey ? -page : page);
    else if (event.key === "Home") y = 0;
    else if (event.key === "End") y = maximumGeometryMagnitude;
    if (y === null) return;
    event.preventDefault();
    requestScroll(window.scrollX, y, true);
  });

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
      acceptNode: node => node.nodeValue !== "" && !node.parentElement.closest("svg, script, style, .discussion-pin-layer, .discussion-chooser")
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
    // Empty the existing ranges before unregistering them so WebKit invalidates their painted text.
    for (const name of ["peer-spec-find", "peer-spec-find-current"]) {
      CSS.highlights.get(name)?.clear();
      CSS.highlights.delete(name);
    }
    if (find.ranges.length === 0) return;
    CSS.highlights.set("peer-spec-find", new Highlight(...find.ranges));
    if (find.current >= 0) CSS.highlights.set("peer-spec-find-current", new Highlight(find.ranges[find.current]));
  }

  // A render replaces the document's nodes, which collapses the ranges that were inside them (to an empty range in
  // the document root, which is still connected) and leaves nothing painted.
  function findIsStale() {
    return find.ranges.some(range => range.collapsed || !range.startContainer.isConnected);
  }

  // Finds the same query again in the replaced text, keeping the selected match's place, and paints it. The host is
  // not scrolled: the person did not ask for another match.
  let findRefreshing = false;
  function refreshFind() {
    findRefreshing = false;
    if (find.query === "" || !findIsStale()) return;
    const ranges = matchesOf(find.query);
    find = { query: find.query, ranges, current: ranges.length === 0 ? -1 : Math.min(Math.max(find.current, 0), ranges.length - 1) };
    paintFind();
  }

  // This script runs in the head, before the document root exists.
  document.addEventListener("DOMContentLoaded", () => {
    new MutationObserver(() => {
      if (find.query === "" || findRefreshing) return;
      findRefreshing = true;
      queueMicrotask(refreshFind);
    }).observe(document.getElementById("document"), { childList: true, subtree: true, characterData: true });
  }, { once: true });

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
    if (step === "first" || query !== find.query || findIsStale()) {
      const ranges = matchesOf(query);
      // The first match at or below the top of the view, else the first of the document.
      const below = ranges.findIndex(range => range.getBoundingClientRect().bottom + window.scrollY > hostOffset);
      find = { query, ranges, current: ranges.length === 0 ? -1 : Math.max(below, 0) };
    } else if (find.ranges.length > 0) {
      const count = find.ranges.length;
      find.current = (find.current + (step === "next" ? 1 : count - 1)) % count;
    }
    paintFind();
    if (find.current >= 0) {
      // The host scrolls a match that is not in view to the middle of the view.
      const rectangle = find.ranges[find.current].getBoundingClientRect();
      const top = rectangle.top + window.scrollY;
      if (top < hostOffset || top + rectangle.height > hostOffset + hostHeight) {
        requestScroll(window.scrollX, top + rectangle.height / 2 - hostHeight / 2, false);
      }
    }
    return { count: find.ranges.length, current: find.current + 1 };
  };

  document.addEventListener("DOMContentLoaded", () => {
    send("ready", { bridge: bridgeGlobals.filter(name => name in window) });
  }, { once: true });
})();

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
    Promise.resolve()
      .then(() => target(...names.map(name => values[name])))
      .then(
        value => {
          if (!send("result", { id, ok: true, value: value === undefined ? null : value, error: null })) {
            fail(`the result of "${call.name}" could not be sent`);
          }
        },
        error => fail(error && error.message ? error.message : error)
      );
  });

  document.addEventListener("securitypolicyviolation", event => {
    send("violation", { directive: diagnostic(event.effectiveDirective), blockedURI: diagnostic(event.blockedURI) });
  });

  // A followed link would navigate this frame away from the renderer (or hand an unknown scheme to the OS).
  // In-document "#" links keep working; the reader resolves document links itself.
  document.addEventListener("click", event => {
    const link = event.target instanceof Element ? event.target.closest("a[href]") : null;
    if (!link || link.getAttribute("href").startsWith("#")) return;
    event.preventDefault();
    console.warn("Peer Spec Tauri host: following links from a document is not available in this reader yet.");
  }, true);

  document.addEventListener("DOMContentLoaded", () => {
    send("ready", { bridge: bridgeGlobals.filter(name => name in window) });
  }, { once: true });
})();

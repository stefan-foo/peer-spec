"use strict";

// The renderer's only contact with its host. Every host supplies, before the renderer loads:
//   window.peerSpecProtocol  the content of protocol.json (generated from the Rust constants);
//   window.peerSpecHost      { post(name, payload), assetURL(ref), attachmentURL(ref), documentURL(ref),
//                            citationURL(ref), externalURL(ref) }, and
//                            optionally viewport, when the host owns scrolling and sizes the frame to the
//                            document: { offset() -> { x, y }, height(), scrollTo(x, y) } in document CSS
//                            pixels (hosts/tauri.js). Without it the window scrolls the document.
// See hosts/webkit.js for the native macOS WebKit host. Nothing here names a URL scheme or platform API.
(function () {
  const protocol = window.peerSpecProtocol;
  if (!protocol || typeof protocol !== "object" || !protocol.limits || !protocol.messages
      || !protocol.references || !protocol.diagnostics) {
    console.error("Peer Spec renderer: window.peerSpecProtocol (protocol.json) was not provided by the host.");
    throw new Error("The renderer protocol is unavailable.");
  }

  const reported = new Set();
  // One console error per distinct problem: a failing message must be visible without flooding the console.
  function reportOnce(key, message) {
    if (reported.has(key)) return;
    reported.add(key);
    console.error(`Peer Spec renderer: ${message}`);
  }

  // Fails visibly when the host shim is absent or the message is not part of the protocol: never a silent drop.
  window.peerSpecPostToHost = function (name, payload) {
    if (!Object.prototype.hasOwnProperty.call(protocol.messages, name)) {
      reportOnce(`unknown:${name}`, `message "${name}" is not defined in protocol.json and was not sent.`);
      return;
    }
    const host = window.peerSpecHost;
    if (!host || typeof host.post !== "function") {
      reportOnce(`post:${name}`, `window.peerSpecHost.post is not defined; message "${name}" was not delivered.`);
      return;
    }
    host.post(name, payload);
  };

  // Called by the host when it rejects a message (S-10), so the rejection reaches the renderer console
  // as well as the host's own diagnostic path.
  window[protocol.diagnostics.rejectedMessageFunction] = function (name, reason) {
    console.error(`Peer Spec renderer: the host rejected message "${String(name)}": ${String(reason)}`);
    return true;
  };

  const resolverNames = {
    asset: "assetURL", attachment: "attachmentURL", document: "documentURL", citation: "citationURL", external: "externalURL"
  };

  // Maps a scheme-neutral reference to the URL the host serves it from, or null (after a console error)
  // when the host cannot. `kind` is "asset", "attachment", "document", "citation" or "external".
  window.peerSpecHostURL = function (kind, reference) {
    const name = resolverNames[kind];
    const host = window.peerSpecHost;
    if (!host || typeof host[name] !== "function") {
      reportOnce(`resolver:${kind}`, `window.peerSpecHost.${name} is not defined; ${kind} references cannot be resolved.`);
      return null;
    }
    try {
      const url = host[name](reference);
      if (typeof url === "string" && url !== "") return url;
      reportOnce(`resolved:${kind}`, `window.peerSpecHost.${name} returned no URL for a ${kind} reference.`);
    } catch (error) {
      reportOnce(`threw:${kind}`, `window.peerSpecHost.${name} failed: ${String(error && error.message ? error.message : error)}`);
    }
    return null;
  };
})();

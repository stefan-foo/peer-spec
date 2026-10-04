"use strict";

// Native macOS WebKit host shim. The app injects this file as a WKUserScript at document start, before the
// renderer scripts run, so the shared renderer can call window.peerSpecHost.post(name, payload).
// A message name the app has not registered a WKScriptMessageHandler for is not subscribed and is dropped,
// matching the optional-handler behavior the renderer had before the host bridge existed.
(function () {
  if (window.peerSpecHost) {
    console.error("Peer Spec WebKit host: window.peerSpecHost is already defined.");
    return;
  }
  Object.defineProperty(window, "peerSpecHost", {
    value: Object.freeze({
      post(name, payload) {
        const handler = window.webkit?.messageHandlers?.[name];
        if (handler) handler.postMessage(payload);
      }
    })
  });
})();

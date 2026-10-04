"use strict";

// Renderer-to-host messaging. The shared renderer never talks to a platform API directly: every message goes
// through window.peerSpecHost.post(name, payload), which each host defines before the renderer loads
// (see hosts/webkit.js for the native macOS WebKit host).
(function () {
  const reportedMissing = new Set();

  // Fails visibly when the host shim is absent: one console error per message name, never a silent drop.
  window.peerSpecPostToHost = function (name, payload) {
    const host = window.peerSpecHost;
    if (!host || typeof host.post !== "function") {
      if (!reportedMissing.has(name)) {
        reportedMissing.add(name);
        console.error(`Peer Spec renderer: window.peerSpecHost.post is not defined; message "${name}" was not delivered.`);
      }
      return;
    }
    host.post(name, payload);
  };
})();

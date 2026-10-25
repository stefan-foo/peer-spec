/*
 * Peer Spec viewer SDK. Copy this file into your extension package next to its
 * viewer .html and load it with a classic <script src="viewer.js"></script>.
 *
 * The frame is a sandboxed iframe (opaque origin, no network), so the host
 * reaches it only through postMessage. This script:
 *   1. posts {type: "peer-spec/ready"} to the parent once, at startup;
 *   2. accepts {type: "peer-spec/load", version: 1, document, appearance} only
 *      from the parent window, and calls the onLoad callbacks with
 *      {document: {path, source, revision}, appearance};
 *   3. sets document.documentElement.dataset.appearance to "light" or "dark".
 * Every other message is ignored. The host sends a load message again for each
 * new revision or appearance, so callbacks must be able to redraw.
 */
(function () {
  "use strict";

  var callbacks = [];
  var latest = null;

  function isLoad(data) {
    return (
      data !== null &&
      typeof data === "object" &&
      data.type === "peer-spec/load" &&
      data.version === 1 &&
      data.document !== null &&
      typeof data.document === "object" &&
      (data.appearance === "light" || data.appearance === "dark")
    );
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent || !isLoad(event.data)) return;
    latest = { document: event.data.document, appearance: event.data.appearance };
    document.documentElement.dataset.appearance = latest.appearance;
    callbacks.forEach(function (callback) {
      callback(latest);
    });
  });

  window.PeerSpecViewer = {
    /**
     * Registers a callback for every load message. A callback registered after
     * a load already arrived is called at once with that load.
     */
    onLoad: function (callback) {
      if (typeof callback !== "function") throw new TypeError("onLoad needs a function");
      callbacks.push(callback);
      if (latest !== null) callback(latest);
    },
  };

  // targetOrigin "*" is required: the parent cannot be addressed by origin from an opaque origin.
  window.parent.postMessage({ type: "peer-spec/ready" }, "*");
})();

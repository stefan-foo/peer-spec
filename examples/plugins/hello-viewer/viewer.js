/*
 * Peer Spec viewer SDK. Copy this file into your extension package next to its
 * viewer .html and load it with a classic <script src="viewer.js"></script>.
 *
 * The frame is a sandboxed iframe (opaque origin, no network), so the host
 * reaches it only through postMessage. This script:
 *   1. posts {type: "peer-spec/ready"} to the parent once, at startup;
 *   2. accepts {type: "peer-spec/load", version: 1, document, appearance} only
 *      from the parent window, and calls the onLoad callbacks with
 *      {document: {path, source, revision}, appearance, capabilities, pointerMode,
 *      viewState, preferences};
 *   3. sets document.documentElement.dataset.appearance to "light" or "dark";
 *   4. sends PeerSpecViewer.request(method, params) as {type: "peer-spec/request",
 *      id, method, params} and settles its promise with the parent's
 *      {type: "peer-spec/response", id, result} or {..., error: {message}}.
 *   5. sends reference/refine source selections to the containing reader, which
 *      creates a passage reference or opens an unsent agent draft;
 *   6. sends PeerSpecViewer.saveViewState(state) as {type: "peer-spec/view-state",
 *      path, state}: the host keeps it for the shown document until the app quits
 *      and returns it as viewState in that document's loads;
 *   7. sends PeerSpecViewer.savePreferences(preferences) as
 *      {type: "peer-spec/preferences", preferences}: the host saves the object for
 *      the extension (all its documents and windows, across restarts, until it is
 *      uninstalled) and returns it as preferences in every load.
 * Every other message is ignored. The host sends a load message again for each
 * new revision or appearance, so callbacks must be able to redraw.
 */
(function () {
  "use strict";

  var callbacks = [];
  var latest = null;
  // Requests waiting for their response, by id.
  var pending = {};
  var nextRequestId = 1;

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

  function isPlainObject(value) {
    if (value === null || typeof value !== "object") return false;
    var prototype = Object.getPrototypeOf(value);
    return prototype === Object.prototype || prototype === null;
  }

  function isResponse(data) {
    return (
      data !== null &&
      typeof data === "object" &&
      data.type === "peer-spec/response" &&
      typeof data.id === "string" &&
      Object.prototype.hasOwnProperty.call(pending, data.id)
    );
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    if (isResponse(event.data)) {
      var waiting = pending[event.data.id];
      delete pending[event.data.id];
      var error = event.data.error;
      if (error !== null && typeof error === "object") {
        waiting.reject(new Error(typeof error.message === "string" ? error.message : "The request failed."));
      } else {
        waiting.resolve(event.data.result);
      }
      return;
    }
    if (!isLoad(event.data)) return;
    latest = {
      document: event.data.document,
      appearance: event.data.appearance,
      capabilities: event.data.capabilities || { reference: false, refine: false },
      pointerMode: event.data.pointerMode === "own_agent" ? "own_agent" : null,
      viewState: event.data.viewState === undefined ? null : event.data.viewState,
      preferences: isPlainObject(event.data.preferences) ? event.data.preferences : null,
    };
    document.documentElement.dataset.appearance = latest.appearance;
    callbacks.forEach(function (callback) {
      callback(latest);
    });
  });

  /** Requests a source action in the containing reader without posting a message or starting an agent. */
  function selectionAction(action, selection) {
    return new Promise(function (resolve, reject) {
      if (latest === null || latest.capabilities[action] !== true) {
        reject(new Error(action === "reference"
          ? "Open a discussion or draft before referencing this element in chat."
          : "This document cannot start an agent draft right now."));
        return;
      }
      var id = String(nextRequestId++);
      pending[id] = { resolve: resolve, reject: reject };
      try {
        window.parent.postMessage({
          type: "peer-spec/selection", id: id, action: action,
          path: latest.document.path, revision: latest.document.revision, selection: selection,
        }, "*");
      } catch (error) {
        delete pending[id];
        reject(error);
      }
    });
  }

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

    /** Requests agent pointing or leaves it; the host confirms the mode through the next load. */
    setPointerMode: function (mode) {
      if (mode !== null && mode !== "own_agent") throw new TypeError("Unsupported pointer mode");
      if (latest === null || (mode !== null && latest.capabilities.refine !== true)) return;
      window.parent.postMessage({
        type: "peer-spec/pointer-mode", mode: mode,
        path: latest.document.path, revision: latest.document.revision,
      }, "*");
    },

    /** Inserts a source passage ({start_utf16, end_utf16}) into the open chat composer. */
    reference: function (selection) {
      return selectionAction("reference", selection);
    },

    /** Opens an unsent agent draft anchored to the source passage ({start_utf16, end_utf16}). */
    refine: function (selection) {
      return selectionAction("refine", selection);
    },

    /**
     * Keeps `state` (JSON, at most 256 KiB) for the document shown until the app
     * quits; that document's later loads return it as `viewState`. Replaces what
     * was kept before. Does nothing before the first load.
     */
    saveViewState: function (state) {
      if (latest === null) return;
      window.parent.postMessage(
        { type: "peer-spec/view-state", path: latest.document.path, state: state === undefined ? null : state },
        "*",
      );
    },

    /**
     * Saves `preferences` (a plain JSON object, at most 16 KiB) for this
     * extension: shared by all its documents and windows, kept across restarts
     * and removed when it is uninstalled. Every later load returns them as
     * `preferences`.
     */
    savePreferences: function (preferences) {
      if (!isPlainObject(preferences)) throw new TypeError("savePreferences needs a plain object");
      window.parent.postMessage({ type: "peer-spec/preferences", preferences: preferences }, "*");
    },

    /**
     * Asks the extension's program to answer `method` (lowercase letters,
     * digits, ".", "-" and "_") with `params` (JSON, at most 1 MiB) about
     * the document shown. Needs `requests = true` on the viewer in plugin.toml.
     * Resolves with the program's result; rejects with an Error whose message
     * says why there is none. At most 4 requests wait at once.
     */
    request: function (method, params) {
      return new Promise(function (resolve, reject) {
        var id = String(nextRequestId++);
        pending[id] = { resolve: resolve, reject: reject };
        window.parent.postMessage(
          { type: "peer-spec/request", id: id, method: method, params: params === undefined ? null : params },
          "*",
        );
      });
    },
  };

  // targetOrigin "*" is required: the parent cannot be addressed by origin from an opaque origin.
  window.parent.postMessage({ type: "peer-spec/ready" }, "*");
})();

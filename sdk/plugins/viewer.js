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
 *      viewState, preferences, fullScreen, asks};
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
 *      uninstalled) and returns it as preferences in every load;
 *   8. sends PeerSpecViewer.ask(selection, text, options) as a "peer-spec/selection"
 *      with action "ask", text and conversation: the host sends the request to the
 *      person's own agent in the background and answers {discussion, conversation:
 *      "continued" | "started"}. It then posts {type: "peer-spec/agent", discussion,
 *      state, result, undo} whenever the state of a discussion the viewer asked in on
 *      the document changes, and state "closed" once it is no longer listed (resolved,
 *      deleted or older than the listed ones), which drops it from asks (onAgent
 *      callbacks; every load lists them as asks);
 *   9. sends PeerSpecViewer.openDiscussion(discussion) as
 *      {type: "peer-spec/open-discussion", discussion} and
 *      PeerSpecViewer.decide(discussion, "keep" | "discard" | "undo") as
 *      {type: "peer-spec/decision", id, discussion, decision};
 *  10. sends PeerSpecViewer.setFullScreen(on) as {type: "peer-spec/full-screen", on, path};
 *      the host decides and posts {type: "peer-spec/full-screen", on} when it changes
 *      (onFullScreen callbacks; every load carries it as fullScreen). Keys pressed in
 *      the frame never reach the host: a viewer that offers full screen handles F11
 *      (Ctrl+Cmd+F on macOS) and Escape itself and calls setFullScreen.
 *  11. sends PeerSpecViewer.edit(method, params) as {type: "peer-spec/edit", id,
 *      revision, method, params}: the extension's program answers {source, changed,
 *      summary?} and the host writes a changed source as the person's own change,
 *      answering {changed, change, summary}; PeerSpecViewer.undoEdit(change) sends
 *      {type: "peer-spec/undo-edit", id, path, change} and is answered null.
 *  12. sends selection action "compose" for a host-reviewed unsent draft, and
 *      version-checked private-state reads and writes with the current document scope.
 *      A separate import frame receives only peer-spec/import and can suggest a preview
 *      or cancel. Only the host can approve the reviewed document for writing.
 * Every other message is ignored. The host sends a load message again for each
 * new revision or appearance, so callbacks must be able to redraw; full screen and
 * the agent's states arrive without a load.
 */
(function () {
  "use strict";

  var callbacks = [];
  var importCallbacks = [];
  var currentImport = null;
  var importSession = null;
  var privateState = null;
  var agentCallbacks = [];
  var fullScreenCallbacks = [];
  var latest = null;
  // Requests waiting for their response, by id.
  var pending = {};
  // The page prefix keeps a reloaded page from taking a response meant for the page before it.
  var requestPrefix = Date.now().toString(36) + Math.random().toString(36).slice(2, 8) + "-";
  var nextRequestId = 1;
  var noCapabilities = { reference: false, refine: false, refineContext: false, ask: false, askContext: false, fullScreen: false, edit: false, revealArtifact: false };
  var unavailable = {
    openLink: "This view cannot open external links.",
    reference: "Open a discussion or draft before referencing this element in chat.",
    refine: "This document cannot start an agent draft right now.",
    compose: "This document cannot prepare an unsent draft right now.",
    ask: "Your agent can’t be asked from this document right now.",
    edit: "This viewer can’t change the document right now.",
  };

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

  function isAgentAsk(ask) {
    return ask !== null && typeof ask === "object" && typeof ask.discussion === "string" && typeof ask.state === "string";
  }

  function agentAsk(data) {
    return {
      discussion: data.discussion,
      state: data.state,
      result: isPlainObject(data.result) ? data.result : null,
      undo: data.undo === true,
    };
  }

  // Bind writes to the document that requested the handle. A delayed save after navigation
  // must never inherit the identity of a different file with the same name or contents.
  function localState(scope) {
    if (typeof scope !== "string" || !scope) return null;
    if (privateState && privateState.scope === scope) return privateState;
    return Object.freeze({
      scope: scope,
      read: function () {
        return exchange({ type: "peer-spec/private-state", action: "read", scope: scope });
      },
      readFile: function (digest) {
        return exchange({ type: "peer-spec/private-state", action: "readFile", scope: scope, digest: digest });
      },
      saveFile: function (digest, bytes) {
        return exchange({ type: "peer-spec/private-state", action: "saveFile", scope: scope, digest: digest, bytes: bytes });
      },
      autosave: function (value) {
        if (!isPlainObject(value)) return Promise.reject(new TypeError("Pass a complete JSON object to autosave."));
        return exchange({ type: "peer-spec/private-state", action: "autosave", scope: scope, value: value });
      },
      save: function (expected, value) {
        if ((expected !== null && (typeof expected !== "string" || !expected)) ||
            (value !== null && !isPlainObject(value))) {
          return Promise.reject(new TypeError("Pass the last version and a JSON object or null."));
        }
        return exchange({ type: "peer-spec/private-state", action: "save", scope: scope, expected: expected, value: value });
      },
    });
  }

  window.addEventListener("keydown", function (event) {
    if (importSession !== null && event.key === "Escape" && !event.defaultPrevented && !event.isComposing) {
      window.parent.postMessage({ type: "peer-spec/import-cancel", session: importSession }, "*");
    }
  });

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    var data = event.data;
    if (data && data.type === "peer-spec/import" && data.version === 1 &&
        latest === null && currentImport === null && typeof data.title === "string" &&
        typeof data.session === "string" && data.session.length > 0 &&
        (data.source === null || typeof data.source === "string") &&
        Number.isSafeInteger(data.maxBytes) && data.maxBytes > 0 &&
        (data.appearance === "light" || data.appearance === "dark")) {
      importSession = data.session;
      currentImport = { title: data.title, source: data.source, maxBytes: data.maxBytes, appearance: data.appearance };
      document.documentElement.dataset.appearance = data.appearance;
      importCallbacks.forEach(function (callback) { callback(currentImport); });
      return;
    }
    if (isResponse(data)) {
      var waiting = pending[data.id];
      delete pending[data.id];
      var error = data.error;
      if (error !== null && typeof error === "object") {
        waiting.reject(new Error(typeof error.message === "string" ? error.message : "The request failed."));
      } else {
        waiting.resolve(data.result);
      }
      return;
    }
    if (data !== null && typeof data === "object" && data.type === "peer-spec/agent" && isAgentAsk(data)) {
      var ask = agentAsk(data);
      if (latest !== null) {
        var others = latest.asks.filter(function (known) {
          return known.discussion !== ask.discussion;
        });
        // A closed discussion leaves the list; any other state puts it first.
        latest.asks = ask.state === "closed" ? others : [ask].concat(others);
      }
      agentCallbacks.forEach(function (callback) {
        callback(ask);
      });
      return;
    }
    if (data !== null && typeof data === "object" && data.type === "peer-spec/full-screen" && typeof data.on === "boolean") {
      var on = data.on;
      if (latest !== null) latest.fullScreen = on;
      fullScreenCallbacks.forEach(function (callback) {
        callback(on);
      });
      return;
    }
    if (currentImport !== null || !isLoad(data)) return;
    privateState = data.capabilities && data.capabilities.privateState === true ? localState(data.privateStateScope) : null;
    latest = {
      document: data.document,
      appearance: data.appearance,
      capabilities: data.capabilities || noCapabilities,
      privateState: privateState,
      pointerMode: data.pointerMode === "own_agent" ? "own_agent" : null,
      viewState: data.viewState === undefined ? null : data.viewState,
      preferences: isPlainObject(data.preferences) ? data.preferences : null,
      fullScreen: data.fullScreen === true,
      asks: Array.isArray(data.asks) ? data.asks.filter(isAgentAsk).map(agentAsk) : [],
    };
    document.documentElement.dataset.appearance = latest.appearance;
    callbacks.forEach(function (callback) {
      callback(latest);
    });
  });

  /** Posts `message` with a new id and settles the promise with the host's response. */
  function exchange(message) {
    return new Promise(function (resolve, reject) {
      var id = requestPrefix + nextRequestId++;
      pending[id] = { resolve: resolve, reject: reject };
      message.id = id;
      try {
        window.parent.postMessage(message, "*");
      } catch (error) {
        delete pending[id];
        reject(error);
      }
    });
  }

  /** Requests a source action; extras carry human ask text and optional retained private context. */
  function selectionAction(action, selection, extra) {
    if (latest === null || latest.capabilities[action] !== true) {
      return Promise.reject(new Error(unavailable[action]));
    }
    var message = {
      type: "peer-spec/selection", action: action,
      path: latest.document.path, revision: latest.document.revision, selection: selection,
    };
    if (extra) {
      if (extra.draft !== undefined) message.draft = extra.draft;
      if (extra.text !== undefined) message.text = extra.text;
      if (extra.conversation !== undefined) message.conversation = extra.conversation;
      if (extra.context !== undefined) message.context = extra.context;
    }
    return exchange(message);
  }

  /** Both sent requests and unsent drafts must retain private context or refuse explicitly. */
  function contextError(context, capability) {
    if (context === undefined) return null;
    if (!latest || latest.capabilities[capability] !== true) {
      return new Error("This host cannot retain separate agent context. Update Peer Spec to use this selection.");
    }
    if (!isPlainObject(context) || typeof context.label !== "string" || !context.label.trim() || Array.from(context.label).length > 160 ||
        typeof context.instructions !== "string" || !context.instructions.trim() || new TextEncoder().encode(context.instructions).length > 16 * 1024) {
      return new Error("Agent context needs a readable label (at most 160 characters) and instructions (at most 16 KiB).");
    }
    return null;
  }

  function postImportPreview(result) {
    window.parent.postMessage({ type: "peer-spec/import-preview", session: importSession, result: result }, "*");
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

    /** Only the separate, user-opened import dialog sends this event. */
    onImport: function (callback) {
      if (typeof callback !== "function") throw new TypeError("onImport needs a function");
      importCallbacks.push(callback);
      if (currentImport !== null) callback(currentImport);
    },

    /** Offers a complete result for review, or withdraws it. Never writes to a project. */
    prepareImport: function (result) {
      if (currentImport === null) throw new Error("Open the import action from the project menu.");
      if (result === null) return postImportPreview(null);
      try {
        if (!isPlainObject(result)) throw new TypeError("Pass an import preview or null.");
        var source = result.source;
        var summary = result.summary;
        var files = result.files;
        if (typeof source !== "string" || new TextEncoder().encode(source).length > currentImport.maxBytes ||
            typeof summary !== "string" || !summary.trim() || summary.length > 512) {
          throw new Error("Prepare a bounded source document and a short import summary.");
        }
        var preview = { source: source, summary: summary };
        if (files !== undefined) {
          if (!Array.isArray(files)) throw new TypeError("Pass an array of files.");
          preview.files = files.map(function (file) {
            return { digest: file.digest, bytes: file.bytes };
          });
        }
        postImportPreview(preview);
      } catch (error) {
        // A failed structured clone leaves the previous preview active in the host.
        postImportPreview(null);
        throw error;
      }
    },

    /** Reveals only an opaque id through the host's fixed installed-program resolver. */
    revealArtifact: function (id) {
      if (latest === null || latest.capabilities.revealArtifact !== true) {
        return Promise.reject(new Error("This viewer cannot reveal artifacts. Update Peer Spec if the host does not support it."));
      }
      if (typeof id !== "string" || !/^[A-Za-z0-9_-]{1,128}$/.test(id)) {
        return Promise.reject(new Error("Reveal needs a valid artifact id, not a file path."));
      }
      return exchange({ type: "peer-spec/reveal-artifact", artifactId: id }).then(function () {});
    },

    /** Requests agent pointing or leaves it; the host confirms the mode through the next load. */
    setPointerMode: function (mode) {
      if (mode !== null && mode !== "own_agent") throw new TypeError("Unsupported pointer mode");
      if (latest === null) return;
      if (mode !== null && latest.capabilities.refine !== true && latest.capabilities.compose !== true) return;
      window.parent.postMessage({
        type: "peer-spec/pointer-mode", mode: mode,
        path: latest.document.path, revision: latest.document.revision,
      }, "*");
    },

    /** The host shows the selected HTTPS address and asks before opening it. */
    openLink: function (selection) {
      return selectionAction("openLink", selection);
    },

    /** Inserts a source passage ({start_utf16, end_utf16}) into the open chat composer. */
    reference: function (selection) {
      return selectionAction("reference", selection);
    },

    /** Opens an unsent agent draft anchored to the source passage ({start_utf16, end_utf16}). */
    refine: function (selection, options) {
      var context = options && options.context;
      var error = contextError(context, "refineContext");
      if (error) return Promise.reject(error);
      return selectionAction("refine", selection, context === undefined ? undefined : { context: context });
    },

    /** The host shows a review before opening a composer. This action cannot post a message. */
    compose: function (selection, draft) {
      if (!latest || latest.capabilities.compose !== true) return Promise.reject(new Error(unavailable.compose));
      if (!isPlainObject(draft) || (draft.recipient !== "agent" && draft.recipient !== "peers") ||
          typeof draft.message !== "string" || !draft.message.trim() || draft.message.includes("\0") ||
          new TextEncoder().encode(draft.message).length > 16 * 1024) {
        return Promise.reject(new Error("Choose a recipient and a message of at most 16 KiB."));
      }
      var images = draft.images === undefined ? [] : draft.images;
      if (!Array.isArray(images) || images.length > 10 || images.some(function (image) {
        return !(image instanceof Blob) || image.type !== "image/jpeg" && image.type !== "image/png" ||
          !image.size || image.size > 2 * 1024 * 1024;
      }) || images.reduce(function (size, image) { return size + image.size; }, 0) > 6 * 1024 * 1024) {
        return Promise.reject(new Error("Use up to ten JPEG or PNG images, at most 2 MiB each and 6 MiB together."));
      }
      if (draft.recipient === "peers") {
        var mode = latest.capabilities.peerDraft;
        if (draft.context !== undefined || !(mode === "images" || mode === "text" && !images.length)) {
          return Promise.reject(new Error("This discussion cannot share that draft. Keep context private and check attachment permissions."));
        }
      }
      if (draft.recipient === "agent" && !draft.context) {
        return Promise.reject(new Error("An agent draft needs context for review."));
      }
      var error = contextError(draft.context, "refineContext");
      if (error) return Promise.reject(error);
      return selectionAction("compose", selection, {
        draft: { recipient: draft.recipient, message: draft.message, images: images },
        context: draft.context,
      });
    },

    /**
     * Sends `text` (the person's request, at most 4000 characters) about the source
     * passage ({start_utf16, end_utf16}) to the person's own agent in the background;
     * no composer or panel opens. `options.conversation` is "continue" (the default:
     * the viewer's ongoing discussion of this document, or a new one when there is
     * none) or "new". Resolves with {discussion, conversation: "continued" | "started"};
     * rejects with an Error that says why nothing was sent. Needs capabilities.ask.
     */
    ask: function (selection, text, options) {
      var conversation = options && options.conversation === "new" ? "new" : "continue";
      var context = options && options.context;
      var error = contextError(context, "askContext");
      if (error) return Promise.reject(error);
      return selectionAction("ask", selection, { text: text, conversation: conversation, context: context });
    },

    /**
     * Registers a callback for each state change of a discussion the viewer asked in
     * on the document: {discussion, state: "cooking" | "done" | "failed" | "stopped",
     * result: null | {state, otherFiles}, undo}, or state "closed" (result null, undo
     * false) once the discussion is no longer listed. The load's `asks` lists the open
     * ones, newest first.
     */
    onAgent: function (callback) {
      if (typeof callback !== "function") throw new TypeError("onAgent needs a function");
      agentCallbacks.push(callback);
    },

    /** Shows a discussion the viewer asked in, in the Discussions panel. */
    openDiscussion: function (discussion) {
      if (typeof discussion !== "string" || discussion === "") throw new TypeError("openDiscussion needs a discussion id");
      window.parent.postMessage({ type: "peer-spec/open-discussion", discussion: discussion }, "*");
    },

    /**
     * Keeps or discards the change a discussion the viewer asked in waits with
     * (result "ready"), or undoes the one in the files ("applied" or "kept"). Resolves
     * when it is done; rejects with an Error that says why not (for example: open the
     * discussion to review a change of several files).
     */
    decide: function (discussion, decision) {
      return exchange({ type: "peer-spec/decision", discussion: discussion, decision: decision });
    },

    /**
     * Asks the host to show the viewer full screen, or to leave it; onFullScreen
     * callbacks hear what the host decided. Does nothing without capabilities.fullScreen.
     */
    setFullScreen: function (on) {
      if (typeof on !== "boolean") throw new TypeError("setFullScreen needs true or false");
      if (latest === null || latest.capabilities.fullScreen !== true) return;
      window.parent.postMessage({ type: "peer-spec/full-screen", on: on, path: latest.document.path }, "*");
    },

    /** Registers a callback for each change of full screen, called with true or false. */
    onFullScreen: function (callback) {
      if (typeof callback !== "function") throw new TypeError("onFullScreen needs a function");
      fullScreenCallbacks.push(callback);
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
      return exchange({ type: "peer-spec/request", method: method, params: params === undefined ? null : params });
    },

    /**
     * Changes the document shown as the person's own change, at once and with
     * no agent turn: the extension's program answers `method` with `params`
     * (the same rules and limits as request) about the document with
     * {source, changed, summary?}, and a changed source is written in local
     * history. Resolves with {changed, change, summary}: `change` is the
     * history entry for undoEdit, or null when nothing changed; a new load
     * with the new revision follows. Rejects with an Error that says why
     * nothing was written (for example the document changed). Needs
     * capabilities.edit.
     */
    edit: function (method, params) {
      if (latest === null || latest.capabilities.edit !== true) {
        return Promise.reject(new Error(unavailable.edit));
      }
      return exchange({
        type: "peer-spec/edit", revision: latest.document.revision,
        method: method, params: params === undefined ? null : params,
      });
    },

    /**
     * Undoes the own change `change` (from edit's answer) of the document
     * shown, as Undo in the app does. Resolves with null; rejects with an
     * Error that says why not (for example the document changed since, or
     * another document is shown now).
     */
    undoEdit: function (change) {
      if (typeof change !== "number") throw new TypeError("undoEdit needs a change from edit");
      if (latest === null || latest.capabilities.edit !== true) return Promise.reject(new Error(unavailable.edit));
      return exchange({ type: "peer-spec/undo-edit", path: latest.document.path, change: change });
    },
  };

  // targetOrigin "*" is required: the parent cannot be addressed by origin from an opaque origin.
  window.parent.postMessage({ type: "peer-spec/ready" }, "*");
})();

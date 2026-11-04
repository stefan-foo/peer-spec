// Draws the top-level keys of a .hello.json file as small cards. A card can be selected and the
// person's request about it sent to their own agent in the background (PeerSpecViewer.ask); a chip
// shows the agent's state, opens the discussion and offers Undo. Full screen comes from the toolbar,
// F11 (Ctrl+Cmd+F on macOS) and Escape.
(function () {
  "use strict";

  var root = document.getElementById("root");
  var bar = document.getElementById("bar");
  var askText = document.getElementById("ask-text");
  var askButton = document.getElementById("ask");
  var askNewButton = document.getElementById("ask-new");
  var askStatus = document.getElementById("ask-status");
  var chip = document.getElementById("agent-chip");
  var undoButton = document.getElementById("undo");
  var fullScreenButton = document.getElementById("full-screen");

  var source = "";
  var capabilities = { ask: false, fullScreen: false };
  var fullScreen = false;
  // The selected card's key and the discussion the last request went to.
  var selected = null;
  var discussion = null;
  var asks = [];

  function element(tag, className, text) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function describe(value) {
    if (typeof value === "string") return value;
    if (value !== null && typeof value === "object") return JSON.stringify(value, null, 2);
    return String(value);
  }

  /** The UTF-16 range of `"key"` in the source, the passage a request is about. */
  function rangeOf(key) {
    var quoted = JSON.stringify(key);
    var start = source.indexOf(quoted);
    return start < 0 ? null : { start_utf16: start, end_utf16: start + quoted.length };
  }

  function draw() {
    root.replaceChildren();
    var parsed;
    try {
      parsed = JSON.parse(source);
    } catch (error) {
      var problem = element("div", "error");
      problem.setAttribute("role", "alert");
      problem.appendChild(element("strong", "", "This file is not valid JSON"));
      problem.appendChild(element("p", "", error.message));
      root.appendChild(problem);
      return;
    }
    if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) {
      root.appendChild(element("p", "ps-muted", "Expected a JSON object; showing the value as text."));
      root.appendChild(element("pre", "ps-card", describe(parsed)));
      return;
    }
    var keys = Object.keys(parsed);
    if (keys.length === 0) {
      root.appendChild(element("p", "ps-muted", "The object has no keys."));
      return;
    }
    if (selected !== null && keys.indexOf(selected) < 0) selected = null;
    var grid = element("div", "grid");
    keys.forEach(function (key) {
      var card = element("section", "ps-card card");
      card.tabIndex = 0;
      card.setAttribute("role", "button");
      card.setAttribute("aria-pressed", String(key === selected));
      card.dataset.key = key;
      card.appendChild(element("h2", "", key));
      card.appendChild(element("pre", "", describe(parsed[key])));
      var choose = function () {
        selected = selected === key ? null : key;
        draw();
        drawBar();
      };
      card.addEventListener("click", choose);
      card.addEventListener("keydown", function (event) {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          choose();
        }
      });
      grid.appendChild(card);
    });
    root.appendChild(grid);
  }

  var stateText = { cooking: "Cooking", done: "Done", failed: "Failed", stopped: "Stopped" };
  var resultText = { ready: "Ready", applied: "Applied", kept: "Kept", discarded: "Discarded", undone: "Undone" };

  function drawBar() {
    bar.hidden = !capabilities.ask && !capabilities.fullScreen;
    var canAsk = capabilities.ask === true && selected !== null && askText.value.trim() !== "";
    askText.disabled = capabilities.ask !== true;
    askButton.disabled = !canAsk;
    askNewButton.disabled = !canAsk;
    var shown = null;
    asks.forEach(function (ask) {
      if (ask.discussion === discussion) shown = ask;
    });
    if (shown === null && discussion === null && asks.length > 0) shown = asks[0];
    chip.hidden = shown === null;
    undoButton.hidden = shown === null || !shown.undo;
    if (shown !== null) {
      chip.textContent =
        shown.state === "done" && shown.result !== null ? resultText[shown.result.state] : stateText[shown.state];
      chip.dataset.state = shown.state;
      chip.dataset.discussion = shown.discussion;
    }
    fullScreenButton.hidden = capabilities.fullScreen !== true;
    fullScreenButton.textContent = fullScreen ? "Exit full screen" : "Full screen";
    fullScreenButton.setAttribute("aria-pressed", String(fullScreen));
  }

  function ask(conversation) {
    var range = selected === null ? null : rangeOf(selected);
    if (range === null) return;
    askStatus.textContent = "Sending…";
    PeerSpecViewer.ask(range, askText.value, { conversation: conversation }).then(
      function (receipt) {
        discussion = receipt.discussion;
        askStatus.textContent = receipt.conversation === "continued" ? "Sent to the discussion" : "Sent in a new discussion";
        askText.value = "";
        drawBar();
      },
      function (error) {
        askStatus.textContent = error.message;
      },
    );
  }

  askText.addEventListener("input", drawBar);
  askButton.addEventListener("click", function () {
    ask("continue");
  });
  askNewButton.addEventListener("click", function () {
    ask("new");
  });
  chip.addEventListener("click", function () {
    if (chip.dataset.discussion) PeerSpecViewer.openDiscussion(chip.dataset.discussion);
  });
  undoButton.addEventListener("click", function () {
    if (!chip.dataset.discussion) return;
    PeerSpecViewer.decide(chip.dataset.discussion, "undo").then(
      function () {
        askStatus.textContent = "Undone";
      },
      function (error) {
        askStatus.textContent = error.message;
      },
    );
  });
  fullScreenButton.addEventListener("click", function () {
    PeerSpecViewer.setFullScreen(!fullScreen);
  });
  // Keys pressed in the frame never reach Peer Spec, so the viewer handles full screen's own keys.
  window.addEventListener("keydown", function (event) {
    if (!capabilities.fullScreen || event.defaultPrevented) return;
    var toggle = event.key === "F11" || (event.ctrlKey && event.metaKey && event.key.toLowerCase() === "f");
    if (toggle) {
      event.preventDefault();
      PeerSpecViewer.setFullScreen(!fullScreen);
    } else if (event.key === "Escape" && fullScreen) {
      event.preventDefault();
      PeerSpecViewer.setFullScreen(false);
    }
  });

  PeerSpecViewer.onLoad(function (load) {
    source = load.document.source;
    capabilities = load.capabilities;
    fullScreen = load.fullScreen;
    asks = load.asks;
    draw();
    drawBar();
  });
  PeerSpecViewer.onAgent(function (update) {
    asks = [update].concat(asks.filter(function (known) {
      return known.discussion !== update.discussion;
    }));
    drawBar();
  });
  PeerSpecViewer.onFullScreen(function (on) {
    fullScreen = on;
    drawBar();
  });
})();

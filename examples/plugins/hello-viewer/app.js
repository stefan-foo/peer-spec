// Draws the top-level keys of a .hello.json file as small cards.
(function () {
  "use strict";

  var root = document.getElementById("root");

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

  function draw(source) {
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
    var grid = element("div", "grid");
    keys.forEach(function (key) {
      var card = element("section", "ps-card card");
      card.appendChild(element("h2", "", key));
      card.appendChild(element("pre", "", describe(parsed[key])));
      grid.appendChild(card);
    });
    root.appendChild(grid);
  }

  PeerSpecViewer.onLoad(function (load) {
    draw(load.document.source);
  });
})();

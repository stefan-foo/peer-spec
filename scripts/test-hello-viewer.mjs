import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import assert from "node:assert/strict";
import test from "node:test";

const require = createRequire(new URL("../desktop/package.json", import.meta.url));
const { Window } = await import(pathToFileURL(require.resolve("happy-dom")).href);
const viewer = new URL("../examples/plugins/hello-viewer/", import.meta.url);

function mount(t) {
  const window = new Window({ settings: { disableJavaScriptFileLoading: true, disableCSSFileLoading: true } });
  t.after(() => window.happyDOM.close());
  const document = window.document;
  document.write(readFileSync(new URL("viewer.html", viewer), "utf8").replace(/<script[\s\S]*?<\/script>/g, ""));
  let load;
  const requests = [];
  window.PeerSpecViewer = {
    onLoad(callback) { load = callback; }, onAgent() {}, onFullScreen() {},
    async ask(range) {
      requests.push(range);
      return { discussion: "test", conversation: "new" };
    },
  };
  window.eval(readFileSync(new URL("app.js", viewer), "utf8"));
  return {
    load(source) { load({ document: { source }, capabilities: { ask: true }, asks: [] }); },
    select(key) { [...document.querySelectorAll(".card")].find((card) => card.dataset.key === key).click(); },
    type() {
      const field = document.getElementById("ask-text");
      field.value = "Explain this card";
      field.dispatchEvent(new window.Event("input"));
    },
    ask: document.getElementById("ask"), requests,
  };
}

test("Ask anchors the selected top-level property to its exact saved spelling", (t) => {
  const view = mount(t);
  const source = String.raw`{"label":"🎯","alias":"b","nested":[{"b":"[{}]","brace":"\"}"}],"b":1,"\u0062":2}`;
  view.load(source);
  view.select("b");
  view.type();
  view.ask.click();
  assert.equal(view.requests.length, 1);
  const range = view.requests[0];
  const key = String.raw`"\u0062"`;
  assert.equal(range.start_utf16, source.indexOf(key));
  assert.equal(range.end_utf16, source.indexOf(key) + key.length);
});

test("a changed source with no selected card disables Ask and keeps the typed request", (t) => {
  const view = mount(t);
  for (const replacement of ["{}", "[1]", '{"b":']) {
    view.load('{"b":1}');
    view.select("b");
    view.type();
    view.load(replacement);
    assert.equal(view.ask.disabled, true);
    view.load('{"b":1}');
    assert.equal(view.ask.disabled, true);
    view.select("b");
    assert.equal(view.ask.disabled, false);
    view.select("b");
  }
});

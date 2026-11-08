import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../crates/peer-spec-desktop/src/design_capture/surface.js", import.meta.url), "utf8");

test("a resize while decoding cannot attach pixels under another viewport's geometry", async () => {
  let decoded;
  let closed = false;
  const world = {
    innerWidth: 1000, innerHeight: 800, devicePixelRatio: 1.25,
    atob, Uint8Array, Blob,
    createImageBitmap: () => new Promise((resolve) => { decoded = resolve; }),
  };
  const capture = runInNewContext(`(${source})`, world);
  const pending = capture("", { width: 1000, height: 800, deviceScale: 1.25 });
  world.innerWidth = 500;
  decoded({ close: () => { closed = true; } });
  await assert.rejects(pending, /window changed size during capture/);
  assert.equal(closed, true);
});

test("a changed viewport is refused before decoding a stale screenshot", async () => {
  let decoded = false;
  const capture = runInNewContext(`(${source})`, {
    innerWidth: 1000, innerHeight: 800, devicePixelRatio: 2,
    createImageBitmap: () => { decoded = true; },
  });
  await assert.rejects(capture("", { width: 1000, height: 800, deviceScale: 1.25 }), /window changed size/);
  assert.equal(decoded, false);
});

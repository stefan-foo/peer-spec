import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

const read = path => readFile(new URL(path, import.meta.url), "utf8");
const page = await read("../website/workbench.html");

test("the Undo example quotes the repository requirement", async () => {
  const requirements = await read("../.specs/SPEC-035-agent-access-and-tools/requirements.md");
  const quote = page.match(/<blockquote><p>“([^”]+)”<\/p><\/blockquote>/)?.[1];
  assert.ok(quote, "the reader can see the requirement");
  assert.ok(requirements.includes(quote), "the excerpt matches the source specification");
});

test("the homepage and original tour bookmarks land on the corresponding examples", async () => {
  const home = await read("../website/index.html");
  const redirects = await read("../website/home-links.js");
  assert.ok(home.includes('href="workbench.html#example-undo"'));
  for (const anchor of ["workbench", "example-undo", "example-passage"]) {
    assert.ok(redirects.includes('"workbench.html#' + anchor + '"'));
    assert.ok(page.includes('id="' + anchor + '"'));
  }
});

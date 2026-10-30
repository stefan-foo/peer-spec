import assert from "node:assert/strict";
import { test } from "node:test";
import { parseManifest, validateManifest } from "./package.mjs";

const viewer = `schema_version = 1
id = "flow"
name = "Flow"
version = "1.0.0"
publisher = "Tests"
kind = "view"
[[contributes.viewers]]
suffix = ".demo.yaml"
entry = "viewer.html"
`;
const command = `[[contributes.commands]]
name = "design"
description = "Design a flow"
instructions = "Inspect the requested model and validate changes."
`;
const validate = (text) => validateManifest(parseManifest(text), ["viewer.html"]);

test("view-only extension commands retain explicit workflows and old manifests remain valid", () => {
  assert.deepEqual(validate(viewer).commands, []);
  assert.equal(validate(viewer + command).commands[0].name, "design");
  assert.equal(validate(viewer + command).program, null);
});

test("command identity, instructions and unknown fields are checked before packaging", () => {
  assert.throws(() => validate(viewer + command + command), /declared twice/);
  assert.throws(() => validate(viewer + command.replace('name = "design"', 'name = "/design"')), /commands.name/);
  assert.throws(() => validate(viewer + command.replace('instructions = "Inspect the requested model and validate changes."', 'instructions = ""')), /non-empty string/);
  assert.throws(() => validate(viewer + command + 'unknown = "value"\n'), /unknown key/);
});

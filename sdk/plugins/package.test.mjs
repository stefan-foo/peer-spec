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
const validate = (text) => validateManifest(parseManifest(text), ["viewer.html", "import.html"]);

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

const program =
  viewer.replace('kind = "view"', 'kind = "program"') +
  '[program]\nwindows-x86_64 = "flow.exe"\nmacos-aarch64 = "flow"\nlinux-x86_64 = "flow"\n';
const validateProgram = (text) => validateManifest(parseManifest(text), ["viewer.html", "flow.exe", "flow"]);
const withPreview = (methods) =>
  program.replace('entry = "viewer.html"\n', `entry = "viewer.html"\nrequests = true\npreview_methods = ${methods}\n`);

test("host-owned sessions and request images require explicit valid opt-ins", () => {
  const session = program.replace("[program]\n", '[program]\nrequest_mode = "session"\n');
  assert.doesNotThrow(() => validateProgram(session));
  assert.throws(() => validateProgram(session.replace('request_mode = "session"', 'request_mode = "detached"')), /request_mode/);
  assert.doesNotThrow(() => validate(viewer + 'request_snapshots = true\n'));
  assert.throws(() => validate(viewer + 'request_snapshots = "yes"\n'), /request_snapshots/);
});

test("artifact reveal needs an explicit boolean and program requests", () => {
  const opted = program.replace('entry = "viewer.html"\n', 'entry = "viewer.html"\nrequests = true\nreveal_artifacts = true\n');
  assert.doesNotThrow(() => validateProgram(opted));
  assert.throws(() => validateProgram(opted.replace('requests = true', 'requests = false')), /reveal_artifacts.*needs requests/);
  assert.throws(() => validateProgram(opted.replace('reveal_artifacts = true', 'reveal_artifacts = "yes"')), /reveal_artifacts.*true or false/);
  assert.throws(() => validate(viewer + 'reveal_artifacts = true\n'), /reveal_artifacts.*needs requests/);
});

test("preview methods are read as a one-line array of valid, distinct request methods", () => {
  assert.deepEqual(validateProgram(withPreview('["analyze", "simulate"]')).viewers[0].previewMethods, ["analyze", "simulate"]);
  assert.deepEqual(validateProgram(withPreview("[]")).viewers[0].previewMethods, []);
  assert.deepEqual(validateProgram(program).viewers[0].previewMethods, []);
  assert.throws(() => validateProgram(withPreview('["Analyze"]')), /"Analyze" is not valid/);
  assert.throws(() => validateProgram(withPreview('["analyze", "analyze"]')), /named twice/);
  assert.throws(() => validateProgram(withPreview('"analyze"')), /must be an array of strings/);
  assert.throws(() => parseManifest(withPreview('["a",\n"b"]')), /array must be written on one line/);
  assert.throws(
    () => validateProgram(withPreview(`[${Array.from({ length: 17 }, (_, i) => `"m${i}"`).join(", ")}]`)),
    /more than 16/,
  );
  assert.throws(
    () => validateProgram(program.replace('entry = "viewer.html"\n', 'entry = "viewer.html"\npreview_methods = ["analyze"]\n')),
    /needs requests = true/,
  );
});

test("project importers can only address their own portable JSON file", () => {
  const manifest = viewer.replace(".demo.yaml", ".card.json") +
    'private_state = true\nimport_label = "Import cards"\nimport_file = "Index.card.json"\nimport_entry = "import.html"\n';
  assert.doesNotThrow(() => validate(manifest));
  assert.throws(() => validate(manifest + "request_snapshots = true\n"), /private_state/);
  assert.throws(() => validateProgram(program.replace("[program]", "private_state = true\n[program]")), /private_state/);
  for (const entry of ["viewer.html", "../other.html", "unknown.html"]) {
    assert.throws(() => validate(manifest.replace("import.html", entry)), /import_entry/);
  }
  for (const file of ["../x.card.json", "NUL.card.json", "one/two.card.json", "package.json", ".card.json"]) {
    assert.throws(() => validate(manifest.replace("Index.card.json", file)), /import_file/);
  }
  assert.throws(() => validate(manifest.replaceAll(".card.json", ".json")), /import_file/);
  assert.throws(() => validate(manifest.replace('import_label = "Import cards"', "")), /import_label/);
  assert.throws(() => validate(manifest.replace("private_state = true", 'private_state = "yes"')), /private_state/);
});

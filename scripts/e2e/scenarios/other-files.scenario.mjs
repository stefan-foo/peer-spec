// Files that are not Markdown: listed, shown as the macOS app shows them, and openable externally.

import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { chooseDocument, closeDocumentsPopover, listedDocuments, openDocumentsPopover } from "./documents-steps.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, selectedFileTab } from "./fixture-project.mjs";

export const name = "other-files";
export const description = "list and show non-Markdown files, Open in native app, and Open in editor with a saved editor that outlives the app";

/** A one-pixel PNG. */
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==", "base64");

function addOtherFiles(app) {
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  mkdirSync(join(folder, "assets"), { recursive: true });
  writeFileSync(join(folder, "diagram.png"), PNG);
  writeFileSync(join(folder, "config.json"), '{ "fixture": true }\n');
  writeFileSync(join(folder, "settings.yaml"), "fixture: true\n");
  // Not UTF-8 text: the core must still let the person open it by its association.
  writeFileSync(join(folder, "assets", "a b.pdf"), Buffer.from([0x25, 0x50, 0x44, 0x46, 0xff, 0x00, 0xfe]));
}

/** The file the editor stand-in runs, and where it records that it did. */
const EDITOR_SCRIPT = "an editor.txt";

/**
 * A stand-in editor: this Node, saved as the person's editor, runs the shown file as a script, which
 * records its process id and arguments and then stays up, so the scenario can tell the editor was
 * started with the exact path (spaces included), outlives the app, and end it by its id.
 */
function addEditorStandIn(app) {
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  const marker = join(app.runDirectory, "editor-marker.json");
  writeFileSync(
    join(folder, EDITOR_SCRIPT),
    `require("node:fs").writeFileSync(${JSON.stringify(marker)}, JSON.stringify({ pid: process.pid, argv: process.argv.slice(1) }));
setTimeout(() => {}, 120000);
`,
  );
  return marker;
}

/** Saves the stand-in as the editor the way the core stores it, for the next open. */
function chooseEditorStandIn(app) {
  writeFileSync(
    join(app.runDirectory, "data", "presentation.json"),
    JSON.stringify({ appearance: "system", external_application_path: process.execPath }),
  );
}

export async function run(app) {
  const { window } = app;
  addOtherFiles(app);
  const marker = addEditorStandIn(app);
  await addFixtureProject(app);
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await window.waitUntil("the document tabs", async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });

  // A text format shows its source, an image its picture; neither offers the native-app screen.
  await chooseDocument(window, "config.json");
  await window.waitUntil("config.json to show its source", () =>
    window.evaluate(`document.querySelector(".source-view")?.shadowRoot?.textContent?.includes("fixture") ?? false`),
  );
  await window.screenshot("01-source-text");
  await chooseDocument(window, "diagram.png");
  await window.waitForSelector("iframe.content-surface-frame");
  await window.screenshot("02-image");

  // The Documents pop-up lists the other files: those at the top level in the tree, the one in a
  // folder inside its folder, which is opened to show it.
  await openDocumentsPopover(window);
  let listed = await listedDocuments(window);
  const paths = () => listed.filter((row) => !row.recent).map((row) => row.path);
  for (const expected of ["config.json", "diagram.png", "settings.yaml", "assets"]) {
    if (!paths().includes(expected)) throw new StepFailure(`The Documents pop-up lists ${paths().join(" · ")}; "${expected}" is missing.`);
  }
  // Clicked in the page: a pop-up that has just opened may still be placing itself.
  await window.evaluate(`document.querySelector('.documents-popover .document-tree-row[title="assets"]').click()`);
  await window.waitUntil("the assets folder to open", async () => {
    listed = await listedDocuments(window);
    return paths().includes("assets/a b.pdf");
  });
  await window.screenshot("03-documents-popup");
  await closeDocumentsPopover(window);

  // A file the reader cannot preview says so and offers the native app and the file manager.
  await chooseDocument(window, "assets/a b.pdf");
  await window.waitForText("Peer Spec can’t preview this file.");
  const actions = await window.evaluate(`[...document.querySelectorAll(".native-app-actions button")].map((button) => ({ label: button.textContent, disabled: button.disabled }))`);
  const expectedActions = [
    { label: "Open in native app", disabled: false },
    { label: "Reveal in Explorer", disabled: false },
  ];
  if (JSON.stringify(actions) !== JSON.stringify(expectedActions)) {
    throw new StepFailure(`The file without a preview offers ${JSON.stringify(actions)}; expected ${JSON.stringify(expectedActions)}.`);
  }
  const shown = await window.evaluate(`document.querySelector(".unsupported-file h1")?.textContent ?? null`);
  if (shown !== "a b.pdf") throw new StepFailure(`The file without a preview is named ${JSON.stringify(shown)}.`);
  await window.screenshot("04-no-preview");
  // Showing the file launched nothing, and no failure sheet is up.
  if (await window.evaluate(`document.querySelector("dialog[open]") !== null`)) throw new StepFailure("Showing a file opened a dialog.");

  // Settings > General names the default application while no editor is chosen.
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.waitForText("Default application");
  await window.screenshot("05-settings-editor");
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));

  await checkSavedEditor(app, marker);
}

/** Open in editor starts the saved editor with the file's exact path, and the editor outlives the app. */
async function checkSavedEditor(app, marker) {
  const { window } = app;
  chooseEditorStandIn(app);
  await chooseDocument(window, EDITOR_SCRIPT);
  await window.waitUntil("the script to be the shown file", () =>
    window.evaluate(`document.querySelector(".unsupported-file h1")?.textContent === ${JSON.stringify(EDITOR_SCRIPT)}`),
  );
  await window.click('.document-bar button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  await window.waitUntil("Open in editor to be enabled", () =>
    window.evaluate(`[...document.querySelectorAll(".ps-menu-item")].find((item) => item.textContent.includes("Open in editor"))?.disabled === false`),
  );
  let pid = null;
  try {
    await window.clickByName("Open in editor", { role: "menuitem" });
    await window.waitUntil("the saved editor to start", () => existsSync(marker), { timeout: 15_000 });
    // The file is written in one call, but its content may land a moment after the name appears.
    await window.waitUntil("the editor to record its start", () => {
      try {
        pid = JSON.parse(readFileSync(marker, "utf8")).pid;
        return true;
      } catch {
        return false;
      }
    });
    const { argv } = JSON.parse(readFileSync(marker, "utf8"));
    // Compared from the project folder down: a packaged shell can report the run folder redirected.
    const expected = join("project", ".specs", FIXTURE_SPECIFICATION, EDITOR_SCRIPT);
    if (argv.length !== 1 || !argv[0].toLowerCase().endsWith(expected.toLowerCase())) {
      throw new StepFailure(`The editor was started with ${JSON.stringify(argv)}; expected only the path ending ${JSON.stringify(expected)}.`);
    }
    await window.screenshot("06-editor-started");
    // Quitting the app must not end a program the person opened.
    await app.quit();
    process.kill(pid, 0);
  } finally {
    if (pid !== null) {
      try {
        process.kill(pid);
      } catch {
        // Already gone: nothing to end.
      }
    }
  }
}

// Reviews both versions of a sample extension document in isolated viewer frames.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { fixtureSpecification, requestEdit } from "./agent-edit.mjs";
import { answerPackageDialog, closeSettings, DIALOG, openExtensions, PAGE, runPackager, switchSelector } from "./extension-steps.mjs";
import { REPOSITORY } from "../app.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";
import { changeCard, must, openDiscussion } from "./people-steps.mjs";

export const name = "review-extension-preview";
export const description =
  "Review a sample extension document in separate before and after frames, compare their contents, check read-only controls and verify that plain text has no preview.";

const DOCUMENT_NAME = "sample.hello.json";
const ROW = `${PAGE} .extension-row[data-extension-id="hello-viewer"]`;
const SWITCH = switchSelector(ROW, "Hello viewer");
const REVIEW = "dialog[open]";
const PANES = `${REVIEW} .extension-preview .extension-preview-pane`;
const FRAME = "iframe.plugin-viewer-frame";

/** The selector of the viewer frame in pane number `index` (1-based) of the preview. */
const paneFrame = (index) => `${PANES}:nth-child(${String(index)}) ${FRAME}`;

/** Chooses `label` in the review page's View group. */
async function chooseView(window, label) {
  await window.waitUntil(`${label} in View`, () =>
    window.evaluate(`(() => {
      const group = [...document.querySelectorAll(${JSON.stringify(`${REVIEW} [role="radiogroup"]`)})]
        .find((candidate) => candidate.getAttribute("aria-label")?.startsWith("View"));
      const radio = [...(group?.querySelectorAll('[role="radio"]') ?? [])].find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)});
      if (radio === undefined) return false;
      radio.click();
      return radio.getAttribute("aria-checked") === "true";
    })()`),
  );
}

/** The labels of the View group and the one that is checked. */
const viewChoices = (window) =>
  window.evaluate(`(() => {
    const group = [...document.querySelectorAll(${JSON.stringify(`${REVIEW} [role="radiogroup"]`)})]
      .find((candidate) => candidate.getAttribute("aria-label")?.startsWith("View"));
    const radios = [...(group?.querySelectorAll('[role="radio"]') ?? [])];
    return {
      labels: radios.map((radio) => radio.textContent.trim()),
      checked: radios.find((radio) => radio.getAttribute("aria-checked") === "true")?.textContent.trim() ?? null,
    };
  })()`);

/** Selects the file `path` in the review page's list. */
async function chooseFile(window, path) {
  await window.waitUntil(`${path} in the file list`, () =>
    window.evaluate(`(() => {
      const row = [...document.querySelectorAll(${JSON.stringify(`${REVIEW} [role="listbox"][aria-label="Changed files"] [role="option"]`)})]
        .find((candidate) => candidate.querySelector(".changed-file-name")?.dataset.path === ${JSON.stringify(path)});
      if (row === undefined) return false;
      row.click();
      return true;
    })()`),
  );
}

/** Reads the greeting drawn by the sample viewer from its own document revision. */
const greeting = (window, pane) => window.evaluateInFrame(paneFrame(pane), 'document.querySelector(".card[data-key=greeting] pre")?.textContent ?? ""');

/** Closes the review, changes the appearance (Settings cannot open over the review) and shows the model's Preview again. */
async function reopenPreview(window, appearance) {
  await window.press("Escape");
  await window.waitUntil("the review to close", () => window.evaluate(`document.querySelector(${JSON.stringify(REVIEW)}) === null`));
  await window.setAppearance(appearance);
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector(`${REVIEW} [role="listbox"][aria-label="Changed files"]`);
  await chooseFile(window, DOCUMENT_NAME);
  await chooseView(window, "Preview");
  await window.waitUntil("two viewer frames again", () => window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANES} ${FRAME}`)}).length === 2`));
  for (const pane of [1, 2]) {
    await window.waitUntil(`the greeting in pane ${String(pane)}`, () => greeting(window, pane), { timeout: 30_000 });
  }
}

export async function run(app) {
  const { window } = app;
  const archive = join(app.runDirectory, "hello-viewer.zip");
  runPackager([join(REPOSITORY, "sdk", "plugins", "package.mjs"), join(REPOSITORY, "examples", "plugins", "hello-viewer"), archive], "Packaging the sample viewer");
  const specificationFolder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  const original = JSON.stringify({ greeting: "Hello before" });
  const reworded = JSON.stringify({ greeting: "Hello after" });
  writeFileSync(join(specificationFolder, DOCUMENT_NAME), original);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // Install the sample viewer from its package.
  await openExtensions(window);
  await answerPackageDialog(window, archive);
  await window.clickByName("Install from file…", { role: "button" });
  await window.waitForSelector(`${DIALOG} .extension-install-facts`);
  await window.clickByName("Install", { role: "button" });
  await window.waitForSelector(SWITCH);
  await window.waitUntil("the install dialog to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  await window.chooseAppearance("Light");
  await closeSettings(window);

  // Change the greeting, add another document, and update a plain Markdown file.
  await installFakeProvider(app, "Updated the greeting and added a second document.", {
    workspaceSteps: [
      { write: { path: DOCUMENT_NAME, contents: reworded } },
      { write: { path: "second.hello.json", contents: original } },
      { write: { path: "requirements.md", contents: `${readFileSync(join(specificationFolder, "requirements.md"), "utf8")}\nPreviewed.\n` } },
    ],
  });
  const specification = await fixtureSpecification(window);
  const title = "Update the greeting";
  await requestEdit(window, specification.id, "Update the sample greeting and add a second document.", title);
  await openDiscussion(window, title);
  await window.waitUntil("the change card", () => changeCard(window), { timeout: 60_000 });
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector(`${REVIEW} [role="listbox"][aria-label="Changed files"]`);

  // The modified model: Preview is offered, the text diff is still first.
  await chooseFile(window, DOCUMENT_NAME);
  const choices = await window.waitUntil("the views of the model", async () => {
    const facts = await viewChoices(window);
    return facts.labels.includes("Preview") ? facts : null;
  });
  must(choices.labels.join() === "Preview,Changes,Before,After", `The model offers the views ${JSON.stringify(choices.labels)}.`);
  must(choices.checked === "Changes", `The review starts at ${JSON.stringify(choices.checked)}, not Changes.`);
  await window.screenshot("01-changes-first");

  await chooseView(window, "Preview");
  await window.waitUntil("two viewer frames", () => window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANES} ${FRAME}`)}).length === 2`));
  const labels = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANES} .extension-preview-label`)})].map((label) => label.textContent.trim()).join()`);
  must(labels === "Before,After", `The panes are labelled ${JSON.stringify(labels)}.`);
  const sandbox = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANES} ${FRAME}`)})].map((frame) => frame.getAttribute("sandbox")).join()`);
  must(sandbox === "allow-scripts,allow-scripts", `The preview frames' sandboxes are ${JSON.stringify(sandbox)}.`);
  for (const pane of [1, 2]) {
    await window.waitUntil(`the greeting in pane ${String(pane)}`, () => greeting(window, pane), { timeout: 30_000 });
  }
  await window.waitUntil("the original greeting", async () => (await greeting(window, 1)) === "Hello before");
  await window.waitUntil("the revised greeting", async () => (await greeting(window, 2)) === "Hello after");
  await window.screenshot("02-preview-light");

  // Review frames do not grant the viewer permission to start an agent request.
  must(await window.evaluateInFrame(paneFrame(2), 'document.querySelector("#ask-text")?.disabled === true'), "Agent requests must be disabled in preview.");

  await reopenPreview(window, "Dark");
  await window.screenshot("03-preview-dark");
  await reopenPreview(window, "Light");

  // Changes and Before are still the text views.
  await chooseView(window, "Changes");
  await window.waitForSelector(`${REVIEW} .change-diff`);
  must((await window.evaluate(`document.querySelectorAll(${JSON.stringify(`${REVIEW} .extension-preview`)}).length`)) === 0, "Changes still shows the preview.");

  // The added model shows its after side alone.
  await chooseFile(window, "second.hello.json");
  await chooseView(window, "Preview");
  await window.waitUntil("one viewer frame", () => window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANES} ${FRAME}`)}).length === 1`));
  must((await window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANES} .extension-preview-label`)}).length`)) === 0, "The one side is labelled.");
  await window.waitUntil("the greeting in the added document", async () => (await greeting(window, 1)) === "Hello before", { timeout: 30_000 });
  await window.screenshot("04-added-model");

  // A file no extension draws has no Preview.
  await chooseFile(window, "requirements.md");
  const plain = await viewChoices(window);
  must(!plain.labels.includes("Preview"), `requirements.md offers the views ${JSON.stringify(plain.labels)}.`);
  await window.press("Escape");
}

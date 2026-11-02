// Settings as a full-window page (SPEC-015 REQ-094, D5, D11, D12): it covers the whole window with
// its own title bar and Back, the workspace is inert underneath, search filters sections and rows,
// the reading size applies to the open document, and hiding models and levels in Models
// leaves a composer with plain text (SCN-303).

import { StepFailure } from "../window.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
} from "./fixture-project.mjs";

export const name = "settings-page";
export const description =
  "open Settings as a full page with Back, search sections and rows, apply the reading size to the open document, and hide models in the Models page until a composer reads plain text";

const VIEW = ".settings-view";
const SEARCH = `${VIEW} input[type=search]`;

/** The titles of the section list, in order. */
const sectionTitles = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${VIEW} .settings-nav-title`)})].map((title) => title.textContent)`);

/** The font size of the reader frame's root, which the reading size sets. */
const frameFontSize = (window) =>
  window.evaluateInFrame(READER_FRAME, `getComputedStyle(document.documentElement).fontSize`);

async function openSettings(window) {
  await window.focusApplicationPage();
  // The navigator footer's gear (after the branch and the Theme menu) opens Settings, as Ctrl+, does.
  await window.evaluate(`document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]').focus()`);
  await window.press("Enter");
  await window.waitForSelector(VIEW);
}

async function goBack(window) {
  await window.clickByName("Back", { role: "button" });
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
  const restored = await window.evaluate(`document.activeElement === document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]')`);
  if (!restored) throw new StepFailure("Back did not restore focus to the navigator footer's Settings gear, where it was.");
}

async function checkFullPage(window) {
  const page = await window.evaluate(`(() => {
    const view = document.querySelector(${JSON.stringify(VIEW)});
    const rect = view.getBoundingClientRect();
    const workspace = [...view.parentElement.children].filter((child) => child !== view && !(child instanceof HTMLDialogElement));
    return {
      covers: rect.left === 0 && rect.top === 0 && rect.width === window.innerWidth && rect.height === window.innerHeight,
      title: view.querySelector(".settings-title")?.textContent ?? null,
      back: view.querySelector('button[aria-label="Back"]') !== null,
      workspaceControls: ["titlebar-search", "document-bar", "sidebar-home-row"].filter((name) => view.querySelector("." + name) !== null),
      workspaceInert: workspace.length > 0 && workspace.every((child) => child.inert),
    };
  })()`);
  if (!page.covers) throw new StepFailure("Settings does not cover the whole window.");
  if (page.title !== "Settings") throw new StepFailure(`The Settings title bar reads ${JSON.stringify(page.title)}.`);
  if (!page.back) throw new StepFailure("The Settings title bar has no Back button.");
  if (page.workspaceControls.length > 0) throw new StepFailure(`Workspace controls show in Settings: ${page.workspaceControls.join(", ")}.`);
  if (!page.workspaceInert) throw new StepFailure("The workspace under Settings is not inert.");
}

async function checkSearch(window) {
  await window.click(SEARCH);
  await window.type("conflict");
  await window.waitUntil("the section list to show only Agent", async () => JSON.stringify(await sectionTitles(window)) === '["Agent"]');
  // The Agent page reads its saved choices first; its rows appear once they are loaded.
  const rowLabels = () =>
    window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${VIEW} .settings-row-label`)})].map((label) => label.textContent)`);
  await window.waitUntil("the matching rows to load", async () => (await rowLabels()).length > 0);
  const rows = await rowLabels();
  if (rows.length === 0 || rows.some((label) => !label.toLowerCase().includes("conflict"))) {
    throw new StepFailure(`The search left rows that do not match: ${JSON.stringify(rows)}.`);
  }
  // The Agent page has no Providers, Models or Protection card; a card of another page never shows.
  const cards = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${VIEW} .settings-section-header h3`)})].map((heading) => heading.textContent)`);
  if (cards.includes("Providers") || cards.includes("Protection")) {
    throw new StepFailure(`The search left cards that do not match: ${JSON.stringify(cards)}.`);
  }
  await window.screenshot("02-search");
  // Escape clears the search first and keeps Settings open.
  await window.press("Escape");
  await window.waitUntil("the search to clear", async () => (await sectionTitles(window)).length === 8);
  if (!(await window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) !== null`))) {
    throw new StepFailure("Escape closed Settings instead of clearing the search.");
  }
}

async function changeReadingSize(window) {
  await window.clickByName("General", { role: "option" });
  const value = `${VIEW} .settings-size-value`;
  const increase = `${VIEW} button[aria-label="Increase reading size"]`;
  await window.waitForSelector(value);
  const before = await window.evaluate(`document.querySelector(${JSON.stringify(value)}).textContent`);
  if (before !== "15 px") throw new StepFailure(`The reading size starts at ${before}; the default is 15 px.`);
  // The stepper is disabled while a size is saved, so each step waits for the previous write.
  for (let step = 1; step <= 3; step += 1) {
    const expected = `${String(15 + step)} px`;
    await window.click(increase);
    await window.waitUntil(`the saved size to read ${expected}`, () =>
      window.evaluate(`(() => {
        const done = document.querySelector(${JSON.stringify(value)}).textContent === ${JSON.stringify(expected)};
        return done && document.querySelector(${JSON.stringify(increase)}).disabled === false;
      })()`),
    );
  }
  const preview = await window.evaluate(`getComputedStyle(document.querySelector(${JSON.stringify(`${VIEW} .settings-reading-preview`)})).fontSize`);
  if (preview !== "18px") throw new StepFailure(`The preview is ${preview}; expected 18px.`);
  await window.screenshot("03-reading");
}

async function hideModels(window) {
  await window.clickByName("Models", { role: "option" });
  await window.waitUntil("Refresh models to be available", () =>
    window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${VIEW} button`)})].some((button) => button.textContent === "Refresh models" && !button.disabled)`),
  { timeout: 60_000 });
  await window.clickByName("Refresh models", { role: "button" });
  // Manage models… opens the table: a show toggle per model and a chip per reasoning level.
  await window.clickByName("Manage models…", { role: "button" });
  const toggle = (label) =>
    window.evaluate(`(() => {
      const button = document.querySelector('[aria-label="Models shown in pickers"] button[aria-label=${JSON.stringify(`Show ${label}`)}]');
      if (button === null) return false;
      button.click();
      return true;
    })()`);
  await window.waitUntil("the discovered models to be listed", () =>
    window.evaluate(`document.querySelector('[aria-label="Models shown in pickers"]')?.textContent.includes("Borealis") === true`),
  { timeout: 60_000 });
  if (!(await toggle("Borealis"))) throw new StepFailure("No Borealis show toggle.");
  await window.waitUntil("Borealis to be hidden", () =>
    window.evaluate(`document.querySelector('[aria-label="Models shown in pickers"] button[aria-label="Show Borealis"]').getAttribute("aria-pressed") === "false"`),
  );
  await window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(`${VIEW} .settings-spinner`)})`));
  await window.evaluate(`(() => {
    const group = document.querySelector('[aria-label="Astra reasoning levels"]');
    const button = [...group.querySelectorAll("button")].find((button) => button.textContent === "High");
    if (button === undefined) throw new Error("No Astra High toggle.");
    button.click();
  })()`);
  await window.waitUntil("High to be hidden", () =>
    window.evaluate(`[...document.querySelectorAll('[aria-label="Astra reasoning levels"] button')].find((button) => button.textContent === "High").getAttribute("aria-pressed") === "false"`),
  );
  await window.waitUntil("the write to finish", () => window.evaluate(`!document.querySelector(${JSON.stringify(`${VIEW} .settings-spinner`)})`));
  // The last shown model and the last shown level cannot be turned off: drawn disabled (aria-disabled keeps their tooltip).
  const locked = await window.evaluate(`({
    model: [...document.querySelectorAll('[aria-label="Models shown in pickers"] button[aria-label^="Show "][aria-pressed="true"]')].every((button) => button.getAttribute("aria-disabled") === "true"),
    level: [...document.querySelectorAll('[aria-label="Astra reasoning levels"] button[aria-pressed="true"]')].every((button) => button.getAttribute("aria-disabled") === "true"),
  })`);
  if (!locked.model || !locked.level) throw new StepFailure(`The last shown choices are not disabled: ${JSON.stringify(locked)}.`);
  await window.screenshot("04-models");
  await window.clickByName("Done", { role: "button" });
  await window.waitUntil("the Manage models sheet to close", () => window.evaluate(`document.querySelector("dialog.manage-models-dialog") === null`));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await installFakeProvider(app, "A short answer.", {
    models: [
      { id: "astra", displayName: "Astra", efforts: ["low", "high"], defaultEffort: "high" },
      { id: "borealis", displayName: "Borealis", efforts: ["high"], defaultEffort: "high" },
    ],
  });

  await openSettings(window);
  await checkFullPage(window);
  const workspaceBefore = await window.evaluate(`({ navigator: document.querySelector('.shell').dataset.navigator,
    panel: document.querySelector('.shell').dataset.panel, path: document.querySelector('.file-strip [aria-selected="true"]')?.textContent })`);
  await window.press("b", { ctrl: true });
  await window.press("d", { ctrl: true, shift: true });
  await window.press("k", { ctrl: true });
  const workspaceAfter = await window.evaluate(`({ navigator: document.querySelector('.shell').dataset.navigator,
    panel: document.querySelector('.shell').dataset.panel, path: document.querySelector('.file-strip [aria-selected="true"]')?.textContent })`);
  if (JSON.stringify(workspaceBefore) !== JSON.stringify(workspaceAfter) ||
      await window.evaluate(`document.querySelector('dialog.command-palette[open]') !== null`)) {
    throw new StepFailure("Workspace commands changed the mounted workspace behind Settings.");
  }
  const titles = await sectionTitles(window);
  if (JSON.stringify(titles) !== JSON.stringify(["General", "Providers", "Models", "Agent", "Prompts", "Extensions", "Storage and diagnostics", "About"])) {
    throw new StepFailure(`The sections are ${JSON.stringify(titles)}.`);
  }
  await window.screenshot("01-settings");
  await checkSearch(window);
  await changeReadingSize(window);
  await goBack(window);
  // The open document follows the saved size.
  await window.waitUntil("the open document to read at 18 px", async () => (await frameFontSize(window)) === "18px");

  await openSettings(window);
  await hideModels(window);
  await goBack(window);

  // SCN-303: one model at one level reads as plain text in a composer.
  await pointAtWord(window, "a", "small");
  await window.waitUntil("the composer to read 'Astra · Low' as plain text", () =>
    window.evaluate(`(() => {
      const chip = document.querySelector(${JSON.stringify(`${POINTED_COMPOSER} .composer-options .composer-chip`)});
      return chip?.dataset.choice === "none" && chip.textContent === "Astra · Low";
    })()`),
  { timeout: 30_000 });
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${POINTED_COMPOSER} .composer-controls select`)}) !== null`)) {
    throw new StepFailure("The composer still draws a model or reasoning pop-up.");
  }
  await window.screenshot("05-plain-text-composer");
}

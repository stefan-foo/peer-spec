// SPEC-034 D9, pages as PDF and on paper: the Export submenu of the Design menu holds PNG…, PDF… and Print…, also from the floating bar's "…" menu in full screen;
// PDF… saves the whole page of a tall design as an A4 PDF of several pages; Print… opens the engine's
// print dialog over a window that shows the design alone, and that window closes once the dialog is
// cancelled. A Markdown document's "…" menu has Export as PDF… and Print… the same way. The Save
// dialog is replaced by `PEER_SPEC_DEBUG_EXPORT_PATH` (debug builds only).

import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY } from "../app.mjs";
import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";
import { chooseMenuEntry, DESIGN_BAR, DESIGN_BUTTON, enterDesignMode, installDesignFixture, openDesign } from "./design-steps.mjs";

export const name = "page-export";
export const description =
  "the Design menu's Export submenu saves a tall design as a multi-page A4 PDF and prints it alone; a document exports and prints from its … menu";

const OUTPUT = join(REPOSITORY, ".build", "e2e", name);
/** Where the app writes an exported PDF instead of asking with the Save dialog. */
const EXPORT_PATH = join(OUTPUT, "export.pdf");
/** A design several A4 pages tall, with a print-only rule and a background. */
const TALL = "designs/tall.html";
const TALL_SOURCE = `<!doctype html>
<html><head><meta charset="utf-8"><title>Tall</title>
<style>
  body { font: 16px/1.5 system-ui, sans-serif; background: #e8f0ff; }
  .screen-only { color: #b00; }
  @media print { .screen-only { display: none; } }
  section { min-height: 400px; border-bottom: 1px solid #99a; }
</style></head>
<body><h1>Tall design</h1><p class="screen-only">Shown on screen only</p>
${Array.from({ length: 12 }, (_, index) => `<section><h2>Part ${index + 1}</h2><p>Text of part ${index + 1}.</p></section>`).join("\n")}
</body></html>
`;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

/** Opens the Design menu and its Export submenu, which the document bar holds (the design bar has no Export). */
async function openExportMenu(window) {
  await window.click(`${DESIGN_BUTTON} button[aria-label="More design actions"]`);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Export");
  await window.waitUntil("the Export submenu", () => window.evaluate(`document.querySelectorAll('[role="menu"]').length === 2`));
}

export async function launchEnvironment() {
  return { PEER_SPEC_DEBUG_EXPORT_PATH: EXPORT_PATH };
}

/** Waits for the exported file, checks it is a PDF and keeps it as `kept`; returns its page count. */
async function exportedPdf(window, kept) {
  await window.waitUntil("the exported PDF", () => existsSync(EXPORT_PATH), { timeout: 60_000 });
  // The file is written in one call; give a slow disk a moment to finish it.
  await new Promise((resolve) => setTimeout(resolve, 300));
  const bytes = readFileSync(EXPORT_PATH);
  copyFileSync(EXPORT_PATH, join(OUTPUT, kept));
  rmSync(EXPORT_PATH);
  check(bytes.subarray(0, 5).toString("latin1") === "%PDF-", `The export is not a PDF: it starts ${JSON.stringify(bytes.subarray(0, 8).toString("latin1"))}.`);
  const pages = (bytes.toString("latin1").match(/\/Type\s*\/Page[^s]/g) ?? []).length;
  const a4 = /\/MediaBox\s*\[\s*0 0 595\.9\d* 841\.9\d*\s*\]/.test(bytes.toString("latin1"));
  return { pages, a4 };
}

/** The page targets of the browser: print dialogs (`chrome://print`) and page windows. */
async function pageTargets(app) {
  const { targetInfos } = await app.connection.send("Target.getTargets");
  return targetInfos.filter((target) => target.type === "page").map((target) => ({ id: target.targetId, url: target.url }));
}

/**
 * Waits for the print dialog over a page window showing `pageUrl` (a pattern), screenshots it, then
 * cancels it and waits until both the dialog and its window are gone.
 */
async function printAndCancel(app, pageUrl, screenshot) {
  const { window } = app;
  let dialog = null;
  await window.waitUntil("the print dialog and its page window", async () => {
    const targets = await pageTargets(app);
    dialog = targets.find((target) => target.url.startsWith("chrome://print")) ?? null;
    return dialog !== null && targets.some((target) => pageUrl.test(target.url));
  }, { timeout: 30_000 });
  const { sessionId } = await app.connection.send("Target.attachToTarget", { targetId: dialog.id, flatten: true });
  // The dialog renders its preview first; a screenshot of it shows what is printed.
  await new Promise((resolve) => setTimeout(resolve, 2_000));
  const shot = await app.connection.send("Page.captureScreenshot", { format: "png" }, sessionId).catch(() => null);
  if (shot !== null) writeFileSync(join(OUTPUT, `${screenshot}.png`), Buffer.from(shot.data, "base64"));
  // Cancel, as the person would: the dialog's button sits in nested shadow roots.
  const cancel = `(() => {
    const find = (root) => {
      for (const element of root.querySelectorAll("*")) {
        if (element.tagName === "CR-BUTTON" && element.textContent.trim() === "Cancel") return element;
        const inner = element.shadowRoot && find(element.shadowRoot);
        if (inner) return inner;
      }
      return null;
    };
    const button = find(document);
    if (button === null) return false;
    button.click();
    return true;
  })()`;
  await window.waitUntil("the print dialog's Cancel button", async () => {
    const { result } = await app.connection.send("Runtime.evaluate", { expression: cancel, returnByValue: true }, sessionId);
    return result.value === true;
  });
  await window.waitUntil("the print dialog and its page window to close", async () => {
    const targets = await pageTargets(app);
    return !targets.some((target) => target.url.startsWith("chrome://print") || pageUrl.test(target.url));
  }, { timeout: 20_000 });
}

export async function run(app) {
  const { window } = app;
  rmSync(EXPORT_PATH, { force: true });
  installDesignFixture(app.projectDirectory);
  writeFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, TALL), TALL_SOURCE);
  await addFixtureProject(app);

  // The Design menu's Export submenu; the design bar itself has no Export.
  await openDesign(window, TALL);
  await enterDesignMode(window);
  check(await window.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BAR} button[aria-label="Export"]`)}) === null`), "The design bar still has an Export button.");
  await openExportMenu(window);
  const entries = await window.evaluate(`[...[...document.querySelectorAll('[role="menu"]')].at(-1).querySelectorAll(".ps-menu-item")].map((item) => ({ label: item.querySelector(".ps-menu-label")?.textContent, disabled: item.disabled }))`);
  check(
    JSON.stringify(entries.map((entry) => entry.label)) === JSON.stringify(["PNG…", "PDF…", "Print…"]) && entries.every((entry) => !entry.disabled),
    `The Export menu holds ${JSON.stringify(entries)}; expected PNG…, PDF… and Print…, all available.`,
  );
  await window.screenshot("01-export-menu");

  // PDF…: the whole page on A4 pages.
  await chooseMenuEntry(window, "PDF…");
  const design = await exportedPdf(window, "design.pdf");
  check(design.pages > 1, `The tall design's PDF has ${design.pages} page(s); expected several.`);
  check(design.a4, "The design's PDF pages are not A4.");

  // Print…: the dialog over a window of the design alone, closed with the dialog.
  await openExportMenu(window);
  await chooseMenuEntry(window, "Print…");
  await printAndCancel(app, /^http:\/\/peerspec-design\.localhost\/[0-9a-f]{32}\/.*tall\.html$/, "02-design-print-dialog");
  await window.screenshot("03-after-design-print");

  // Full screen hides the document bar: the floating bar's "…" menu offers the same Export submenu.
  await window.click(`${DESIGN_BAR} button[aria-label="Full screen"]`);
  await window.waitForSelector(".design-floating-bar");
  check(await window.evaluate(`document.querySelector('.design-floating-bar button[aria-label="Export"]') === null`), "The floating bar has a standalone Export button.");
  await window.click('.design-floating-bar button[aria-label="More design controls"]');
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Export");
  await window.waitUntil("the Export submenu", () => window.evaluate(`document.querySelectorAll('[role="menu"]').length === 2`));
  const fullScreenEntries = await window.evaluate(`[...[...document.querySelectorAll('[role="menu"]')].at(-1).querySelectorAll(".ps-menu-item")].map((item) => ({ label: item.querySelector(".ps-menu-label")?.textContent, disabled: item.disabled }))`);
  check(
    JSON.stringify(fullScreenEntries.map((entry) => entry.label)) === JSON.stringify(["PNG…", "PDF…", "Print…"]) && fullScreenEntries.every((entry) => !entry.disabled),
    `In full screen the Export menu holds ${JSON.stringify(fullScreenEntries)}; expected PNG…, PDF… and Print…, all available.`,
  );
  await window.screenshot("03b-full-screen-export-menu");
  await window.press("Escape");
  await window.press("Escape");
  await window.waitUntil("the menus to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  await window.click('.design-floating-bar button[aria-label="Exit full screen"]');
  await window.waitForSelector(DESIGN_BAR);

  // A Markdown document's … menu.
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const viewMenu = '.document-bar-tools button[aria-label="View"]';
  await window.click(viewMenu);
  await window.waitForSelector('[role="menu"]');
  await window.screenshot("04-document-menu");
  await chooseMenuEntry(window, "Export as PDF…");
  const document = await exportedPdf(window, "document.pdf");
  check(document.pages >= 1 && document.a4, `The document's PDF has ${document.pages} page(s), A4 ${document.a4}.`);

  await window.click(viewMenu);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Print…");
  await printAndCancel(app, /^http:\/\/peerspec-renderer\.localhost\/index\.html$/, "05-document-print-dialog");
  await window.screenshot("06-after-document-print");
}

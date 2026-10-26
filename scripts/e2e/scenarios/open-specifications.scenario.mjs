// Opening specifications: a row of a project page's specification table opens that row's
// specification, a specification shown for the first time opens at its design (not a
// configuration file that sorts first), and a `design.md:<line>` citation in a discussion shows
// the cited passage a third of the way down the reader, briefly highlighted.

import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  READER_FRAME,
  selectedFileTab,
  setRecipient,
  showDiscussionsPanel,
  pinDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "open-specifications";
export const description =
  "open each specification from its project page row, at its design; follow a design.md:<line> citation from a discussion to its passage";

const OTHERS = ["E2E-002-alpha", "E2E-003-beta"];
const READER_SCROLLER = "main.reader .content-surface-scroller";
const MARKER = "Cited passage for the citation check";

/** Each specification's folder gets a configuration file that sorts before its documents. */
function writeSpecification(projectDirectory, id) {
  const folder = join(projectDirectory, ".specs", id);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, ".config.yaml"), "owner: e2e\n");
  writeFileSync(join(folder, "requirements.md"), `# ${id} requirements\n\nRequirements of ${id}.\n`);
  writeFileSync(join(folder, "design.md"), `# ${id} design\n\nDesign of ${id}.\n`);
}

/** The shown specification's name in the title bar. */
const shownSpecification = (window) =>
  window.evaluate(`document.querySelector(".titlebar-content .titlebar-crumb-specification")?.textContent ?? null`);

const readerHeading = (window) =>
  window.evaluateInFrame(`main.reader ${READER_FRAME}`, `document.querySelector("h1")?.textContent ?? null`);

/** Opens the project page from the navigator and clicks the table row named `id`. */
async function openFromProjectPage(window, id, cell) {
  const projectRow = await window.evaluate(`(() => {
    const label = [...document.querySelectorAll("#shell-navigator *")]
      .find((element) => element.childElementCount === 0 && element.textContent === ${JSON.stringify(FIXTURE_PROJECT_NAME)});
    const rect = label?.getBoundingClientRect();
    return rect === undefined ? null : { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  if (projectRow === null) throw new StepFailure("The navigator shows no project row.");
  await window.clickAt(projectRow.x, projectRow.y);
  await window.waitForSelector("main.home .home-table-open");
  const rows = await window.evaluate(`[...document.querySelectorAll("main.home .home-table-open")].map((row) => row.textContent)`);
  if (rows.length !== 3) throw new StepFailure(`The project page lists ${JSON.stringify(rows)}; expected three specifications.`);
  // A row's hit area must not cover the composer, heading, table header or page background.
  for (const selector of ["main.home h1", "main.home textarea", "main.home .home-table th", "main.home"]) {
    const point = await window.evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      const rect = element.getBoundingClientRect();
      return { x: rect.left + 4, y: rect.top + 4 };
    })()`);
    await window.clickAt(point.x, point.y);
    if (!(await window.evaluate(`document.querySelector("main.home .home-table") !== null`))) {
      throw new StepFailure(`Clicking ${selector} outside the specification rows opened a specification.`);
    }
  }
  // A click anywhere in the row opens it: the name, or the row's other cells.
  const point = await window.evaluate(`(() => {
    const button = [...document.querySelectorAll("main.home .home-table-open")].find((candidate) => candidate.textContent === ${JSON.stringify(id)});
    const cell = button.closest("tr").querySelectorAll("td")[${String(cell)}];
    const rect = cell.getBoundingClientRect();
    return { x: rect.left + Math.min(rect.width / 2, 40), y: rect.top + rect.height / 2 };
  })()`);
  await window.clickAt(point.x, point.y);
  await window.waitUntil(`the project page to give way to ${id}`, () => window.evaluate(`document.querySelector("main.home") === null`));
  await window.waitUntil(`a document of ${id}`, async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  const shown = await shownSpecification(window);
  if (shown !== id) throw new StepFailure(`The row ${JSON.stringify(id)} opened ${JSON.stringify(shown)}.`);
  await window.waitUntil(`${id} to open at Design`, async () => (await selectedFileTab(window)) === "Design", { timeout: 5_000 }).catch(async () => {
    const strip = await window.evaluate(`[...document.querySelectorAll(".file-strip [role=tab]")].map((tab) => tab.textContent + (tab.getAttribute("aria-selected") === "true" ? "*" : ""))`);
    throw new StepFailure(`${id} opened at ${JSON.stringify(await selectedFileTab(window))}; expected Design. Strip: ${JSON.stringify(strip)}`);
  });
  await window.waitUntil(`the reader to show ${id}'s design`, async () => /design/i.test((await readerHeading(window)) ?? ""), { timeout: 20_000 });
}

/** The cited paragraph's rectangle relative to the reader's visible area, or null. */
async function citedPlacement(window) {
  const rect = await window.evaluateInFrame(`main.reader ${READER_FRAME}`, `(() => {
    const paragraph = [...document.querySelectorAll("p")].find((p) => p.textContent.includes(${JSON.stringify(MARKER)}));
    if (paragraph === undefined) return null;
    const rect = paragraph.getBoundingClientRect();
    return { top: rect.top, bottom: rect.bottom, highlighted: paragraph.classList.contains("cited-passage") };
  })()`);
  if (rect === null) return null;
  const frame = await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(`main.reader ${READER_FRAME}`)});
    const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)});
    const bounds = scroller.getBoundingClientRect();
    return { offset: frame.getBoundingClientRect().top - bounds.top, height: bounds.height, scrollTop: scroller.scrollTop };
  })()`);
  return { top: frame.offset + rect.top, bottom: frame.offset + rect.bottom, height: frame.height, scrollTop: frame.scrollTop, highlighted: rect.highlighted };
}

export async function run(app) {
  const { window } = app;
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 800, deviceScaleFactor: 1, mobile: false });
  for (const id of OTHERS) writeSpecification(app.projectDirectory, id);
  // A long design so that the cited passage lies well below the first screen.
  const designPath = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "design.md");
  const filler = Array.from({ length: 40 }, (_, index) => `Filler paragraph ${String(index + 1)} of the long design.\n`).join("\n");
  appendFileSync(designPath, `\n## Long section\n\n${filler}\n${MARKER}, which continues\non a second source line.\n\n${filler}`);
  const citedLine = readFileSync(designPath, "utf8").split("\n").findIndex((line) => line.includes(MARKER)) + 1;
  await addFixtureProject(app);

  // 1. Every row of the project page opens its own specification, at its design.
  for (const [index, id] of [FIXTURE_SPECIFICATION, ...OTHERS].entries()) await openFromProjectPage(window, id, index);
  await window.screenshot("01-opened-from-project-page");

  // 2. A citation in a discussion shows its passage in the reader.
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
  await setRecipient(window, PANEL_THREAD, "chat");
  await window.click(`${PANEL_THREAD} .composer textarea`);
  await window.type(`See design.md:${String(citedLine)} for the passage.`);
  await window.press("Enter");
  const threadFrame = `${PANEL_THREAD} iframe.content-surface-frame`;
  const linkText = `design.md:${String(citedLine)}`;
  await window.waitUntil("the citation link in the thread", () =>
    window.evaluateInFrame(threadFrame, `[...document.querySelectorAll("a")].some((a) => a.textContent === ${JSON.stringify(linkText)})`),
  );
  const link = await window.evaluateInFrame(threadFrame, `(() => {
    const link = [...document.querySelectorAll("a")].find((a) => a.textContent === ${JSON.stringify(linkText)});
    link.scrollIntoView({ block: "center" });
    const rect = link.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  const origin = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(threadFrame)}).getBoundingClientRect();
    return { left: rect.left, top: rect.top };
  })()`);
  const point = { x: origin.left + link.x, y: origin.top + link.y };
  await window.clickAt(point.x, point.y);
  await window.waitUntil("the Design tab", async () => (await selectedFileTab(window)) === "Design", { timeout: 20_000 });
  await window.waitUntil("the reader to scroll to the cited passage", async () => {
    const placement = await citedPlacement(window);
    return placement !== null && placement.scrollTop > 0;
  }, { timeout: 20_000 });
  // Let any later scroll (a restored reading position) land before measuring; the highlight lasts longer.
  await new Promise((resolve) => setTimeout(resolve, 800));
  const placement = await citedPlacement(window);
  await window.screenshot("02-cited-passage");
  // The passage sits about a third of the way down, with the text before it in view, and is highlighted.
  if (placement === null || Math.abs(placement.top - placement.height / 3) > 24 || placement.bottom > placement.height || !placement.highlighted) {
    throw new StepFailure(`The cited passage is not shown a third of the way down and highlighted: ${JSON.stringify(placement)}.`);
  }
}

// Launch, add the fixture project, open a specification document in the reader.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument, READER_FRAME, selectedFileTab } from "./fixture-project.mjs";

const SCROLLER = ".content-view:has(main.reader) .content-surface-scroller";
const OVERVIEW = ".content-view:has(main.reader) .reader-overview";

export const name = "reader";
export const description = "add the fixture project and read its requirements";

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.screenshot("01-empty");
  await addFixtureProject(app);
  await window.screenshot("02-project-added");
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const tableRows = await window.evaluateInFrame(READER_FRAME, "document.querySelectorAll('table tr').length");
  if (tableRows !== 4) throw new Error(`The reader shows ${tableRows} table rows; the fixture has 4.`);
  await window.waitUntil("the file strip to select Requirements", async () => (await selectedFileTab(window)) === "Requirements");
  await window.screenshot("03-requirements");
  await checkOverviewTrack(window);
  await openFixtureDocument(window, "design.md", "E2E-001 Design");
  await window.waitUntil("the file strip to select Design", async () => (await selectedFileTab(window)) === "Design");
  await window.waitUntil("the Mermaid diagram to render", () => window.evaluateInFrame(READER_FRAME, "document.querySelector('svg') !== null"), {
    timeout: 20_000,
  });
  await window.screenshot("04-design");
}

/**
 * The overview track replaces the reader's scroll bar (REQ-097.5): the track and its visible part
 * are drawn, the native scroll bar is hidden, a click on the track scrolls and the keyboard
 * (PageDown, with focus in the document) still scrolls. The window is made short so that the
 * fixture overflows.
 */
async function checkOverviewTrack(window) {
  await window.waitForSelector(OVERVIEW);
  const { width } = await window.evaluate("({ width: window.innerWidth })");
  await window.send("Emulation.setDeviceMetricsOverride", { width, height: 420, deviceScaleFactor: 0, mobile: false });
  try {
    await window.waitUntil("the reader to overflow", () =>
      window.evaluate(`(() => { const s = document.querySelector(${JSON.stringify(SCROLLER)}); return s.scrollHeight > s.clientHeight; })()`));
    await window.waitForSelector(`${OVERVIEW}[data-scrollable] .reader-overview-visible`);
    const bar = await window.evaluate(`(() => {
      const s = document.querySelector(${JSON.stringify(SCROLLER)});
      return { hidden: getComputedStyle(s).scrollbarWidth === "none", width: s.offsetWidth - s.clientWidth };
    })()`);
    if (!bar.hidden || bar.width > 0) throw new StepFailure(`The native scroll bar is still drawn: ${JSON.stringify(bar)}.`);
    const visible = await window.evaluate(`document.querySelector(${JSON.stringify(OVERVIEW + " .reader-overview-visible")}).getBoundingClientRect().height`);
    if (!(visible > 0)) throw new StepFailure("The track shows no visible part.");

    await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop = 0`);
    const near = await window.evaluate(`(() => {
      const rect = document.querySelector(${JSON.stringify(OVERVIEW)}).getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height - 12 };
    })()`);
    await window.clickAt(near.x, near.y);
    await window.waitUntil("a click on the track to scroll the reader", async () =>
      (await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop`)) > 0);
    await window.screenshot("03b-overview-track");

    await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop = 0`);
    await window.evaluate(`document.querySelector(${JSON.stringify(READER_FRAME)}).focus()`);
    await window.press("PageDown");
    await window.waitUntil("PageDown in the document to scroll the reader", async () =>
      (await window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop`)) > 0);
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }
}

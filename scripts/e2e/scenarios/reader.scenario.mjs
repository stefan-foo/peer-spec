// Launch, add the fixture project, open a specification document in the reader.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument, READER_FRAME, selectedFileTab } from "./fixture-project.mjs";

const SCROLLER = "main.reader .content-surface-scroller";
const OVERVIEW = "main.reader .reader-overview";

export const name = "reader";
export const description = "add the fixture project, read its requirements and zoom its diagram";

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
  await checkTallDocument(window);
  await openFixtureDocument(window, "design.md", "E2E-001 Design");
  await window.waitUntil("the file strip to select Design", async () => (await selectedFileTab(window)) === "Design");
  await window.waitUntil("the Mermaid diagram to render", () => window.evaluateInFrame(READER_FRAME, "document.querySelector('svg') !== null"), {
    timeout: 20_000,
  });
  await window.screenshot("04-design");
  await checkDiagramWheel(window);
}

// Give the real document a fixed height without manufacturing a million pixels of fixture content.
async function checkTallDocument(window) {
  const height = 1_226_327;
  const scroller = `document.querySelector(${JSON.stringify(SCROLLER)})`;
  const frame = `document.querySelector(${JSON.stringify(READER_FRAME)})`;
  const previous = await window.evaluateInFrame(READER_FRAME, 'document.querySelector("#document").style.height');
  try {
    await window.evaluateInFrame(READER_FRAME, `document.querySelector("#document").style.height = "${height}px"`);
    await window.waitUntil("the rendered reader and its host to agree on the full document height", async () =>
      (await window.evaluateInFrame(READER_FRAME, `document.documentElement.classList.contains("reader-overview-scrolling")
        && document.scrollingElement.scrollHeight === ${height}`)) &&
      (await window.evaluate(`${frame}.offsetHeight === ${height} && ${scroller}.scrollHeight >= ${height}`)));
    await window.evaluate(`${frame}.focus()`);
    await window.press("End");
    await window.waitUntil("End to reach the last pixel of the tall document", () => window.evaluate(
      `${scroller}.scrollTop > 1000000 && Math.abs(${scroller}.scrollHeight - ${scroller}.clientHeight - ${scroller}.scrollTop) < 2`));
    await window.press("PageUp");
    await window.waitUntil("PageUp to move away from the end while keeping the final pages reachable", () => window.evaluate(
      `${scroller}.scrollTop > 1000000 && ${scroller}.scrollTop < ${scroller}.scrollHeight - 1.5 * ${scroller}.clientHeight`));
    const diagnostics = await window.evaluate('document.querySelector("main.reader .content-surface-diagnostics")?.textContent ?? ""');
    if (diagnostics) throw new StepFailure(`Reading the tall document raised a diagnostic: ${diagnostics}`);
  } finally {
    await window.evaluateInFrame(READER_FRAME, `document.querySelector("#document").style.height = ${JSON.stringify(previous)}`);
  }
}

/**
 * Wheel input over a diagram, with the real mouse wheel: a plain scroll over a diagram at its fitted
 * size scrolls the document; a pinch (Ctrl+wheel, as a touchpad pinch arrives) zooms the diagram and
 * not the document; a scroll over the zoomed diagram pans it; and a document scroll that reaches the
 * diagram mid-gesture keeps scrolling the document. The window is made short so that the fixture overflows.
 */
async function checkDiagramWheel(window) {
  const { width } = await window.evaluate("({ width: window.innerWidth })");
  await window.send("Emulation.setDeviceMetricsOverride", { width, height: 360, deviceScaleFactor: 0, mobile: false });
  const scroller = `document.querySelector(${JSON.stringify(SCROLLER)})`;
  const scrollTop = () => window.evaluate(`${scroller}.scrollTop`);
  const diagram = () => window.evaluateInFrame(READER_FRAME, `(() => {
    const viewport = document.querySelector(".diagram-viewport"), canvas = viewport.querySelector(".diagram-canvas");
    const rect = viewport.getBoundingClientRect();
    return { top: rect.top, left: rect.left, width: rect.width, height: rect.height,
      canvasWidth: canvas.getBoundingClientRect().width, transform: canvas.style.transform };
  })()`);
  // A point of the main window, from a point of the reader frame's document.
  const pagePoint = async (x, y) => {
    const frame = await window.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect(); return { x: r.left, y: r.top }; })()`);
    return { x: frame.x + x, y: frame.y + y };
  };
  const diagramCentre = async () => {
    const rect = await diagram();
    return pagePoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
  };
  const wheel = (point, deltaY, ctrl = false) =>
    window.send("Input.dispatchMouseEvent", { type: "mouseWheel", x: point.x, y: point.y, deltaX: 0, deltaY, modifiers: ctrl ? 2 : 0 });
  // Separates wheel gestures: the renderer starts a new one after a 200 ms pause.
  const pause = () => new Promise((resolve) => setTimeout(resolve, 400));
  const settle = () => new Promise((resolve) => setTimeout(resolve, 150));
  try {
    await window.waitUntil("the reader to overflow", () =>
      window.evaluate(`${scroller}.scrollHeight > ${scroller}.clientHeight`));
    const fitted = await diagram();
    const top = Math.max(0, Math.round(fitted.top - 8));
    await window.evaluate(`${scroller}.scrollTop = ${top}`);
    await window.waitUntil("the diagram to come into view", async () => Math.abs((await scrollTop()) - top) < 1);
    if (!(await window.evaluate(`${scroller}.scrollTop + ${scroller}.clientHeight < ${scroller}.scrollHeight - 20`))) {
      throw new StepFailure("The reader cannot scroll past the diagram, so a scroll over it proves nothing.");
    }

    await wheel(await diagramCentre(), 60);
    await window.waitUntil("a scroll over the fitted diagram to scroll the document", async () => (await scrollTop()) > top);
    if ((await diagram()).canvasWidth !== fitted.canvasWidth) throw new StepFailure("A plain scroll zoomed the diagram.");

    await window.evaluate(`${scroller}.scrollTop = ${top}`);
    await window.waitUntil("the diagram to come back into view", async () => Math.abs((await scrollTop()) - top) < 1);
    await pause();
    const centre = await diagramCentre();
    for (let step = 0; step < 6; step += 1) await wheel(centre, -40, true);
    await window.waitUntil("a pinch to zoom the diagram", async () => (await diagram()).canvasWidth > fitted.canvasWidth * 1.5);
    await settle();
    if (Math.abs((await scrollTop()) - top) >= 1) throw new StepFailure("A pinch on the diagram scrolled the document.");
    await window.screenshot("05-diagram-zoomed");

    await pause();
    const zoomed = await diagram();
    await wheel(centre, 40);
    await window.waitUntil("a scroll over the zoomed diagram to pan it", async () => (await diagram()).transform !== zoomed.transform);
    await settle();
    if (Math.abs((await scrollTop()) - top) >= 1) throw new StepFailure("Panning the zoomed diagram scrolled the document.");

    await pause();
    const panned = await diagram();
    const below = await pagePoint(panned.left + panned.width / 2, panned.top + panned.height + 24);
    await wheel(below, 20);
    await wheel(centre, 20);
    await window.waitUntil("a document scroll to continue over the diagram", async () => (await scrollTop()) > top);
    await settle();
    if ((await diagram()).transform !== panned.transform) {
      throw new StepFailure("A document scroll that reached the diagram mid-gesture panned the diagram.");
    }
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }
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

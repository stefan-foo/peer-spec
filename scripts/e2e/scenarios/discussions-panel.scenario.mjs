// The Discussions panel and the window's regions (SPEC-015 DD-01, REQ-086, REQ-089): the document
// stays beside an open thread (SCN-296), Expand discussion gives the thread the document area, with the list beside it, Escape
// returns to the list there with the thread's row focused, the navigator unpins only while
// the window is too narrow and returns when it widens (SCN-297), and the panel floats in a narrow
// window. In One session mode the list shows the session strip (REQ-099.4–5).

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_LIST,
  PANEL_THREAD,
  panelState,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "discussions-panel";
export const description =
  "open a thread beside the document, open it as a chat over the document, return to the list with Escape and restore it, narrow and widen the window (the navigator unpins and returns), and float the panel in a narrow window";

/** Emulates a window of `width` x `height` CSS pixels, so the layout responds as at that size. */
async function viewport(window, width, height) {
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
  // The resize event reaches the layout after innerWidth changes; measure after it has drawn.
  await window.evaluate(`new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))`);
}

/** Where each region is drawn and how wide the document is. */
const regions = (window) =>
  window.evaluate(`({
    navigator: document.getElementById("shell-navigator")?.dataset.state ?? null,
    navigatorWidth: document.getElementById("shell-navigator")?.getBoundingClientRect().width ?? 0,
    panel: document.querySelector(${JSON.stringify(PANEL)})?.dataset.state ?? null,
    panelWidth: document.querySelector(${JSON.stringify(PANEL)})?.getBoundingClientRect().width ?? 0,
    content: document.querySelector(".shell-content")?.getBoundingClientRect().width ?? 0,
    expanded: document.querySelector(".shell")?.hasAttribute("data-expanded") ?? false,
  })`);

/** Waits for the moves of the last layout change to finish, so measures and screenshots see the end state. */
const settled = (window) =>
  window.waitUntil("the layout motion to finish", () =>
    window.evaluate(`document.getAnimations().every((animation) => animation.playState !== "running")`),
  );

/** Posts a specification-wide comment from the panel's start field, so the list has a thread to open. */
async function postSpecificationComment(window, text) {
  await window.click(`${PANEL} .discussion-start-field`);
  await window.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
  await setRecipient(window, PANEL_THREAD, "chat");
  await window.click(`${PANEL_THREAD} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
  await window.waitUntil(`the thread to show ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, `document.body.innerText.includes(${JSON.stringify(text)})`),
  );
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  try {
    // SCN-296: at 1200 x 800 with both side regions pinned, an open thread leaves the document
    // visible beside the panel at 560 px or more.
    await viewport(window, 1200, 800);
    await showDiscussionsPanel(window);
    await pinDiscussionsPanel(window);
    await postSpecificationComment(window, "E2E panel comment");
    await settled(window);
    const beside = await regions(window);
    if (beside.navigator !== "column" || beside.panel !== "column") {
      throw new StepFailure(`At 1200 px the navigator is ${String(beside.navigator)} and the panel ${String(beside.panel)}; expected both columns.`);
    }
    if (beside.content < 560) throw new StepFailure(`The document is ${String(beside.content)} px wide beside the thread; expected at least 560.`);
    await window.screenshot("01-thread-beside-document");

    // Expand discussion: the thread takes the document area, which is inert, with the list beside it.
    await window.clickByName("Expand discussion", { role: "button" });
    await window.waitUntil("the thread to expand", async () => (await regions(window)).expanded);
    await settled(window);
    const expanded = await window.evaluate(`({
      panel: document.querySelector(${JSON.stringify(PANEL)}).getBoundingClientRect().width,
      body: document.querySelector(".shell-body").getBoundingClientRect().width,
      inert: document.querySelector(".shell-content").inert,
    })`);
    if (Math.abs(expanded.panel - expanded.body) > 1) {
      throw new StepFailure(`The expanded thread is ${String(expanded.panel)} px wide in a ${String(expanded.body)} px area.`);
    }
    if (!expanded.inert) throw new StepFailure("The document stays interactive under the expanded thread.");
    const columns = await window.evaluate(`(() => {
      const list = document.querySelector(${JSON.stringify(PANEL_LIST)}).getBoundingClientRect();
      const thread = document.querySelector(${JSON.stringify(PANEL_THREAD)}).getBoundingClientRect();
      const bar = document.querySelector(${JSON.stringify(PANEL_THREAD)} + " .discussion-thread-bar");
      return {
        list: list.width,
        thread: thread.width,
        adjacent: Math.abs(list.right - thread.left) <= 1,
        listVisible: getComputedStyle(document.querySelector(${JSON.stringify(PANEL_LIST)})).visibility === "visible",
        back: bar.querySelector('button[aria-label="Back to list"]') !== null,
        controls: [...bar.querySelectorAll(".panel-controls button")].map((button) => button.getAttribute("aria-label")),
      };
    })()`);
    if (!columns.listVisible || !columns.adjacent || columns.list < 240 || columns.thread < columns.list) {
      throw new StepFailure(`The expanded thread has a ${String(columns.list)} px list and a ${String(columns.thread)} px thread (adjacent: ${String(columns.adjacent)}, list visible: ${String(columns.listVisible)}); expected the list beside it.`);
    }
    if (columns.back) throw new StepFailure("The expanded thread offers Back although the list is beside it.");
    if (!columns.controls.includes("Collapse discussion") || columns.controls.some((control) => /pin/i.test(control))) {
      throw new StepFailure(`The expanded thread's panel controls are ${JSON.stringify(columns.controls)}.`);
    }
    await window.screenshot("02-thread-expanded");

    // Escape returns to the list, still over the document area, with the thread's row focused.
    await window.press("Escape");
    await window.waitUntil("the panel's list", () =>
      window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) === null`),
    );
    if (!(await regions(window)).expanded) throw new StepFailure("Escape from the expanded thread restored the document.");
    const focus = await window.evaluate(`(() => {
      const active = document.activeElement;
      const list = active?.closest(${JSON.stringify(PANEL_LIST)}) ?? null;
      const row = active?.getAttribute("aria-activedescendant");
      const option = row ? document.getElementById(row) : null;
      return {
        inList: list !== null && active.getAttribute("role") === "listbox",
        row: option?.querySelector(".discussion-row-title")?.textContent ?? null,
      };
    })()`);
    if (!focus.inList) throw new StepFailure("Escape from the thread did not focus the discussion list.");
    if (focus.row === null) throw new StepFailure("No row of the list is selected after Escape.");
    await window.screenshot("03-list-row-focused");
    await window.clickByName("Collapse discussions", { role: "button" });
    await window.waitUntil("the list to return beside the document", async () => !(await regions(window)).expanded);
    await settled(window);

    // REQ-099.4–5: in One session mode the list shows the session strip: its request and line, the
    // shared session's context pie (unavailable here, as no run reported: never a zero or an
    // estimate) that opens the usage popover (SPEC-012), and the options menu, which holds the
    // context of the next request (the mode is in the panel's menu only). Back to separate sessions removes it.
    await window.clickByName("This specification", { role: "button" });
    await window.clickByName("One session", { role: "menuitemradio" });
    const STRIP = `${PANEL_LIST} [role="group"][aria-label="One session"]`;
    await window.waitForSelector(STRIP);
    await window.waitUntil("the strip's meter to read the shared session", () =>
      window.evaluate(`document.querySelector(${JSON.stringify(`${STRIP} button.usage-meter-button`)})?.getAttribute("aria-label") === "Shared session usage unavailable"`),
    );
    const strip = await window.evaluate(`(() => {
      const strip = document.querySelector(${JSON.stringify(STRIP)});
      return {
        line: strip.querySelector(".one-session-line")?.textContent ?? "",
        meter: strip.querySelector("button.usage-meter-button")?.getAttribute("aria-label") ?? null,
        options: strip.querySelector('button[aria-label="Session options"]') !== null,
        separate: strip.querySelector('button[aria-label="Requests in line"]') !== null,
      };
    })()`);
    if (!strip.line.startsWith("One session · ")) throw new StepFailure(`The strip reads ${JSON.stringify(strip.line)}.`);
    if (/\d+\s*%/.test(strip.line)) throw new StepFailure(`The strip shows a context reading: ${JSON.stringify(strip.line)}.`);
    if (strip.meter === null || !strip.options) throw new StepFailure("The strip lacks the context meter or its options menu.");
    if (strip.meter !== "Shared session usage unavailable") throw new StepFailure(`The strip's meter reads ${JSON.stringify(strip.meter)}.`);
    if (strip.separate) throw new StepFailure("The strip still has a separate queue button.");
    await window.click(`${STRIP} button[aria-label="Session options"]`);
    await window.clickByName("Context for next request", { role: "menuitem" });
    await window.waitForName("Compact before next request", { role: "menuitemradio" });
    await window.clickByName("Start fresh for next request", { role: "menuitemradio" });
    await window.click(`${STRIP} button[aria-label="Session options"]`);
    await window.clickByName("Context for next request", { role: "menuitem" });
    await window.waitUntil("Start fresh to be the next request's context", () =>
      window.evaluate(`[...document.querySelectorAll('[role="menuitemradio"]')].some((item) => item.textContent.includes("Start fresh for next request") && item.getAttribute("aria-checked") === "true")`),
    );
    await window.press("Escape");
    await window.click(`${STRIP} button.usage-meter-button`);
    await window.waitUntil("the session's usage popover", () =>
      window.evaluate(`document.querySelector(".usage-popover")?.innerText.includes("Shared session") ?? false`),
    );
    await window.screenshot("03b-one-session-strip");
    await window.press("Escape");
    await window.waitUntil("the popover to close", () => window.evaluate(`document.querySelector(".usage-popover") === null`));
    await window.clickByName("This specification", { role: "button" });
    await window.clickByName("Separate sessions", { role: "menuitemradio" });
    await window.waitUntil("the strip to leave with One session", () =>
      window.evaluate(`document.querySelector(${JSON.stringify(STRIP)}) === null`),
    );

    // SCN-297: a narrower window takes room from the panel, then the navigator, then unpins the
    // navigator; widening restores it, and the saved pin never changes. REQ-086.3's order keeps both
    // pinned at 1100 px (narrowed); the navigator unpins once 200 + 300 + 560 px no longer fit.
    await viewport(window, 1100, 800);
    const narrowed = await regions(window);
    if (narrowed.navigator !== "column" || narrowed.panel !== "column" || narrowed.panelWidth > 301) {
      throw new StepFailure(`At 1100 px: navigator ${String(narrowed.navigator)}, panel ${String(narrowed.panel)} at ${String(narrowed.panelWidth)} px; expected both columns, the panel at 300.`);
    }
    if (narrowed.content < 560) throw new StepFailure(`At 1100 px the document is ${String(narrowed.content)} px wide.`);
    await viewport(window, 1000, 800);
    const unpinned = await regions(window);
    if (unpinned.navigator !== "hidden" || unpinned.panel !== "column") {
      throw new StepFailure(`At 1000 px the navigator is ${String(unpinned.navigator)} and the panel ${String(unpinned.panel)}; expected hidden and column.`);
    }
    await window.waitForName("Toggle navigator", { role: "button" });
    await window.screenshot("04-navigator-unpinned-1000");
    await viewport(window, 1200, 800);
    await window.waitUntil("the navigator to return", async () => (await regions(window)).navigator === "column");
    await window.waitUntil("the navigator to have no pin button", () => window.evaluate(`document.querySelector('.projects-sidebar button[aria-label*="in navigator"]') === null`));
    await window.screenshot("05-navigator-restored");

    // A narrow window floats the panel over the document, with Close.
    await viewport(window, 800, 700);
    await window.waitUntil("the panel to float", async () => (await panelState(window)) === "overlay");
    await window.waitForName("Close panel", { role: "button" });
    await settled(window);
    await window.screenshot("06-panel-floating-800");
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }
}

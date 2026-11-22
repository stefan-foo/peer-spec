// The Discussions panel and the window's regions (SPEC-015 DD-01, REQ-086, REQ-089): the document
// stays beside an open thread (SCN-296), Expand discussion gives the thread the document area as a centred reading column, with the list
// in a column at its right end that the thread's bar hides and shows (a narrow window floats it over the thread), Escape
// returns to the list there with the thread's row focused, the navigator unpins only while
// the window is too narrow and returns when it widens (SCN-297), and the panel floats in a narrow
// window. In One session mode the list shows the session strip (REQ-099.4–5).

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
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

const WIDTH_DIVIDER = '#shell-panel [role="separator"][aria-label="Discussions panel width"]';
const savedWidth = async (window) => (await invoke(window, "presentation_preferences")).discussions_panel_width;

async function dragPanelTo(window, width) {
  await settled(window);
  const grip = await window.evaluate(`(() => {
    const divider = document.querySelector(${JSON.stringify(WIDTH_DIVIDER)});
    const rect = divider.getBoundingClientRect();
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2,
      width: Number(divider.getAttribute("aria-valuenow")), growsRight: divider.dataset.side === "left" };
  })()`);
  const x = grip.x + (width - grip.width) * (grip.growsRight ? 1 : -1);
  const mouse = { button: "left", clickCount: 1, y: grip.y };
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse, buttons: 1, x: grip.x });
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...mouse, buttons: 1, x });
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse, buttons: 0, x });
  await window.waitUntil(`the resized ${width}px Discussions panel to be drawn and saved`, async () =>
    Math.abs((await regions(window)).panelWidth - width) <= 1 && await savedWidth(window) === width);
}

/** Resizing a narrow floating panel starts at its visible width. Merely resizing the window never saves it. */
async function resizeWideDiscussion(window) {
  await viewport(window, 1600, 820);
  await window.waitForSelector('#shell-panel[data-state="column"]');
  await dragPanelTo(window, 700);
  if ((await regions(window)).content < 560) throw new StepFailure("Dragging Discussions narrowed the document below 560px.");
  await window.screenshot("07-discussions-700-docked");

  await viewport(window, 700, 760);
  await window.waitForSelector('#shell-panel[data-state="overlay"]');
  const fitted = (await regions(window)).panelWidth;
  if (fitted <= 520 || fitted >= 700 || await savedWidth(window) !== 700) {
    throw new StepFailure(`The narrow window showed a ${fitted}px overlay or lost the saved 700px choice.`);
  }
  await viewport(window, 1600, 820);
  await window.waitUntil("the docked discussion to regain 700px", async () =>
    (await regions(window)).panelWidth === 700);
  await viewport(window, 700, 760);
  await window.waitForSelector('#shell-panel[data-state="overlay"]');
  await dragPanelTo(window, 588);
  await window.evaluate(`document.querySelector(${JSON.stringify(WIDTH_DIVIDER)}).focus()`);
  await window.press("ArrowLeft");
  await window.waitUntil("the right overlay to grow 10px from its keyboard divider", async () =>
    (await regions(window)).panelWidth === 598 && await savedWidth(window) === 598);
  await window.screenshot("08-discussions-598-floating");
  await viewport(window, 1600, 820);
  await window.waitUntil("the wide window to keep the width chosen while floating", async () => {
    const view = await regions(window);
    return view.panel === "column" && view.panelWidth === 598 && view.content >= 560;
  });
}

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

/** The same panel controls move their regions in a regular document and preserve the open thread. */
async function movePanelSides(window) {
  await window.evaluate(`document.querySelector('${PANEL_THREAD} [data-region-move="panel"]').focus()`);
  await window.press("ArrowLeft");
  await window.waitForSelector('#shell-panel[data-side="left"][data-state="column"]');
  await window.click('.titlebar-content [data-focus-key="navigator-toggle"]');
  await window.waitForSelector('#shell-navigator[data-side="left"][data-state="column"]');
  await window.evaluate('document.querySelector(\'#shell-navigator [data-region-move="navigator"]\').focus()');
  await window.press("ArrowRight");
  await window.waitForSelector('#shell-panel[data-side="left"][data-state="column"]');
  await settled(window);
  const placement = await window.evaluate(`(() => {
    const navigator = document.querySelector("#shell-navigator").getBoundingClientRect();
    const panel = document.querySelector("#shell-panel").getBoundingClientRect();
    const content = document.querySelector(".shell-content").getBoundingClientRect();
    const caption = document.querySelector(".window-controls")?.getBoundingClientRect();
    return {
      opposite: panel.left === 0 && panel.right === content.left && navigator.left === content.right,
      captionAtRight: caption === undefined || Math.abs(caption.right - innerWidth) <= 1,
    };
  })()`);
  if (!placement.opposite || !placement.captionAtRight) {
    throw new StepFailure(`The docked columns or caption controls are out of place: ${JSON.stringify(placement)}.`);
  }
  await window.waitUntil("the same thread to remain open", () =>
    window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, 'document.body.innerText.includes("E2E panel comment")'),
  );
  await window.screenshot("01a-discussions-left-projects-right");

  for (const [name, key] of [["Discussions panel width", "ArrowRight"], ["Navigator width", "ArrowLeft"]]) {
    const separator = `[role="separator"][aria-label="${name}"]`;
    const width = () => window.evaluate(`Number(document.querySelector(${JSON.stringify(separator)}).getAttribute("aria-valuenow"))`);
    const before = await width();
    await window.evaluate(`document.querySelector(${JSON.stringify(separator)}).focus()`);
    await window.press(key);
    await window.waitUntil(`${name} to increase toward the document`, async () => (await width()) > before);
    await window.press("Enter");
    await window.waitUntil(`${name} to return to its initial value`, async () => (await width()) === before);
  }

  await viewport(window, 1000, 800);
  await window.waitUntil("the navigator to hide at the right edge", () => window.evaluate(
    'document.getElementById("shell-navigator")?.matches(\'[data-side="right"][data-state="hidden"]\') === true',
  ));
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 998, y: 300 });
  await window.waitForSelector('#shell-navigator[data-side="right"][data-state="overlay"]');
  await viewport(window, 1200, 800);
  await window.waitForSelector('#shell-navigator[data-side="right"][data-state="column"]');
  await window.evaluate('document.querySelector(\'#shell-navigator [data-region-move="navigator"]\').focus()');
  await window.press("ArrowLeft");
  await window.click('.titlebar-content [data-focus-key="panel-toggle"]');
  await window.evaluate(`document.querySelector('${PANEL_THREAD} [data-region-move="panel"]').focus()`);
  await window.press("ArrowRight");
  await window.waitForSelector('#shell-panel[data-side="right"][data-state="column"]');
  await settled(window);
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
    await movePanelSides(window);

    // Expand discussion: the thread takes the document area, which is inert, with the list at its right end.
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
        adjacent: Math.abs(thread.right - list.left) <= 2,
        listAtEnd: Math.abs(document.querySelector(${JSON.stringify(PANEL)}).getBoundingClientRect().right - list.right) <= 1,
        listVisible: getComputedStyle(document.querySelector(${JSON.stringify(PANEL_LIST)})).visibility === "visible",
        back: bar.querySelector('button[aria-label="Back to list"]') !== null,
        controls: [...bar.querySelectorAll(".panel-controls button")].map((button) => button.getAttribute("aria-label")),
      };
    })()`);
    if (!columns.listVisible || !columns.adjacent || !columns.listAtEnd || columns.list < 240 || columns.thread < columns.list) {
      throw new StepFailure(`The expanded thread has a ${String(columns.list)} px list and a ${String(columns.thread)} px thread (adjacent: ${String(columns.adjacent)}, list at the end: ${String(columns.listAtEnd)}, list visible: ${String(columns.listVisible)}); expected the list at its right end.`);
    }
    if (columns.back) throw new StepFailure("The expanded thread offers Back although the list is beside it.");
    if (!columns.controls.includes("Collapse discussion") || !columns.controls.includes("Hide discussions") || columns.controls.some((control) => /pin/i.test(control))) {
      throw new StepFailure(`The expanded thread's panel controls are ${JSON.stringify(columns.controls)}.`);
    }
    await window.screenshot("02-thread-expanded");

    // The list column keeps its place at wider and narrower sizes, in both appearances.
    const appearance = (theme) => window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
    const theme = await window.evaluate(`document.documentElement.dataset.theme`);
    await viewport(window, 1400, 800);
    await settled(window);
    await appearance("light");
    await window.screenshot("02a-list-right-1400-light");
    await appearance("dark");
    await window.screenshot("02b-list-right-1400-dark");
    await viewport(window, 1000, 800);
    await settled(window);
    await window.screenshot("02c-list-right-1000-dark");
    await appearance("light");
    await window.screenshot("02d-list-right-1000-light");
    await appearance(theme);

    // The sidebar button in the thread's bar hides the list: the thread has the panel and the choice is remembered.
    await viewport(window, 1200, 800);
    await settled(window);
    const listShown = () => window.evaluate(`document.querySelector(${JSON.stringify(PANEL_LIST)}).closest(".discussions-panel-listing").getBoundingClientRect().width > 0 && getComputedStyle(document.querySelector(${JSON.stringify(PANEL_LIST)})).visibility === "visible"`);
    await window.clickByName("Hide discussions", { role: "button" });
    await window.waitForName("Show discussions", { role: "button" });
    if (await listShown()) throw new StepFailure("Hide discussions left the list visible.");
    const hidden = await window.evaluate(`(() => {
      const thread = document.querySelector(${JSON.stringify(PANEL_THREAD)}).getBoundingClientRect();
      const panel = document.querySelector(${JSON.stringify(PANEL)}).getBoundingClientRect();
      return { thread: thread.width, panel: panel.width };
    })()`);
    const savedHidden = () => invoke(window, "presentation_preferences").then((saved) => saved.discussion_list_hidden);
    await window.waitUntil("the hidden list to be saved in the core", async () => (await savedHidden()) === true);
    if (Math.abs(hidden.thread - hidden.panel) > 1) throw new StepFailure(`With the list hidden the thread is ${String(hidden.thread)} px of the ${String(hidden.panel)} px panel.`);
    await window.screenshot("02e-list-hidden");
    await window.clickByName("Show discussions", { role: "button" });
    await window.waitForName("Hide discussions", { role: "button" });
    if (!(await listShown())) throw new StepFailure("Show discussions left the list hidden.");
    await window.waitUntil("the shown list to be saved in the core", async () => (await savedHidden()) === false);

    // A narrow window closes the list until it is asked for and floats it over the thread; choosing a discussion closes it
    // again and leaves the remembered choice (shown) alone.
    await viewport(window, 800, 700);
    await settled(window);
    await window.waitForName("Show discussions", { role: "button" });
    if (await listShown()) throw new StepFailure("A narrow window shows the list before it is asked for.");
    await window.clickByName("Show discussions", { role: "button" });
    await window.waitUntil("the floating list", listShown);
    const floating = await window.evaluate(`(() => {
      const listing = document.querySelector(${JSON.stringify(PANEL_LIST)}).closest(".discussions-panel-listing").getBoundingClientRect();
      const bar = document.querySelector(${JSON.stringify(PANEL_THREAD)} + " .discussion-thread-bar").getBoundingClientRect();
      const thread = document.querySelector(${JSON.stringify(PANEL_THREAD)}).getBoundingClientRect();
      return { overBar: listing.top < bar.bottom, overThread: listing.left < thread.right && listing.right <= thread.right, width: listing.width };
    })()`);
    if (floating.overBar || !floating.overThread) throw new StepFailure(`The floating list is ${JSON.stringify(floating)}; expected it over the thread, below its bar.`);
    await window.screenshot("02f-list-floating-narrow");
    await window.click(`${PANEL_LIST} [role="option"]`);
    await window.waitUntil("the floating list to close after a choice", async () => !(await listShown()));
    if (await savedHidden()) throw new StepFailure("The narrow window's list changed the saved choice.");
    await viewport(window, 1200, 800);
    await settled(window);
    if (!(await listShown())) throw new StepFailure("The list did not return in a wide window.");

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
    await resizeWideDiscussion(window);
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }

  await app.restart();
  const reopened = app.window;
  try {
    await viewport(reopened, 600, 760);
    await reopened.waitForSelector('#shell-panel[data-state="overlay"]');
    await reopened.waitUntil("the reopened narrow window to fit the saved discussion width", async () => {
      const { panelWidth } = await regions(reopened);
      return panelWidth > 300 && panelWidth < 598 && await savedWidth(reopened) === 598;
    });
    await viewport(reopened, 1600, 820);
    await reopened.waitUntil("the reopened docked panel to restore the chosen width", async () =>
      (await regions(reopened)).panelWidth === 598);

    await viewport(reopened, 400, 760);
    await reopened.waitUntil("the window to constrain Discussions below its default width", async () => {
      const view = await regions(reopened);
      return view.panel === "overlay" && view.panelWidth > 0 && view.panelWidth < 360;
    });
    const constrained = (await regions(reopened)).panelWidth;
    await reopened.evaluate(`document.querySelector(${JSON.stringify(WIDTH_DIVIDER)}).focus()`);
    await reopened.press("Enter");
    await reopened.waitUntil("the constrained panel to save its default width", async () =>
      await savedWidth(reopened) === 360 && (await regions(reopened)).panelWidth === constrained);
    await viewport(reopened, 1600, 820);
    await reopened.waitUntil("the wider panel to use the restored default", async () =>
      (await regions(reopened)).panelWidth === 360);
  } finally {
    await reopened.send("Emulation.clearDeviceMetricsOverride");
  }
}

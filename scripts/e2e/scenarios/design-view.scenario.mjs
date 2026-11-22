// SPEC-024 T1.5 and T1.9, the design in the reader (SCN-462 to SCN-467, SCN-488, SCN-579, SCN-587): a design of a
// trusted project opens rendered with its script run and its files loaded, a navigation by script
// is undone and listed, a link click opens another design in the reader, blocked requests are
// listed, the size control (devices, Rotate, Custom, Fit width, the scale), full screen and the
// Esc order; in an untrusted project the design shows without scripts and the note, and Trust project…
// reloads it with scripts. Opening a design writes nothing to the project. Checks that need the
// network report "skipped (offline)" in the log instead of failing. T1.9 adds the button labels, the
// panel that floats in Design mode, the bar's order, the default sizes, the frame edge and the thin
// scrollbars of the served copy, and that a specification without designs shows no design control (D67).

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  PANEL_TOGGLE,
  READER_FRAME,
  panelState,
  pinDiscussionsPanel,
  setReadingMode,
  showDiscussionsPanel,
} from "./fixture-project.mjs";
import {
  blockedControlText,
  blockedList,
  CHECKOUT,
  PLAIN,
  chooseMenuEntry,
  DESIGN_BAR,
  DESIGN_BUTTON,
  DESIGN_FRAME,
  clickDesignElementUntil,
  designElementPoint,
  inDesign,
  installDesignFixture,
  networkReachable,
  openDesign,
  waitForDesignScript,
} from "./design-steps.mjs";

/** A specification with Markdown documents only, as most specifications are (D67). */
const BACKEND_ONLY = "E2E-002-backend-only";

export const name = "design-view";
export const description =
  "a design renders with its script and files, blocked requests are listed, a script navigation is undone, links, sizes, full screen and Esc, an untrusted project shows no scripts until Trust project…; opening writes nothing";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const gitStatus = (directory) =>
  spawnSync("git", ["status", "--porcelain", "--untracked-files=all"], { cwd: directory, encoding: "utf8" }).stdout;

/** The frame's CSS size and the bar's size text, as the page shows them. */
const shownSize = (window) =>
  window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(DESIGN_FRAME)});
    const box = frame.getBoundingClientRect();
    return {
      width: frame.offsetWidth,
      height: frame.offsetHeight,
      shownWidth: Math.round(box.width),
      dimensions: document.querySelector(".design-size-dimensions")?.textContent ?? null,
      name: document.querySelector(".design-size-name")?.textContent ?? null,
      scale: document.querySelector(".design-size-scale")?.textContent ?? null,
    };
  })()`);

const openSizeMenu = async (window) => {
  await window.click(`${DESIGN_BAR} .design-bar-text-button[aria-haspopup="menu"]`);
  await window.waitForSelector('[role="menu"]');
};

/** Chooses `label` in the size menu and waits until the bar names it (the menu may open on a layout that is still settling). */
async function pickSize(window, label) {
  await window.waitUntil(`the bar to name ${label}`, async () => {
    if ((await shownSize(window)).name === label) return true;
    await openSizeMenu(window);
    await chooseMenuEntry(window, label);
    return (await shownSize(window)).name === label;
  }).catch(async (error) => {
    await window.screenshot("99-pick-size-failed");
    throw new StepFailure(`${error.message} The bar shows ${JSON.stringify(await shownSize(window))}.`);
  });
}

/**
 * Below the supported window (440 px, the Discussions panel hidden) the design bar folds the blocked
 * requests and full screen into a "More design controls" menu instead of clipping them.
 */
async function foldProbe(window) {
  await window.waitUntil("the Discussions panel to be hidden", async () => (await panelState(window)) === "hidden");
  await window.emulateViewport(440, 700);
  await window.waitForSelector('.design-bar button[aria-label="More design controls"]');
  const bar = await window.evaluate(`(() => {
    const bar = document.querySelector(".design-bar");
    const rects = [...bar.querySelectorAll(":scope > *")].map((element) => element.getBoundingClientRect());
    return { overflow: bar.scrollWidth - bar.clientWidth, right: bar.getBoundingClientRect().right, last: Math.max(...rects.map((rect) => rect.right)) };
  })()`);
  check(bar.overflow <= 0 && bar.last <= bar.right + 1, `At 440 px the design bar clips: ${JSON.stringify(bar)}.`);
  check(await window.evaluate(`document.querySelector(".design-bar .design-bar-text-button[aria-expanded]:not([aria-haspopup=menu])") === null`), "At 440 px the blocked-requests control is not folded into the menu.");
  await window.screenshot("16-fold-440");
  await window.click('.design-bar button[aria-label="More design controls"]');
  await window.waitForSelector('[role="menu"]');
  await window.screenshot("16-fold-440-menu");
  // CDN availability can change the count. This check exercises the folded control.
  await window.waitUntil("the folded menu to offer its blocked requests", () =>
    window.evaluate(`(() => {
      const item = [...document.querySelectorAll('[role="menu"] .ps-menu-item')]
        .find((item) => /^[1-9][0-9]* requests? blocked…$/.test(item.querySelector(".ps-menu-label")?.textContent ?? ""));
      if (!item || item.disabled) return false;
      item.click();
      return true;
    })()`),
  );
  await window.waitForSelector(".design-blocked-list");
  await window.screenshot("16-fold-440-blocked");
  await window.press("Escape");
  await window.waitUntil("the blocked list to close", () => window.evaluate(`document.querySelector(".design-blocked-list") === null`));
  await window.emulateViewport(null);
}

/**
 * The design bar: the tools Interact and Point as one group, a separator, then Tweaks,
 * Undo and Redo at its start; at its end the size control, full screen and the blocked-requests
 * shield last. Export is in the Design menu, not on the bar.
 */
async function assertBarOrder(window, where) {
  const order = await window.evaluate(`(() => {
    const bar = document.querySelector(${JSON.stringify(DESIGN_BAR)});
    const controls = [...bar.querySelectorAll(".design-tools > button, :scope > .design-bar-anchor, :scope > button, :scope > .design-bar-end > *")].map((element) => (element.matches(".design-bar-anchor, .ps-menu-button") ? element.firstElementChild : element));
    return controls.filter((element) => element.checkVisibility()).map((element) => ({
      label: element.getAttribute("aria-label") ?? element.textContent.trim(),
      text: element.textContent.trim(),
      left: element.getBoundingClientRect().left,
      right: element.getBoundingClientRect().right,
      icon: element.querySelector("svg") !== null,
    }));
  })()`);
  const barRight = await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}).getBoundingClientRect().right`);
  const labels = order.map((entry) => entry.label);
  check(
    order.length === 8 &&
      JSON.stringify(labels.slice(0, 5)) === JSON.stringify(["Interact", "Point", "Tweaks", "Undo", "Redo"]) &&
      /×|Fit width/.test(order[5].text) &&
      labels[6] === "Full screen" &&
      /requests? blocked$/.test(labels[7]),
    `${where}: the design bar holds ${JSON.stringify(labels)}; expected Interact, Point, Tweaks, Undo, Redo, size, Full screen, blocked requests.`,
  );
  check(
    await window.evaluate(`(() => {
      const bar = document.querySelector(${JSON.stringify(DESIGN_BAR)});
      const tools = bar.querySelector(".design-tools");
      const separator = bar.querySelector(".design-bar-separator");
      const tweaks = bar.querySelector('button[aria-label="Tweaks"]');
      return tools?.nextElementSibling === separator && separator?.nextElementSibling === tweaks.parentElement && bar.querySelector('button[aria-label="Export"]') === null;
    })()`),
    `${where}: the tools, a separator and Tweaks are not in a row, or the bar still has Export.`,
  );
  check(order.every((entry, index) => index === 0 || order[index - 1].left < entry.left), `${where}: the bar's controls are out of order.`);
  check(barRight - order[7].right <= 20 && order[7].icon, `${where}: the shield is not at the end of the bar with its icon.`);
}

/** The page has no horizontal scroll anywhere that matters. */
async function assertNoHorizontalScroll(window, where) {
  const overflow = await window.evaluate(`(() => {
    const root = document.documentElement;
    const surface = document.querySelector(".design-surface");
    return { page: root.scrollWidth - root.clientWidth, surface: surface === null ? 0 : surface.scrollWidth - surface.clientWidth };
  })()`);
  check(overflow.page <= 0 && overflow.surface <= 0, `${where}: horizontal overflow ${JSON.stringify(overflow)}.`);
}


/** The window sizes of the resize sweep: wide to the main window's minimum (900 x 600), and a short one. */
const SWEEP = [
  [1600, 900],
  [1200, 800],
  [1000, 800],
  [900, 800],
  [900, 600],
  [1200, 520],
];

/**
 * Resizes the window through the sweep and checks, at each size, that nothing clips or overlaps: the bar's controls lie
 * inside it and apart from each other, a fixed size stays centred in the stage and inside it, and
 * the page has no horizontal scroll. A screenshot is taken at each size.
 */
async function resizeSweep(window, label) {
  for (const [width, height] of SWEEP) {
    await window.emulateViewport(width, height);
    const found = await window.evaluate(`(() => {
      const rect = (element) => { const r = element.getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom }; };
      const bar = document.querySelector(".design-bar");
      const stage = document.querySelector(".design-stage");
      const box = document.querySelector(".design-frame-box");
      const controls = [...bar.querySelectorAll(":scope > *")].filter((element) => element.checkVisibility()).map((element) => ({ name: element.textContent.trim() || element.getAttribute("aria-label"), ...rect(element) }));
      const root = document.documentElement;
      return {
        bar: rect(bar),
        barOverflow: bar.scrollWidth - bar.clientWidth,
        controls,
        stage: rect(stage),
        box: rect(box),
        horizontal: root.scrollWidth - root.clientWidth,
        fit: stage.hasAttribute("data-fit"),
      };
    })()`);
    const where = `${label} at ${String(width)} x ${String(height)}`;
    check(found.horizontal <= 0 && found.barOverflow <= 0, `${where}: horizontal overflow ${JSON.stringify({ page: found.horizontal, bar: found.barOverflow })}.`);
    check(found.controls.length >= 2, `${where}: the design bar shows ${JSON.stringify(found.controls)}.`);
    found.controls.forEach((control, index) => {
      check(control.left >= found.bar.left - 1 && control.right <= found.bar.right + 1, `${where}: ${control.name} is clipped by the bar (${JSON.stringify([control, found.bar])}).`);
      const next = found.controls[index + 1];
      if (next !== undefined) check(control.right <= next.left + 1, `${where}: ${control.name} overlaps ${next.name}.`);
    });
    check(found.box.left >= found.stage.left - 1 && found.box.right <= found.stage.right + 1 && found.box.bottom <= found.stage.bottom + 1, `${where}: the frame leaves its stage ${JSON.stringify([found.box, found.stage])}.`);
    if (!found.fit) {
      const gaps = [found.box.left - found.stage.left, found.stage.right - found.box.right];
      check(Math.abs(gaps[0] - gaps[1]) <= 2, `${where}: the frame is not centred (gaps ${gaps.join(", ")}).`);
    }
    await window.screenshot(`15-sweep-${label}-${String(width)}x${String(height)}`);
  }
  await window.emulateViewport(null);
}

/**
 * The panel floats under both bars at every width. Done and the size control remain reachable.
 */
async function assertPanelBelowBars(window) {
  const viewport = await window.evaluate("({ width: innerWidth, height: innerHeight })");
  for (const width of [1400, 900, 760]) {
    await window.emulateViewport(width, 800);
    const found = await window.evaluate(`(() => {
      const hit = (selector) => {
        const element = document.querySelector(selector);
        if (element === null) return { found: false };
        const r = element.getBoundingClientRect();
        const top = document.elementFromPoint((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        return { found: true, visible: r.width > 0 && r.height > 0, reachable: top !== null && element.contains(top) };
      };
      const panel = document.querySelector("#shell-panel").getBoundingClientRect();
      const bar = document.querySelector(".design-bar").getBoundingClientRect();
      return {
        state: document.querySelector("#shell-panel").dataset.state,
        panelTop: panel.top,
        barBottom: bar.bottom,
        done: hit(${JSON.stringify(`${DESIGN_BUTTON} > .ps-button`)}),
        size: hit(${JSON.stringify(`${DESIGN_BAR} .design-bar-text-button[aria-haspopup="menu"]`)}),
      };
    })()`);
    const where = `Floated panel at ${String(width)} px`;
    check(found.state === "overlay", `${where}: the panel is ${JSON.stringify(found.state)}; expected it floated and open.`);
    check(found.panelTop >= found.barBottom, `${where}: the panel starts at ${String(found.panelTop)}, above the design bar's bottom ${String(found.barBottom)}.`);
    for (const name of ["done", "size"]) {
      check(found[name].found && found[name].visible && found[name].reachable, `${where}: ${name} is not visible and clickable ${JSON.stringify(found[name])}.`);
    }
    await window.screenshot(`03-panel-below-bars-${String(width)}`);
  }
  await window.emulateViewport(null);
  await window.waitUntil("the native viewport to return after the width checks", () =>
    window.evaluate(`innerWidth === ${viewport.width} && innerHeight === ${viewport.height}`));
}

async function assertPanelMovesWithoutResizing(window) {
  // In Fit width the iframe adopts the stage size after its ResizeObserver fires.
  const fittedSize = () => window.evaluate(`(() => {
    const stage = document.querySelector(".design-stage[data-fit]");
    const frame = stage?.querySelector(${JSON.stringify(DESIGN_FRAME)});
    if (!frame) return null;
    const box = frame.getBoundingClientRect();
    const room = stage.getBoundingClientRect();
    if (box.width < 1 || box.height < 1 || Math.abs(box.width - room.width) > 1 || Math.abs(box.height - room.height) > 1) return null;
    return [Math.round(box.width), Math.round(box.height)].join(" × ");
  })()`);
  const onSide = async (side) => {
    await window.waitForSelector(`#shell-panel[data-state="overlay"][data-side="${side}"]`);
    await window.waitUntil("the panel move to settle", () => window.evaluate(`
      [...document.querySelectorAll('#shell-navigator, .shell-main, #shell-panel')]
        .flatMap(region => region.getAnimations()).every(animation => animation.playState !== 'running')
    `));
  };
  await onSide("right");
  const before = await window.waitUntil("the fit-width preview to fill the stage before moving Discussions", fittedSize);
  const sameSize = (action) => window.waitUntil(`${action} to keep the preview at ${before}`, async () => (await fittedSize()) === before);
  const move = '#shell-panel button[data-region-move="panel"]';
  const center = (selector) => window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect();
    return rect?.width && rect.height ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null;
  })()`);
  const from = await window.waitUntil("the Discussions grip to be drawn", () => center(move));
  const panelLeft = await window.evaluate('document.querySelector("#shell-panel").getBoundingClientRect().left');
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...from });
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  await window.waitForSelector(".dock-preview");
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: from.x - 30, y: from.y, button: "left", buttons: 1 });
  // The target spans the outer shell, including Projects. Aim at the actual visible drop zone.
  const leftTarget = '.dock-preview .dock-target[data-edge="left"]';
  const to = await window.waitUntil("the left drop zone to be drawn", () => center(leftTarget));
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...to, button: "left", buttons: 1 });
  await window.waitForSelector('.dock-preview[data-dock-target="left"]');
  const duringDrag = await window.evaluate('document.querySelector("#shell-panel").getBoundingClientRect().left');
  check(Math.abs(duringDrag - panelLeft) < 1, `Discussions moved before release (left edge ${panelLeft} to ${duringDrag}).`);
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
  await onSide("left");
  await window.waitForSelector('#shell-navigator[data-side="left"]');
  await window.screenshot("03-discussions-left");
  await sameSize("moving Discussions");

  const navigatorDivider = '[aria-label="Navigator width"]';
  await window.evaluate(`document.querySelector(${JSON.stringify(navigatorDivider)}).focus()`);
  await window.press("End");
  await window.emulateViewport(900);
  await window.clickByName("Git", { role: "button" });
  await window.waitForSelector('#shell-git[data-state="overlay"]');
  await window.waitUntil("both design dock headers to have room", () => window.evaluate(`(() => {
    const discussions = document.querySelector('#shell-panel');
    const git = document.querySelector('#shell-git');
    return discussions.dataset.state === 'overlay' && discussions.getBoundingClientRect().right < git.getBoundingClientRect().left
      && git.getAnimations().every(animation => animation.playState !== 'running');
  })()`));
  await window.screenshot("03a-design-docks-at-900");
  await window.clickByName("Close Git", { role: "button" });
  await window.emulateViewport(null);
  await window.evaluate(`document.querySelector(${JSON.stringify(navigatorDivider)}).focus()`);
  await window.press("Enter");
  await onSide("left");

  await window.click(PANEL_TOGGLE);
  await window.waitUntil("Discussions to close", async () => (await panelState(window)) === "hidden");
  await sameSize("closing Discussions");
  await window.click(PANEL_TOGGLE);
  await onSide("left");
  await sameSize("opening Discussions");
  await window.evaluate(`document.querySelector(${JSON.stringify(move)}).focus()`);
  await window.press("ArrowRight");
  await onSide("right");
  await window.evaluate('document.querySelector(".design-surface").focus()');
}

export async function run(app) {
  const { window } = app;
  const online = await networkReachable();
  installDesignFixture(app.projectDirectory);
  const backendOnly = join(app.projectDirectory, ".specs", BACKEND_ONLY);
  mkdirSync(backendOnly, { recursive: true });
  writeFileSync(join(backendOnly, "requirements.md"), "# Backend only\n\nA specification of Markdown documents; no design anywhere.\n");
  const before = gitStatus(app.projectDirectory);
  const designBytes = readFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", CHECKOUT), "utf8");
  await addFixtureProject(app);

  // D67: a specification without designs shows no design control; the Markdown documents of one that
  // has designs show none either. The Discussions panel is pinned from here on (design mode floats it).
  await window.clickByName(BACKEND_ONLY, { role: "treeitem" });
  await window.waitUntil("the backend-only document", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes("Backend only") ?? false`),
    { timeout: 20_000 },
  );
  const withoutDesigns = await window.evaluate(`({
    button: document.querySelector(${JSON.stringify(DESIGN_BUTTON)}) !== null,
    bar: document.querySelector(${JSON.stringify(DESIGN_BAR)}) !== null,
    entries: [...document.querySelectorAll("button")].filter((button) => /design/i.test(button.textContent + (button.getAttribute("aria-label") ?? ""))).length,
  })`);
  check(!withoutDesigns.button && !withoutDesigns.bar && withoutDesigns.entries === 0, `A specification without designs shows design controls: ${JSON.stringify(withoutDesigns)}.`);
  await window.screenshot("00-backend-only");
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  // Both specifications have a Requirements tab. The Design tab belongs to the destination.
  await window.waitForName("Design", { role: "tab", timeout: 20_000 });
  await window.clickByName("Requirements", { role: "tab" });
  await window.waitUntil("the fixture's Requirements document", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes("E2E-001 Reading fixture") ?? false`),
    { timeout: 20_000 },
  );
  await window.screenshot("00-markdown-document");
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BUTTON)}) === null`), "A Markdown document shows the Design button.");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // SCN-462: the design opens rendered, its script ran, the Markdown pointer control is absent.
  await openDesign(window);
  await waitForDesignScript(window);
  const tokens = await inDesign(window, `getComputedStyle(document.getElementById("title")).color`);
  check(tokens === "rgb(11, 98, 214)", `The project-level stylesheet did not apply (heading colour ${tokens}).`);
  const button = await window.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BUTTON} > .ps-button`)})?.textContent ?? null`);
  check(button === "Design", `The split button's main action reads ${JSON.stringify(button)}; expected Design.`);
  check(
    await window.evaluate(`document.querySelector(".pointer-mode-control") === null`),
    "The Markdown pointer control shows for a design.",
  );
  check(
    await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}) === null`),
    "The design bar shows before Design was chosen (a design opens view only).",
  );
  await window.screenshot("01-view-only");

  // SCN-579 (files): opening wrote nothing to the project.
  check(gitStatus(app.projectDirectory) === before, "Opening the design changed the project's files.");
  check(
    readFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", CHECKOUT), "utf8") === designBytes,
    "Opening the design changed its bytes.",
  );

  // The design menu lists only what the document "…" menu does not: Open in browser, Export and Version history… (D62).
  await window.click(`${DESIGN_BUTTON} button[aria-label="More design actions"]`);
  await window.waitForSelector('[role="menu"]');
  const menu = await window.evaluate(
    `[...document.querySelectorAll('[role="menu"] .ps-menu-item')].map((item) => ({ label: item.querySelector(".ps-menu-label").textContent, disabled: item.disabled, title: item.title }))`,
  );
  const labels = menu.map((entry) => entry.label);
  check(
    JSON.stringify(labels) === JSON.stringify(["Open in browser", "Export", "Version history…"]),
    `The design menu lists ${JSON.stringify(menu)}.`,
  );
  check(menu.every((entry) => !entry.disabled), `The design menu holds a disabled item: ${JSON.stringify(menu)}.`);
  await window.screenshot("02-design-menu");
  await window.press("Escape");
  await window.waitUntil("the design menu to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  // Source in the View menu shows the source.
  await setReadingMode(window, "Source");
  await window.waitUntil("the source view", () => window.evaluate(`document.querySelector(".source-view, .source-text, pre") !== null && document.querySelector(${JSON.stringify(DESIGN_FRAME)}) === null`));
  await setReadingMode(window, "Read");
  await window.waitForSelector(DESIGN_FRAME);
  await waitForDesignScript(window);

  // Design mode: the bar, Done, and (SCN-463, SCN-464) the blocked requests.
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  const done = await window.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BUTTON} > .ps-button`)}).textContent`);
  check(done === "Done", `In design mode the main action reads ${JSON.stringify(done)}; expected Done.`);
  await window.waitUntil("the blocked requests to be counted", async () => (await blockedControlText(window)) !== null, { timeout: 15_000 });
  await window.screenshot("03-design-mode");
  await assertPanelMovesWithoutResizing(window);
  await assertPanelBelowBars(window);
  await window.press("Escape");
  await window.waitForSelector(`${DESIGN_BUTTON}:not([data-active])`);
  check((await panelState(window)) === "column", `After Done the panel is ${JSON.stringify(await panelState(window))}; expected it pinned.`);
  await window.screenshot("03-after-done");
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  // The rest of the scenario works without the panel beside the stage: hide it.
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("the Discussions panel to hide", async () => (await panelState(window)) === "hidden");
  await assertBarOrder(window, "Design mode");
  // Interact releases Point so the checks below exercise the design's own buttons and links.
  await window.clickByName("Interact", { role: "button" });
  check(await window.evaluate(`document.querySelector('${DESIGN_BAR} button[aria-label="Point"]')?.getAttribute("aria-pressed") === "false"`), "Interact left Point active.");
  const list = await blockedList(window);
  const has = (kind, fragment) => list.some((entry) => entry.kind === kind && entry.url.includes(fragment));
  check(has("Connection", "api.example.com"), `The blocked fetch is not listed: ${JSON.stringify(list)}.`);
  check(has("File", "outside.css") && list.find((entry) => entry.url.includes("outside.css")).reason === "Outside the project", `A file above the project is not listed as outside: ${JSON.stringify(list)}.`);
  check(has("File", ".git/config"), `The .git file is not listed: ${JSON.stringify(list)}.`);
  check(!list.some((entry) => entry.url.includes("tokens.css") || entry.url.includes("checkout.css")), `A file inside the project was blocked: ${JSON.stringify(list)}.`);
  if (online) {
    await window.waitUntil("the CDN script", async () => (await inDesign(window, `document.getElementById("cdn").textContent`)) === "cdn loaded", { timeout: 15_000 });
    check(
      !list.some((entry) => entry.url.includes("cdnjs") || entry.url.includes("fonts.googleapis")),
      `An allowed CDN request was blocked: ${JSON.stringify(list)}.`,
    );
  } else {
    console.log("    CDN script and Google Font: skipped (offline)");
  }

  // SCN-465: a script navigation leaves the design shown and lists the attempt.
  let held204;
  const sourceBefore =await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).src`);
  const blockedBeforeNavigation = await blockedControlText(window);
  const navigate = await designElementPoint(window, "#navigate");
  await window.clickAt(navigate.x, navigate.y);
  await window.waitUntil("the design to be shown after the navigation", async () =>
    (await inDesign(window, `document.getElementById("title")?.textContent`).catch(() => null)) === "Checkout",
  );
  // The shield refreshes on a 2 s timer in design mode; wait for the count to move instead of a fixed pause.
  await window.waitUntil("the shield to count the navigation", async () => (await blockedControlText(window)) !== blockedBeforeNavigation, { timeout: 8_000 });
  const afterNavigation = await blockedList(window);
  const sourceAfter = await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).src`);
  check(afterNavigation.some((entry) => entry.kind === "Navigation"), `The script navigation is not listed: ${JSON.stringify(afterNavigation)}.`);
  // The protocol lists the 204 it answered. A changed frame URL means the navigation committed
  // and the load backstop registered a new view; an unchanged one means the 204 held.
  held204 = sourceBefore === sourceAfter;
  console.log(`    script navigation: ${held204 ? "204 held on CEF (no commit, no reload)" : "committed; undone by the load backstop"}`);
  await window.screenshot("04-after-script-navigation");

  let size;
  // A link click opens that design in the reader; a fragment link scrolls; an external link shows a popover.
  const fragment = await designElementPoint(window, "#fragment");
  await window.clickAt(fragment.x, fragment.y);
  await window.waitUntil("the fragment link to scroll", async () => (await inDesign(window, `scrollY`)) > 100);
  await inDesign(window, `scrollTo(0, 0)`);
  await window.waitUntil("the design to scroll back", async () => (await inDesign(window, `scrollY`)) === 0);
  await new Promise((resolve) => setTimeout(resolve, 300));
  await clickDesignElementUntil(window, "#other", "the other design to open in the reader", async () =>
    (await inDesign(window, `document.getElementById("receipt")?.textContent`).catch(() => null)) === "Receipt",
  );
  await window.screenshot("05-other-design");
  // REQ-175.2: a design that declares `width=393` opens at 393 px wide (the iPhone 16), whatever the bar showed before.
  size = await shownSize(window);
  check(size.width === 393 && size.height === 852, `The design declaring width=393 opens at ${JSON.stringify(size)}.`);
  await openDesign(window, CHECKOUT);
  await window.screenshot("05-checkout-again");
  await waitForDesignScript(window);
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.click(`${DESIGN_BAR} button[aria-label="Point"]`);
  const externalPoint = await designElementPoint(window, "#external");
  await window.clickAt(externalPoint.x, externalPoint.y);
  await window.waitForSelector(".design-popover");
  const target = await window.evaluate(`document.querySelector(".design-link-target").textContent`);
  check(target === "https://example.com/help", `The external link's popover shows ${JSON.stringify(target)}.`);
  await window.waitForName("Open in browser", { role: "button" });
  await window.screenshot("05-external-link");
  await window.press("Escape");
  await window.waitUntil("the link popover to close", () => window.evaluate(`document.querySelector(".design-popover") === null`));
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BAR)}) !== null`), "Escape that closed a popover also left design mode.");

  // SCN-466: sizes. Checkout declares no width and no size was used yet in this specification: Fit width.
  size = await shownSize(window);
  check(size.dimensions === null && size.name === "Fit width", `A design without a declared width opens at ${JSON.stringify(size)}; expected Fit width.`);
  await openSizeMenu(window);
  await window.screenshot("06-size-menu");
  await chooseMenuEntry(window, "iPhone 16");
  size = await shownSize(window);
  check(size.width === 393 && size.height === 852 && size.dimensions === "393 × 852" && size.name === "iPhone 16", `iPhone 16 shows ${JSON.stringify(size)}.`);
  await window.screenshot("07-iphone-16");
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Rotate");
  size = await shownSize(window);
  check(size.width === 852 && size.height === 393 && size.dimensions === "852 × 393", `Rotate shows ${JSON.stringify(size)}.`);
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Custom…");
  await window.waitForSelector(".design-custom-size");
  for (const [index, value] of ["1000", "700"].entries()) {
    await window.click(`.design-custom-size label:nth-of-type(${String(index + 1)}) input`);
    await window.press("a", { ctrl: true });
    await window.type(value);
  }
  await window.screenshot("08-custom-size");
  await window.clickByName("Apply", { role: "button" });
  size = await shownSize(window);
  check(size.width === 1000 && size.height === 700 && size.name === "Custom", `Custom shows ${JSON.stringify(size)}.`);
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Fit width");
  size = await shownSize(window);
  check(size.dimensions === null && size.name === "Fit width", `Fit width shows ${JSON.stringify(size)}.`);
  await openSizeMenu(window);
  const rotateDisabled = await window.evaluate(
    `[...document.querySelectorAll('[role="menu"] .ps-menu-item')].find((item) => item.querySelector(".ps-menu-label").textContent === "Rotate").disabled`,
  );
  check(rotateDisabled, "Rotate should be disabled for Fit width.");
  await window.press("Escape");
  // 1920 × 1080 in a narrow window is scaled, and the scale shows.
  await window.emulateViewport(900, 800);
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Full HD");
  size = await shownSize(window);
  check(size.width === 1920 && size.scale !== null && size.shownWidth < 900, `Full HD in a 900 px window shows ${JSON.stringify(size)}.`);
  await assertNoHorizontalScroll(window, "Full HD at 900 px");
  await window.screenshot("09-full-hd-scaled-900");
  await window.emulateViewport(null);
  // The size is kept per design while the app runs.
  await pickSize(window, "iPhone 16");
  size = await shownSize(window);
  check(size.name === "iPhone 16", `The size kept per design shows ${JSON.stringify(size)}; expected iPhone 16.`);
  await resizeSweep(window, "iphone");
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Fit width");
  await resizeSweep(window, "fit");
  await foldProbe(window);
  await pickSize(window, "Pixel 10");

  // REQ-175.2: a design that declares no width opens at the size last used in its specification.
  await openDesign(window, PLAIN);
  await window.waitUntil("the plain design", async () => (await inDesign(window, `document.getElementById("plain")?.textContent`).catch(() => null)) === "Plain");
  size = await shownSize(window);
  check(size.width === 412 && size.height === 924, `A design without a declared width opens at ${JSON.stringify(size)}; expected the last size used, the Pixel 10.`);
  await window.screenshot("17-last-size-used");
  await openDesign(window, CHECKOUT);
  await waitForDesignScript(window);
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.click(`${DESIGN_BAR} button[aria-label="Point"]`);
  // D66: a 1 px edge in the semantic border colour around the frame, and thin scrollbars that only the served copy carries.
  const edge = await window.evaluate(`(() => {
    const style = getComputedStyle(document.querySelector(".design-frame-box"));
    return { width: style.outlineWidth, style: style.outlineStyle, color: style.outlineColor };
  })()`);
  // A CSS pixel is drawn as a whole device pixel: 0.8 CSS px at a display scale of 125 %.
  check(parseFloat(edge.width) > 0.5 && parseFloat(edge.width) <= 1 && edge.style === "solid" && edge.color !== "rgba(0, 0, 0, 0)", `The frame's edge is ${JSON.stringify(edge)}.`);
  const scrollbars = await inDesign(window, `getComputedStyle(document.documentElement).scrollbarWidth`);
  check(scrollbars === "thin", `The design's scrollbars are ${JSON.stringify(scrollbars)}; expected thin.`);
  check(
    readFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", CHECKOUT), "utf8") === designBytes,
    "Showing the design in design mode changed its file (the scrollbar style belongs to the served copy only).",
  );

  // SCN-467: full screen hides the navigator, bars and Discussions; Esc leaves it, a second Esc leaves design mode.
  await window.focusApplicationPage();
  await window.press("F11");
  await window.waitForSelector(".design-floating-bar");
  const chrome = await window.evaluate(`({
    navigator: document.querySelector("#shell-navigator").dataset.state,
    panel: document.querySelector("#shell-panel").dataset.state,
    documentBar: document.querySelector(".document-bar") !== null,
    designBar: document.querySelector(".design-bar") !== null,
  })`);
  check(chrome.navigator === "hidden" && chrome.panel === "hidden" && !chrome.documentBar && !chrome.designBar, `Full screen shows ${JSON.stringify(chrome)}.`);
  await window.screenshot("10-full-screen");
  await window.press("Escape");
  await window.waitUntil("full screen to end", () => window.evaluate(`document.querySelector(".design-floating-bar") === null && document.querySelector(".design-bar") !== null`));
  check(await window.evaluate(`document.querySelector(".document-bar") !== null`), "The document bar did not return after full screen.");
  await window.press("Escape");
  await window.waitUntil("design mode to end", () => window.evaluate(`document.querySelector(".design-bar") === null`));
  const idle = await window.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BUTTON} > .ps-button`)}).textContent`);
  check(idle === "Design", `After the second Escape the button reads ${JSON.stringify(idle)}.`);

  // Light and dark at 1400 and 900 px, with no horizontal scroll.
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.click(`${DESIGN_BAR} button[aria-label="Point"]`);
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 800);
      await assertNoHorizontalScroll(window, `${appearance} at ${String(width)} px`);
      await assertBarOrder(window, `${appearance} at ${String(width)} px`);
      await window.screenshot(`11-${appearance.toLowerCase()}-${String(width)}`);
    }
    await window.emulateViewport(null);
  }
  await window.setAppearance("Light");

  // SCN-488: in a project not marked trusted the design renders without scripts and with the note.
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] .tree-row-project`);
  await window.click(`button[aria-label="Actions for ${FIXTURE_PROJECT_NAME}"]`);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Stop trusting project");
  await window.waitUntil("the project to stop being trusted", async () =>
    (await window.evaluate(`document.querySelector(".tree-row-project")?.textContent ?? ""`)).length > 0,
  );
  const errorsBefore = app.consoleErrors.length;
  await openDesign(window);
  await window.waitForSelector(".design-note");
  await window.screenshot("12-untrusted-loaded");
  console.log(`    console errors raised by opening the untrusted design: ${String(app.consoleErrors.length - errorsBefore)}`);
  const note = await window.evaluate(`document.querySelector(".design-note").textContent`);
  check(note.trim() === "Trust project…", `The untrusted bar reads ${JSON.stringify(note)}; expected only the Trust project… button.`);
  const sandbox = await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).getAttribute("sandbox")`);
  check(sandbox === "", `An untrusted design's frame has sandbox ${JSON.stringify(sandbox)}; expected an empty one.`);
  check((await inDesign(window, `document.getElementById("status").textContent`)) === "Waiting for the script", "An untrusted design ran its script.");
  await window.screenshot("12-untrusted");
  // A link navigation in an untrusted project is undone and listed.
  const untrustedLink = await designElementPoint(window, "#external");
  await window.clickAt(untrustedLink.x, untrustedLink.y);
  await new Promise((resolve) => setTimeout(resolve, 2_000));
  await window.screenshot("12-untrusted-after-link-click");
  await window.waitUntil("the frame to come back to the design", async () =>
    (await inDesign(window, `document.getElementById("title")?.textContent`)) === "Checkout",
  );
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.click(`${DESIGN_BAR} button[aria-label="Point"]`);
  await window.waitUntil("the untrusted link navigation to be listed", async () => (await blockedControlText(window)) !== null, { timeout: 15_000 });
  await window.screenshot("13-untrusted-listed");
  await window.clickByName("Trust project…", { role: "button" });
  await waitForDesignScript(window);
  await window.waitUntil("the note to go", () => window.evaluate(`document.querySelector(".design-note") === null`));
  await window.screenshot("14-trusted-again");
}

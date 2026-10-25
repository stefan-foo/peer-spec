// SPEC-024 T1.5, the design in the reader (SCN-462 to SCN-467, SCN-488, SCN-579): a design of a
// trusted project opens rendered with its script run and its files loaded, a navigation by script
// is undone and listed, a link click opens another design in the reader, blocked requests are
// listed, the size control (devices, Rotate, Custom, Fit width, the scale), full screen and the
// Esc order; in an untrusted project the design shows without scripts and the note, and Trust…
// reloads it with scripts. Opening a design writes nothing to the project. Checks that need the
// network report "skipped (offline)" in the log instead of failing.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";
import {
  blockedControlText,
  blockedList,
  CHECKOUT,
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

export const name = "design-view";
export const description =
  "a design renders with its script and files, blocked requests are listed, a script navigation is undone, links, sizes, full screen and Esc, an untrusted project shows no scripts until Trust…; opening writes nothing";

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
  await window.focusApplicationPage();
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("the Discussions panel to hide", () => window.evaluate(`document.querySelector("#shell-panel").dataset.state === "hidden"`));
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
  await chooseMenuEntry(window, "5 requests blocked…");
  await window.waitForSelector(".design-blocked-list");
  await window.screenshot("16-fold-440-blocked");
  await window.press("Escape");
  await window.waitUntil("the blocked list to close", () => window.evaluate(`document.querySelector(".design-blocked-list") === null`));
  await window.emulateViewport(null);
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
 * Resizes the window through the sweep with the Discussions panel pinned (the least room the
 * design bar gets) and checks, at each size, that nothing clips or overlaps: the bar's controls lie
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

export async function run(app) {
  const { window } = app;
  const online = await networkReachable();
  installDesignFixture(app.projectDirectory);
  const before = gitStatus(app.projectDirectory);
  const designBytes = readFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", CHECKOUT), "utf8");
  await addFixtureProject(app);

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

  // The design menu: Open in browser and the standalone export wait for their tasks; Show source works.
  await window.click(`${DESIGN_BUTTON} button[aria-label="More design actions"]`);
  await window.waitForSelector('[role="menu"]');
  const menu = await window.evaluate(
    `[...document.querySelectorAll('[role="menu"] .ps-menu-item')].map((item) => ({ label: item.querySelector(".ps-menu-label").textContent, disabled: item.disabled, title: item.title }))`,
  );
  check(
    JSON.stringify(menu.map((entry) => entry.label)) === JSON.stringify(["Open in browser", "Save as standalone HTML…", "Show source"]),
    `The design menu lists ${JSON.stringify(menu)}.`,
  );
  check(menu[0].disabled && menu[1].disabled && menu[0].title !== "" && menu[1].title !== "", "Open in browser and Save as standalone HTML… should be disabled with a tooltip.");
  check(!menu[2].disabled, "Show source should be enabled.");
  await window.screenshot("02-design-menu");
  await chooseMenuEntry(window, "Show source");
  await window.waitUntil("the source view", () => window.evaluate(`document.querySelector(".source-view, .source-text, pre") !== null && document.querySelector(${JSON.stringify(DESIGN_FRAME)}) === null`));
  await window.clickByName("Read", { role: "radio" });
  await window.waitForSelector(DESIGN_FRAME);
  await waitForDesignScript(window);

  // Design mode: the bar, Done, and (SCN-463, SCN-464) the blocked requests.
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  const done = await window.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BUTTON} > .ps-button`)}).textContent`);
  check(done === "Done", `In design mode the main action reads ${JSON.stringify(done)}; expected Done.`);
  await window.waitUntil("the blocked requests to be counted", async () => (await blockedControlText(window)) !== null, { timeout: 15_000 });
  await window.screenshot("03-design-mode");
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
  const navigate = await designElementPoint(window, "#navigate");
  await window.clickAt(navigate.x, navigate.y);
  await window.waitUntil("the design to be shown after the navigation", async () =>
    (await inDesign(window, `document.getElementById("title")?.textContent`).catch(() => null)) === "Checkout",
  );
  await window.waitUntil("the navigation to settle", () => new Promise((resolve) => setTimeout(() => resolve(true), 1_500)));
  const afterNavigation = await blockedList(window);
  const sourceAfter = await window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).src`);
  check(afterNavigation.some((entry) => entry.kind === "Navigation"), `The script navigation is not listed: ${JSON.stringify(afterNavigation)}.`);
  // The protocol lists the 204 it answered. A changed frame URL means the navigation committed
  // and the load backstop registered a new view; an unchanged one means the 204 held.
  held204 = sourceBefore === sourceAfter;
  console.log(`    script navigation: ${held204 ? "204 held on CEF (no commit, no reload)" : "committed; undone by the load backstop"}`);
  await window.screenshot("04-after-script-navigation");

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
  await openDesign(window, CHECKOUT);
  await waitForDesignScript(window);
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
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

  // SCN-466: sizes.
  await openSizeMenu(window);
  await window.screenshot("06-size-menu");
  await chooseMenuEntry(window, "iPhone 16");
  let size = await shownSize(window);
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
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await resizeSweep(window, "iphone");
  await openSizeMenu(window);
  await chooseMenuEntry(window, "Fit width");
  await resizeSweep(window, "fit");
  await foldProbe(window);
  await pickSize(window, "iPhone 16");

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
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 800);
      await assertNoHorizontalScroll(window, `${appearance} at ${String(width)} px`);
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
  check(note.includes("Scripts are off until you trust this project") && note.includes("Trust…"), `The untrusted note reads ${JSON.stringify(note)}.`);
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
  await window.waitUntil("the untrusted link navigation to be listed", async () => (await blockedControlText(window)) !== null, { timeout: 15_000 });
  await window.screenshot("13-untrusted-listed");
  await window.clickByName("Trust…", { role: "button" });
  await waitForDesignScript(window);
  await window.waitUntil("the note to go", () => window.evaluate(`document.querySelector(".design-note") === null`));
  await window.screenshot("14-trusted-again");
}

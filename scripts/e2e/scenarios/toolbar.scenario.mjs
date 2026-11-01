// The title bar (breadcrumb with the specification switcher, search field, agent status, Discussions
// toggle, app menu) and the document bar (tabs, Documents pop-up, Read | Source, zoom, View menu) at the
// default size (1200 x 800), maximized and narrow, and Home's title bar.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { listedDocuments, openDocumentsPopover, searchDocuments } from "./documents-steps.mjs";
import {
  addFixtureProject,
  assertHomeTitleBar,
  FIXTURE_FILE_TABS,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  selectedFileTab,
  titleBarContents,
} from "./fixture-project.mjs";

export const name = "toolbar";
export const description = "read the title bar's breadcrumb, specification switcher, search field and app menu, the document bar's tabs, Documents pop-up and View menu, the shrink order down to 900 px without wrapping, then Home's title bar";
/** Runs alone: it maximizes and restores the OS window. */
export const exclusive = true;

/** The specification name, the tabs and which of them the strip's box cuts off, read in the page. */
const titleBarLayout = `(() => {
  const name = document.querySelector(".titlebar-content .titlebar-crumb-name");
  const strip = document.querySelector(".document-bar .file-strip");
  const stripRight = strip?.getBoundingClientRect().right ?? 0;
  const tabs = [...document.querySelectorAll('.document-bar .file-strip [role="tab"]')];
  return {
    title: name?.textContent ?? null,
    titleCut: name !== null && name.scrollWidth > name.clientWidth,
    tabs: tabs.map((tab) => tab.textContent),
    // A tab whose box ends beyond the strip is clipped by it.
    clipped: tabs.filter((tab) => tab.getBoundingClientRect().right > stripRight + 0.5).map((tab) => tab.textContent),
  };
})()`;

/** The name is whole and the tabs list the quick documents and the Documents pop-up, whole, with the shown one selected. */
async function checkTitleBar(window, shown) {
  const agents = await window.evaluate(`(() => {
    const bar = document.querySelector(".titlebar-content");
    return {
      status: bar.querySelectorAll(".agent-status-button").length,
      oldButtons: [...bar.querySelectorAll("button")].filter((button) => /^(Notifications|Activity)(,|$)/.test(button.getAttribute("aria-label") ?? "")).length,
      bell: bar.querySelectorAll(".notification-bell, .notification-inbox, .activity-button-icon").length,
    };
  })()`);
  if (agents.status !== 1 || agents.oldButtons !== 0 || agents.bell !== 0) {
    throw new StepFailure(`Expected one agent status item and no bell or Activity button: ${JSON.stringify(agents)}.`);
  }
  const layout = await window.evaluate(titleBarLayout);
  if (layout.title !== FIXTURE_SPECIFICATION) {
    throw new StepFailure(`The breadcrumb reads ${JSON.stringify(layout.title)}; expected ${JSON.stringify(FIXTURE_SPECIFICATION)}.`);
  }
  if (layout.titleCut) throw new StepFailure("The specification name ends in an ellipsis.");
  if (JSON.stringify(layout.tabs) !== JSON.stringify(FIXTURE_FILE_TABS)) {
    throw new StepFailure(`The document tabs read ${layout.tabs.join(" · ")}; expected ${FIXTURE_FILE_TABS.join(" · ")} (everything fits).`);
  }
  if (layout.clipped.length > 0) throw new StepFailure(`The document tabs clip ${layout.clipped.join(", ")}.`);
  const selected = await selectedFileTab(window);
  if (selected !== shown) throw new StepFailure(`The document tabs select ${JSON.stringify(selected)}; expected ${JSON.stringify(shown)}.`);
  return layout;
}

/** The View menu's entries as drawn: label, secondary value, shortcut, whether it is disabled and which mode is checked. */
const viewMenuEntries = `[...document.querySelectorAll(".ps-menu-item")].map((item) => ({
  label: item.querySelector(".ps-menu-label")?.textContent ?? "",
  checked: item.getAttribute("aria-checked"),
  detail: item.querySelector(".ps-menu-detail")?.textContent ?? null,
  shortcut: item.querySelector(".ps-menu-shortcut")?.textContent ?? null,
  disabled: item.disabled,
}))`;

/** The View menu holds Read and Source (Read checked), the zoom value, zoom in and out, Open in editor and Reveal. */
async function checkViewMenu(window) {
  await window.click('.document-bar button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  // Open and Reveal wait for the shown file; a disabled entry here means the file is not settled yet.
  await window.waitUntil("Open in editor and Reveal to be enabled", async () => {
    const entries = await window.evaluate(viewMenuEntries);
    return entries.filter((entry) => entry.label === "Open in editor" || entry.label.startsWith("Reveal in ")).every((entry) => !entry.disabled);
  });
  const entries = await window.evaluate(viewMenuEntries);
  const labels = entries.map((entry) => entry.label);
  const expected = ["Read", "Source", "Zoom", "Zoom out", "Zoom in", "Actual size", "Find in document", "Open in editor"];
  if (JSON.stringify(labels.slice(0, 8)) !== JSON.stringify(expected) || !labels[8]?.startsWith("Reveal in ") || labels.length !== 9) {
    throw new StepFailure(`The View menu lists ${labels.join(" · ")}; expected ${expected.join(" · ")} · Reveal in …`);
  }
  if (entries[2].detail !== "100%") throw new StepFailure(`The View menu shows zoom ${entries[2].detail}; expected 100%.`);
  if (entries[0].checked !== "true" || entries[1].checked !== "false") {
    throw new StepFailure(`The View menu checks Read ${entries[0].checked} and Source ${entries[1].checked}; expected Read checked.`);
  }
  for (const label of ["Read", "Source", "Zoom out", "Zoom in", "Actual size"]) {
    if (!entries.find((entry) => entry.label === label)?.shortcut) throw new StepFailure(`${label} shows no shortcut.`);
  }
  await window.screenshot("02-view-menu");
  await window.press("Escape");
  await window.waitUntil("the View menu to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  return entries;
}

/** Arrow keys move between tabs, Enter opens one, and Ctrl+Tab and Ctrl+Shift+Tab step through the documents. */
async function checkFileKeys(window) {
  await window.clickByName("Requirements", { role: "tab" });
  await window.press("ArrowRight");
  const focused = await window.evaluate(`document.activeElement?.getAttribute("role") === "tab" ? document.activeElement.textContent : null`);
  if (focused !== "Design") throw new StepFailure(`ArrowRight moved the focus to ${JSON.stringify(focused)}; expected "Design".`);
  if ((await selectedFileTab(window)) !== "Requirements") throw new StepFailure("An arrow key opened a file; only Enter or Space may.");
  await window.press("Enter");
  await window.waitUntil("Design to be selected", async () => (await selectedFileTab(window)) === "Design");
  // The strip's commands are re-registered after the render that shows the new tab; a key sent in
  // that gap steps from the previous file (about one frame; no person is that fast).
  await new Promise((resolve) => setTimeout(resolve, 250));
  await window.press("Tab", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+Tab to select Requirements", async () => (await selectedFileTab(window)) === "Requirements");
  await new Promise((resolve) => setTimeout(resolve, 250));
  await window.press("Tab", { ctrl: true });
  await window.waitUntil("Ctrl+Tab to select Design", async () => (await selectedFileTab(window)) === "Design");
  await window.clickByName("Requirements", { role: "tab" });
  await window.waitUntil("Requirements to be selected", async () => (await selectedFileTab(window)) === "Requirements");
}

/** Extra documents of another format beside the conventional three, so the switcher has folders and a filter. */
const EXTRA_DOCUMENTS = ["api.md", "data-model.md", "glossary.md", "adrs/ADR-001-opening.md", "adrs/ADR-002-closing.md", "openapi.yaml", "notes/overview.md"];

function addExtraDocuments(app) {
  const specification = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  for (const path of EXTRA_DOCUMENTS) {
    const file = join(specification, ...path.split("/"));
    mkdirSync(join(file, ".."), { recursive: true });
    writeFileSync(file, path.endsWith(".md") ? `# ${path}\n\nA fixture document.\n` : "openapi: 3.0.0\n");
  }
}

/** The Documents pop-up opens on the folder tree, searches by name or path, and opens a file named on its tab. */
async function checkSwitcher(window) {
  await openDocumentsPopover(window);
  // The tree lists the shown document and the others (the recently read ones are also in the Recent group above it); only the
  // folders holding the shown document are open.
  const rows = (await listedDocuments(window)).filter((row) => !row.recent);
  const expected = [
    "requirements.md", "design.md", "tasks.md", "api.md", "data-model.md", "glossary.md", "adrs", "notes", "openapi.yaml",
  ];
  if (JSON.stringify(rows.map((row) => row.path)) !== JSON.stringify(expected)) {
    throw new StepFailure(`The Documents pop-up lists ${rows.map((row) => row.path).join(" · ")}; expected ${expected.join(" · ")}.`);
  }
  if (rows.find((row) => row.shown)?.path !== "requirements.md") throw new StepFailure("The Documents pop-up does not mark the shown document.");
  if (rows.some((row) => row.expanded)) throw new StepFailure("The Documents pop-up opens a folder that does not hold the shown document.");
  await window.screenshot("05-document-switcher");
  // The whole relative path finds its file.
  const byPath = (await searchDocuments(window, "adrs/ADR-001-opening.md")).map((match) => match.path);
  if (JSON.stringify(byPath) !== JSON.stringify(["adrs/ADR-001-opening.md"])) throw new StepFailure(`Searching a document's path finds ${byPath.join(" · ")}.`);
  const matches = (await searchDocuments(window, "adr")).map((match) => match.path);
  // Best match first: Enter below opens the first, ADR-001.
  if (matches[0] !== "adrs/ADR-001-opening.md" || matches.length !== 2) {
    throw new StepFailure(`Searching "adr" finds ${matches.join(" · ")}; expected the two decision records.`);
  }
  await window.screenshot("06-document-switcher-filtered");
  await window.press("Enter");
  await window.waitUntil("the reader to show ADR-001", () => window.evaluate(`document.querySelector(".file-strip-switcher .file-strip-label")?.textContent === "adrs/ADR-001-opening.md"`));
  await window.waitUntil("the Documents pop-up to close", () => window.evaluate(`document.querySelector(".documents-popover") === null`));
  if ((await selectedFileTab(window)) !== "adrs/ADR-001-opening.md") throw new StepFailure("The switcher does not name the opened document as the selected tab.");
  await window.screenshot("07-switcher-names-document");
  await window.clickByName("Requirements", { role: "tab" });
  await window.waitUntil("Requirements to be selected", async () => (await selectedFileTab(window)) === "Requirements");
}

/** Emulates a window of `width` x `height` CSS pixels, so the layout responds as at that size. */
async function viewport(window, width, height) {
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
}

/**
 * Both bars at the current size: each is one row (every part inside the bar's box and none over its
 * neighbour), and the search field keeps at least 120 px. The agent status shows its words, or its
 * count alone once the bar is short.
 */
const barLayout = `(() => {
  const problems = [];
  const check = (barSelector, rowSelector, height) => {
    const bar = document.querySelector(barSelector);
    const row = document.querySelector(rowSelector);
    const edge = row.getBoundingClientRect();
    if (Math.abs(bar.getBoundingClientRect().height - height) > 0.5) problems.push(barSelector + " is " + bar.getBoundingClientRect().height + " px tall; expected " + height);
    // The start and end groups flow as part of the row in a narrow bar (display: contents), so their parts count as its own.
    const items = [...row.children].flatMap((child) => (getComputedStyle(child).display === "contents" ? [...child.children] : [child]));
    const boxes = items
      .map((item) => ({ name: item.className || item.tagName, box: item.getBoundingClientRect() }))
      .filter(({ box }) => box.width > 0)
      .sort((a, b) => a.box.left - b.box.left);
    boxes.forEach(({ name, box }, index) => {
      if (box.right > edge.right + 0.5) problems.push(name + " overflows " + barSelector);
      if (box.top < edge.top - 0.5 || box.bottom > edge.bottom + 0.5) problems.push(name + " wraps out of " + barSelector);
      const next = boxes[index + 1];
      if (next !== undefined && next.box.left < box.right - 0.5) problems.push(name + " overlaps " + next.name);
    });
  };
  check(".titlebar-content", ".titlebar-content .toolbar", 40);
  check(".document-bar", ".document-bar", 36);
  const tabs = [...document.querySelectorAll('.document-bar .file-strip [role="tab"]')];
  const strip = document.querySelector(".document-bar .file-strip").getBoundingClientRect();
  for (const tab of tabs) if (tab.getBoundingClientRect().right > strip.right + 0.5) problems.push("tab " + tab.textContent + " is cut by the strip");
  const searchBox = document.querySelector(".titlebar-search").getBoundingClientRect();
  const search = searchBox.width;
  if (search < 119.5) problems.push("the search field is " + search + " px wide; the minimum is 120");
  // From 1000 px the field is centred in the toolbar, at 260 px while there is room.
  const toolbarBox = document.querySelector(".titlebar-content .toolbar").getBoundingClientRect();
  const toolbarStyle = getComputedStyle(document.querySelector(".titlebar-content .toolbar"));
  const centre = (toolbarBox.left + parseFloat(toolbarStyle.paddingLeft) + toolbarBox.right - parseFloat(toolbarStyle.paddingRight)) / 2;
  if (document.querySelector(".titlebar-content").getBoundingClientRect().width >= 1000 && Math.abs((searchBox.left + searchBox.right) / 2 - centre) > 1) {
    problems.push("the search field is not centred in the title bar (" + (searchBox.left + searchBox.right) / 2 + " against " + centre + ")");
  }
  const words = document.querySelector(".agent-status .agent-status-words");
  const count = document.querySelector(".agent-status .agent-status-count");
  const shown = (element) => element !== null && getComputedStyle(element).display !== "none";
  return {
    problems,
    search,
    name: document.querySelector(".titlebar-crumb-name").getBoundingClientRect().width,
    status: shown(words) ? "words" : shown(count) ? "count" : "icon",
    tabs: tabs.map((tab) => tab.textContent),
  };
})()`;

/** The title bar and the document bar at 1500 x 800 (search field centred), 1200 x 800, 1000 x 700 and 900 x 700, dark and light: parts shorten in order, none wraps or overflows. */
async function checkNarrowTitleBar(window) {
  const theme = await window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);
  try {
    for (const [width, height] of [[1500, 800], [1200, 800], [1000, 700], [900, 700]]) {
      await viewport(window, width, height);
      await new Promise((resolve) => setTimeout(resolve, 300));
      const state = await window.evaluate(barLayout);
      if (state.problems.length > 0) {
        throw new StepFailure(`At ${String(width)} px the bars: ${state.problems.join("; ")}.`);
      }
      console.log(`    ${String(width)} px: search ${String(Math.round(state.search))} px, name ${String(Math.round(state.name))} px, agent status ${state.status}, tabs ${state.tabs.join(" · ")}`);
      await window.screenshot(`08-toolbar-${String(width)}`);
      await window.evaluate(`document.documentElement.dataset.theme = "light"`);
      await window.screenshot(`08-toolbar-${String(width)}-light`);
      await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
    }
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
    await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
  }
}

/** The search field's box and the box of the agent status slot, as drawn. */
const searchBox = `(() => {
  const search = document.querySelector(".titlebar-content .titlebar-search").getBoundingClientRect();
  const slot = document.querySelector(".titlebar-content .agent-status").getBoundingClientRect();
  return { left: search.left, width: search.width, top: search.top, slotWidth: slot.width };
})()`;

const sameBox = (first, second) => Object.keys(first).every((key) => Math.abs(first[key] - second[key]) <= 0.5);

/**
 * The search field never moves: it sits where it does whatever the agents do. The agent status
 * keeps a slot of one width, so a status with words (needs you, running) is shown by adding its
 * segments to the idle button, without changing the page's state; the field must not move.
 */
async function checkSearchFieldStaysPut(window) {
  const idle = await window.evaluate(searchBox);
  await window.evaluate(`(() => {
    const button = document.querySelector(".titlebar-content .agent-status-button");
    button.querySelector(".agent-status-glyph").style.display = "none";
    const added = document.createElement("span");
    added.id = "e2e-simulated-status";
    added.style.display = "contents";
    added.innerHTML = '<span class="agent-status-segment" data-kind="needs-you"><span class="agent-status-dot"></span><span class="agent-status-words">12 need you</span><span class="agent-status-count">12</span></span><span class="agent-status-segment" data-kind="running"><span class="agent-status-words">3 working</span><span class="agent-status-count">3</span></span>';
    button.append(added);
  })()`);
  try {
    const busy = await window.evaluate(searchBox);
    if (!sameBox(idle, busy)) {
      throw new StepFailure(`The search field moved when the agent status showed words: ${JSON.stringify(idle)} then ${JSON.stringify(busy)}.`);
    }
    await window.screenshot("01c-agent-status-simulated");
  } finally {
    await window.evaluate(`(() => {
      document.getElementById("e2e-simulated-status")?.remove();
      document.querySelector(".titlebar-content .agent-status-glyph").style.display = "";
    })()`);
  }
  return idle;
}

/** The menu's rows as drawn: label (without a second line), secondary value, checked state and whether disabled. */
const menuRows = `[...document.querySelectorAll(".ps-menu-item")].map((item) => ({
  label: item.getAttribute("aria-label") ?? item.querySelector(".ps-menu-label")?.textContent ?? "",
  detail: item.querySelector(".ps-menu-detail")?.textContent ?? null,
  checked: item.getAttribute("aria-checked"),
  disabled: item.disabled,
}))`;

/** The breadcrumb opens the switcher: a filter field, the project's specifications (the shown one checked) and the project's actions. */
async function checkSpecificationSwitcher(window) {
  await window.click(".titlebar-crumb-specification");
  await window.waitForSelector(".ps-menu-filter-field");
  const label = await window.evaluate(`document.querySelector(".ps-menu-filter-field").getAttribute("aria-label")`);
  if (label !== "Filter specifications") throw new StepFailure(`The switcher's filter field is named ${JSON.stringify(label)}.`);
  const rows = await window.evaluate(menuRows);
  const headers = await window.evaluate(`[...document.querySelectorAll(".ps-menu-header")].map((header) => header.textContent)`);
  if (!headers.includes(FIXTURE_PROJECT_NAME)) throw new StepFailure(`The switcher's sections are ${headers.join(" · ")}; expected the project ${FIXTURE_PROJECT_NAME}.`);
  const labels = rows.map((row) => row.label);
  for (const expected of [FIXTURE_SPECIFICATION, "Open project page", "Add specification…", "Refresh project"]) {
    if (!labels.includes(expected)) throw new StepFailure(`The switcher lists ${labels.join(" · ")}; expected it to include ${expected}.`);
  }
  if (rows.find((row) => row.checked === "true")?.label !== FIXTURE_SPECIFICATION) throw new StepFailure("The switcher does not check the shown specification.");
  await window.screenshot("09-specification-switcher");
  await window.click(".ps-menu-filter-field");
  await window.type("zzz-no-such-specification");
  await window.waitUntil("the switcher to filter", async () => {
    const filtered = await window.evaluate(menuRows);
    return filtered.some((row) => row.label === "No matching specifications") && !filtered.some((row) => row.label === FIXTURE_SPECIFICATION);
  });
  await window.screenshot("10-specification-switcher-filtered");
  await window.press("Escape");
  await window.waitUntil("the switcher to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  // Ctrl+P opens it from the keyboard.
  await window.press("p", { ctrl: true });
  await window.waitForSelector(".ps-menu-filter-field");
  await window.press("Escape");
  await window.waitUntil("the switcher to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
}

/** The search field opens the command palette. */
async function checkSearchField(window) {
  await window.click(".titlebar-search");
  await window.waitForSelector("dialog[open]");
  await window.press("Escape");
  await window.waitUntil("the palette to close", () => window.evaluate(`document.querySelector("dialog[open]") === null`));
}

/** Settings stays reachable from the app menu while the navigator is hidden (Windows and Linux); false where no app menu is drawn. */
async function checkAppMenu(window) {
  const present = await window.evaluate(`document.querySelector('.titlebar button[aria-label="App menu"]') !== null`);
  if (!present) return false;
  await window.press("b", { ctrl: true });
  await window.waitUntil("the navigator to hide", () => window.evaluate(`document.querySelector('.titlebar-content button[aria-label="Toggle navigator"]') !== null`));
  await window.click('.titlebar-content button[aria-label="App menu"]');
  await window.waitForSelector(".ps-menu");
  const labels = (await window.evaluate(menuRows)).map((row) => row.label);
  const expected = ["Settings", "Git branches and worktrees…", "Add project…", "Quit Peer Spec"];
  if (JSON.stringify(labels) !== JSON.stringify(expected)) throw new StepFailure(`The app menu lists ${labels.join(" · ")}; expected ${expected.join(" · ")}.`);
  await window.screenshot("11-app-menu");
  await window.click(".ps-menu li:nth-child(1) .ps-menu-item");
  await window.waitForSelector(".settings-view");
  await window.screenshot("12-settings-from-app-menu");
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
  await window.press("b", { ctrl: true });
  await window.waitUntil("the navigator to show", () => window.evaluate(`document.querySelector('.titlebar-content button[aria-label="Toggle navigator"]') === null`));
  return true;
}

/** Quit is bounded well under the harness's own 20 s limit: the app has no work in flight. */
const QUIT_AFTER_MENU_LIMIT_MS = 10_000;

/**
 * Ctrl+Q works with the focus left on the View button by Escape, which closes the menu: the
 * button stops the propagation of the keys it handles, so Quit is taken before it
 * (`listenForQuitShortcut`). The app quits itself here; a failure to exit is reported by `quit`.
 */
async function checkQuitAfterViewMenu(app) {
  const { window } = app;
  await window.click('.document-bar button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  await window.press("Escape");
  await window.waitUntil("the View menu to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  const focused = await window.evaluate(`document.activeElement?.getAttribute("aria-label") ?? document.activeElement?.tagName`);
  if (focused !== "View") throw new StepFailure(`After Escape the focus is on ${String(focused)}; expected the View button, which is the state this check needs.`);
  // Timed from the key press: the background work the harness waits for first is not Quit's.
  await window.waitUntil(
    "no background operation to run",
    async () => (await window.evaluate(`window.__TAURI_INTERNALS__.invoke("prepare_shutdown", {})`)).idle === true,
    { timeout: 30_000 },
  );
  const started = Date.now();
  await app.quit({ settle: false });
  const elapsed = Date.now() - started;
  console.log(`    quit after the View menu was closed with Escape: ${String(elapsed)} ms`);
  if (elapsed > QUIT_AFTER_MENU_LIMIT_MS) {
    throw new StepFailure(`Quitting after the View menu took ${String(elapsed)} ms; expected under ${String(QUIT_AFTER_MENU_LIMIT_MS)} ms.`);
  }
}

export async function run(app) {
  const { window } = app;
  addExtraDocuments(app);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.waitForSelector('.document-bar .file-strip [role="tab"]');
  // Taken first, so a failed check below leaves the bar it judged.
  await window.screenshot("01-toolbar");
  const normal = await checkTitleBar(window, "Requirements");
  console.log(`    default size: ${normal.title} · ${normal.tabs.join(" · ")}`);

  // The agent status opens one popover with its sections and the shown specification's footer.
  await window.click(".titlebar-content .agent-status-button");
  await window.waitForSelector(".agent-status-popover footer");
  // Agent work groups as the prototype does: Needs you (questions and reviews), Working, then Replies;
  // a group is drawn only while it lists something, each in this order.
  const sections = await window.evaluate(`[...document.querySelectorAll(".agent-status-popover section")].map((section) => section.getAttribute("aria-label"))`);
  const order = ["Needs you", "Working", "Replies"];
  if (sections.some((name) => !order.includes(name)) || sections.join() !== order.filter((name) => sections.includes(name)).join()) {
    throw new StepFailure(`The agent work popover lists ${sections.join(" · ")}; expected a subset of Needs you · Working · Replies in that order.`);
  }
  await window.screenshot("01b-agent-status");
  await window.press("Escape");
  await window.waitUntil("the agent status to close", () => window.evaluate(`document.querySelector(".agent-status-popover") === null`));

  const specificationSearch = await checkSearchFieldStaysPut(window);

  const entries = await checkViewMenu(window);
  console.log(`    View menu: ${entries.map((entry) => entry.detail ?? entry.label).join(" · ")}`);
  await checkFileKeys(window);
  await checkSwitcher(window);
  await checkSpecificationSwitcher(window);
  await checkSearchField(window);
  const hasAppMenu = await checkAppMenu(window);
  console.log(`    app menu: ${hasAppMenu ? "checked" : "not drawn on this platform"}`);

  const width = await window.evaluate("innerWidth");
  await window.clickByName("Maximize", { role: "button" });
  await window.waitForName("Restore", { role: "button" });
  await window.waitUntil("the window to grow", async () => (await window.evaluate("innerWidth")) > width);
  const maximized = await checkTitleBar(window, "Requirements");
  console.log(`    maximized: ${maximized.tabs.join(" · ")}`);
  await window.screenshot("03-toolbar-maximized");
  await window.clickByName("Restore", { role: "button" });
  await window.waitForName("Maximize", { role: "button" });

  await checkNarrowTitleBar(window);

  // Choosing the Home row shows Home, whose title bar has no switcher and no document bar (the home
  // scenario checks that a reopened window returns to the specification it last showed).
  const home = window;
  await home.click("button.sidebar-home-row");
  await home.waitForSelector("main.home", { timeout: 20_000 });
  const contents = await titleBarContents(home);
  assertHomeTitleBar(contents);
  const homeSearch = await home.evaluate(searchBox);
  if (!sameBox(specificationSearch, homeSearch)) {
    throw new StepFailure(`The search field moved between a specification and Home: ${JSON.stringify(specificationSearch)} then ${JSON.stringify(homeSearch)}.`);
  }
  console.log(`    Home: ${contents.location} · ${contents.buttons.join(", ")}`);
  await home.screenshot("04-home-title-bar");

  // Last, as it ends the app: back on the specification, whose document bar has the View menu.
  await openFixtureDocument(home, "requirements.md", "E2E-001 Reading fixture");
  await checkQuitAfterViewMenu(app);
}

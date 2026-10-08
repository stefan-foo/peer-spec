// The title bar: the specification title and document tabs, the View menu, and Home's bare bar, at the
// default size (1200 x 800) and maximized.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  assertHomeTitleBar,
  FIXTURE_FILE_TABS,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  selectedFileTab,
  titleBarContents,
} from "./fixture-project.mjs";

export const name = "toolbar";
export const description = "read the title bar's specification title, document tabs, document switcher and View menu, then Home's bare title bar";

/** The title, the strip's tabs and which of them the strip's box cuts off, read in the page. */
const titleBarLayout = `(() => {
  const title = document.querySelector(".titlebar-content .toolbar-title");
  const strip = document.querySelector(".titlebar-content .file-strip");
  const stripRight = strip?.getBoundingClientRect().right ?? 0;
  const tabs = [...document.querySelectorAll('.titlebar-content .file-strip [role="tab"]')];
  return {
    title: title?.textContent ?? null,
    titleCut: title !== null && title.scrollWidth > title.clientWidth,
    tabs: tabs.map((tab) => tab.textContent),
    tooltips: tabs.map((tab) => tab.title),
    // A tab whose box ends beyond the strip is clipped by it.
    clipped: tabs.filter((tab) => tab.getBoundingClientRect().right > stripRight + 0.5).map((tab) => tab.textContent),
  };
})()`;

/** The title is whole and the tabs list the quick documents and the switcher, whole, with the shown one selected. */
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
    throw new StepFailure(`The title bar reads ${JSON.stringify(layout.title)}; expected ${JSON.stringify(FIXTURE_SPECIFICATION)}.`);
  }
  if (layout.titleCut) throw new StepFailure("The specification title ends in an ellipsis.");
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
  await window.click('.titlebar-content button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  // Open and Reveal wait for the shown file; a disabled entry here means the file is not settled yet.
  await window.waitUntil("Open in editor and Reveal to be enabled", async () => {
    const entries = await window.evaluate(viewMenuEntries);
    return entries.filter((entry) => entry.label === "Open in editor" || entry.label.startsWith("Reveal in ")).every((entry) => !entry.disabled);
  });
  const entries = await window.evaluate(viewMenuEntries);
  const labels = entries.map((entry) => entry.label);
  const expected = ["Read", "Source", "Zoom", "Zoom out", "Zoom in", "Actual size", "Open in editor"];
  if (JSON.stringify(labels.slice(0, 7)) !== JSON.stringify(expected) || !labels[7]?.startsWith("Reveal in ") || labels.length !== 8) {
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
  await window.press("Tab", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+Tab to select Requirements", async () => (await selectedFileTab(window)) === "Requirements");
  // The strip's commands are re-registered after the render that shows the new tab; a key sent in
  // that gap steps from the previous file (about one frame; no person is that fast).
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

/** The switcher's menu entries as drawn: label, whether disabled and whether checked. */
const switcherEntries = `[...document.querySelectorAll(".ps-menu-item")].map((item) => ({
  label: item.querySelector(".ps-menu-label")?.textContent ?? "",
  disabled: item.disabled,
  checked: item.getAttribute("aria-checked") === "true",
}))`;

/** The switcher lists every document by section, filters, and opens a file named on its button. */
async function checkSwitcher(window) {
  await window.clickByName("All documents", { role: "tab" });
  await window.waitForSelector(".ps-menu-filter-field");
  const entries = await window.evaluate(switcherEntries);
  const expected = [
    "requirements.md", "design.md", "tasks.md", "api.md", "data-model.md", "glossary.md",
    "adrs/", "ADR-001-opening.md", "ADR-002-closing.md", "notes/", "overview.md", "Other files", "openapi.yaml",
  ];
  if (JSON.stringify(entries.map((entry) => entry.label)) !== JSON.stringify(expected)) {
    throw new StepFailure(`The switcher lists ${entries.map((entry) => entry.label).join(" · ")}; expected ${expected.join(" · ")}.`);
  }
  if (entries.find((entry) => entry.checked)?.label !== "requirements.md") throw new StepFailure("The switcher does not check the shown document.");
  await window.screenshot("05-document-switcher");
  await window.click(".ps-menu-filter-field");
  await window.type("adr");
  await window.waitUntil("the switcher to filter", async () => (await window.evaluate(switcherEntries)).length === 3);
  await window.screenshot("06-document-switcher-filtered");
  await window.press("Enter");
  await window.waitUntil("the reader to show ADR-001", () => window.evaluate(`document.querySelector(".file-strip-switcher .file-strip-label")?.textContent === "adrs/ADR-001-opening.md"`));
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

/** The bar's parts at the current size: which are drawn, and whether any overflows the bar or overlaps the next. */
const barLayout = `(() => {
  const bar = document.querySelector(".titlebar-content .toolbar");
  const right = bar.getBoundingClientRect().right;
  const boxes = [...bar.children]
    .map((item) => ({ name: item.className, box: item.getBoundingClientRect() }))
    .filter(({ box }) => box.width > 0)
    .sort((a, b) => a.box.left - b.box.left);
  const problems = [];
  boxes.forEach(({ name, box }, index) => {
    if (box.right > right + 0.5) problems.push(name + " overflows the bar");
    const next = boxes[index + 1];
    if (next !== undefined && next.box.left < box.right - 0.5) problems.push(name + " overlaps " + next.name);
  });
  const strip = document.querySelector(".titlebar-content .file-strip").getBoundingClientRect();
  const tabs = [...document.querySelectorAll('.titlebar-content .file-strip [role="tab"]')];
  for (const tab of tabs) if (tab.getBoundingClientRect().right > strip.right + 0.5) problems.push("tab " + tab.textContent + " is cut by the strip");
  return {
    problems,
    appName: document.querySelector(".titlebar-content .toolbar-app-name")?.getBoundingClientRect().width > 0,
    title: document.querySelector(".titlebar-content .toolbar-title")?.getBoundingClientRect().width > 0,
    presentation: document.querySelector(".titlebar-content .toolbar-group-presentation")?.getBoundingClientRect().width > 0,
    tabs: tabs.map((tab) => tab.textContent),
  };
})()`;

/** Where the Read | Source control has left the bar, the View menu still switches the presentation. */
async function checkNarrowViewMenu(window, width) {
  await window.click('.titlebar-content button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  const entries = await window.evaluate(viewMenuEntries);
  const [read, source] = entries;
  if (read?.label !== "Read" || source?.label !== "Source" || read.disabled || source.disabled || read.checked !== "true" || source.checked !== "false") {
    throw new StepFailure(`At ${String(width)} px, without the Read | Source control, the View menu starts with ${JSON.stringify([read, source])}; expected enabled Read (checked) and Source.`);
  }
  await window.screenshot(`08-view-menu-${String(width)}`);
  await window.click(".ps-menu li:nth-child(2) .ps-menu-item");
  await window.waitUntil("the reader to show the source", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  await window.click('.titlebar-content button[aria-label="View"]');
  await window.waitForSelector(".ps-menu");
  const switched = await window.evaluate(viewMenuEntries);
  if (switched[0]?.checked !== "false" || switched[1]?.checked !== "true") {
    throw new StepFailure(`Source chosen in the View menu at ${String(width)} px, which checks Read ${switched[0]?.checked} and Source ${switched[1]?.checked}.`);
  }
  await window.click(".ps-menu li:nth-child(1) .ps-menu-item");
  await window.waitUntil("the View menu to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  // Observed: Ctrl+Q does nothing right after a View menu was closed with the focus left on its button, so the restart below would hang.
  await window.clickByName("Requirements", { role: "tab" });
}

/** The title bar at 1200 x 800 and 900 x 700, dark and light: its parts shorten or leave, none overflows the bar. */
async function checkNarrowTitleBar(window) {
  const theme = await window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);
  try {
    for (const [width, height] of [[1200, 800], [1000, 700], [900, 700]]) {
      await viewport(window, width, height);
      await new Promise((resolve) => setTimeout(resolve, 300));
      const state = await window.evaluate(barLayout);
      if (state.problems.length > 0) {
        throw new StepFailure(`At ${String(width)} px the title bar: ${state.problems.join("; ")}.`);
      }
      console.log(`    ${String(width)} px: app name ${String(state.appName)}, title ${String(state.title)}, presentation ${String(state.presentation)}, tabs ${state.tabs.join(" · ")}`);
      await window.screenshot(`08-toolbar-${String(width)}`);
      if (!state.presentation) await checkNarrowViewMenu(window, width);
      await window.evaluate(`document.documentElement.dataset.theme = "light"`);
      await window.screenshot(`08-toolbar-${String(width)}-light`);
      await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
    }
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
    await window.evaluate(`document.documentElement.dataset.theme = ${JSON.stringify(theme)}`);
  }
}

export async function run(app) {
  const { window } = app;
  addExtraDocuments(app);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.waitForSelector('.titlebar-content .file-strip [role="tab"]');
  // Taken first, so a failed check below leaves the bar it judged.
  await window.screenshot("01-toolbar");
  const normal = await checkTitleBar(window, "Requirements");
  console.log(`    default size: ${normal.title} · ${normal.tabs.join(" · ")}`);

  // The agent status opens one popover with its sections and the shown specification's footer.
  await window.click(".titlebar-content .agent-status-button");
  await window.waitForSelector(".agent-status-popover footer");
  const sections = await window.evaluate(`[...document.querySelectorAll(".agent-status-popover h3")].map((heading) => heading.textContent)`);
  if (JSON.stringify(sections) !== JSON.stringify(["Needs you", "Working", "Replies"])) {
    throw new StepFailure(`The agent status lists ${sections.join(" · ")}; expected Needs you · Working · Replies.`);
  }
  await window.screenshot("01b-agent-status");
  await window.press("Escape");
  await window.waitUntil("the agent status to close", () => window.evaluate(`document.querySelector(".agent-status-popover") === null`));

  const entries = await checkViewMenu(window);
  console.log(`    View menu: ${entries.map((entry) => entry.detail ?? entry.label).join(" · ")}`);
  await checkFileKeys(window);
  await checkSwitcher(window);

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

  // A reopened window returns to the specification it last showed (the home scenario checks that);
  // choosing the Home row shows Home, whose title bar has no document tools.
  await app.restart();
  const home = app.window;
  await home.waitForSelector("button.sidebar-home-row", { timeout: 20_000 });
  await home.waitForSelector(".titlebar-content .toolbar-title", { timeout: 20_000 });
  await home.click("button.sidebar-home-row");
  await home.waitForSelector("main.home", { timeout: 20_000 });
  const contents = await titleBarContents(home);
  assertHomeTitleBar(contents);
  console.log(`    Home: ${contents.buttons.join(", ")}`);
  await home.screenshot("04-home-title-bar");
}

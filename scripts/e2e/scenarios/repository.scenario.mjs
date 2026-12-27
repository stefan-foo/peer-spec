// The docked Git panel for branches and worktrees (desktop/DESIGN.md improvement 75):
// branches, worktrees and changes each have a list; with many linked worktrees every row keeps its own
// height and its list scrolls, instead of rows shrinking into each other; the search filters branches
// by name and by their worktree's folder as you type; the keyboard
// reaches the list, a row's menu and back; a typed name offers branch creation in place; and the New
// worktree sheet's filterable Source branch and specification search (all specifications chosen by
// default).

import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "repository";
export const description = "Dock Git to either side or the bottom and resize it independently of Projects. Git scrolls sixteen linked worktrees, filters branches, supports keyboard and branch creation, and opens the New worktree sheet.";

const LINKED = 16;
const FOOTER_BUTTON = `Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`;

/** Adds `LINKED` worktrees under `.claude/worktrees` of the fixture repository, as agent sessions do. */
function addLinkedWorktrees(directory) {
  for (let index = 0; index < LINKED; index += 1) {
    const id = `a00ac8dc8a4850f${String(index).padStart(2, "0")}`;
    const result = spawnSync("git", ["worktree", "add", "--quiet", "-b", `worktree-agent-${id}`, join(".claude", "worktrees", `agent-${id}`)], {
      cwd: directory,
      encoding: "utf8",
    });
    if (result.status !== 0) throw new StepFailure(`git worktree add failed: ${result.stderr.trim()}`);
  }
}

/** Commits two more specifications, so the New worktree sheet previews three on every branch. */
function commitExtraSpecifications(directory) {
  for (const id of ["E2E-002-alpha", "E2E-003-beta"]) {
    const folder = join(directory, ".specs", id);
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, ".config.yaml"), "owner: e2e\n");
    writeFileSync(join(folder, "requirements.md"), `# ${id} requirements\n\nRequirements of ${id}.\n`);
    writeFileSync(join(folder, "design.md"), `# ${id} design\n\nDesign of ${id}.\n`);
  }
  for (const args of [["add", "-A"], ["-c", "user.name=e2e", "-c", "user.email=e2e@example.invalid", "commit", "--quiet", "-m", "More specifications"]]) {
    const result = spawnSync("git", args, { cwd: directory, encoding: "utf8" });
    if (result.status !== 0) throw new StepFailure(`git ${args.join(" ")} failed: ${result.stderr.trim()}`);
  }
}

/** The rows' boxes in the list of `section`: top, bottom, the name's and the location's clipped text. */
const rowGeometry = (section) => `(() => {
  const list = document.querySelector('.repository-${section} [role="listbox"]');
  const rows = [...list.querySelectorAll('[role="option"]')];
  return {
    scrollable: list.scrollHeight > list.clientHeight + 1,
    scrollHeight: list.scrollHeight,
    clientHeight: list.clientHeight,
    headings: [...list.querySelectorAll('.ps-list-heading')].map((heading) => heading.textContent),
    rows: rows.map((row) => {
      const box = row.getBoundingClientRect();
      const content = row.firstElementChild.getBoundingClientRect();
      return {
        top: box.top,
        bottom: box.bottom,
        contentHeight: content.height,
        title: row.querySelector(".repository-name")?.title ?? "",
        path: row.querySelector(".repository-path-start")?.textContent ?? "",
      };
    }),
  };
})()`;

/** Where the panel and its last section are, against the window. */
const panelBounds = `(() => {
  const box = document.querySelector(".repository-panel").getBoundingClientRect();
  const last = document.querySelector(".repository-changes").getBoundingClientRect();
  return { left: box.left, top: box.top, right: box.right, bottom: box.bottom, lastBottom: last.bottom, width: innerWidth, height: innerHeight };
})()`;

/** The visible rows of the branch list. */
const listedRows = (window) => window.evaluate(`document.querySelectorAll('.repository-branches [role="option"]').length`);

/** Fails unless the panel and its last section lie inside the window. */
async function expectInsideWindow(window, label) {
  await dockSettled(window);
  const bounds = await window.evaluate(panelBounds);
  if (bounds.left < 0 || bounds.top < 0 || bounds.right > bounds.width + 0.5 || bounds.bottom > bounds.height + 0.5 || bounds.lastBottom > bounds.height + 0.5) {
    throw new StepFailure(`The Git panel ${label} leaves the window: ${JSON.stringify(bounds)}.`);
  }
}

/** Opens the popover from the footer and waits for its search field to take the focus. */
async function openPopover(window) {
  await window.clickByName(FOOTER_BUTTON, { role: "button" });
  await window.waitForSelector(".repository-panel");
  await window.waitUntil("the Git popover's search to be focused", () =>
    window.evaluate(`document.activeElement?.getAttribute("aria-label") === "Find branch"`),
  );
}

/** Closes the popover with Escape and waits for the focus to return to the footer. */
async function closePopover(window) {
  await window.press("Escape");
  await window.waitUntil("Escape to close the popover and return the focus to the footer", () =>
    window.evaluate(`document.querySelector(".repository-panel") === null && document.activeElement?.classList.contains("sidebar-footer-button") === true`),
  );
}

async function dragDock(window, tool, side, cancel = false) {
  const from = await window.evaluate(`(() => {
    const rect = document.querySelector('[data-region-move="${tool}"]').getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  })()`);
  const { width, height } = await window.evaluate("({ width: innerWidth, height: innerHeight })");
  const to = side === "bottom"
    ? { x: width / 2, y: height - 24 }
    : { x: side === "left" ? 24 : width - 24, y: Math.min(from.y, height / 2) };
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...to, button: "left", buttons: 1 });
  await window.waitUntil(`the ${side} dock target`, () =>
    window.evaluate(`document.querySelector('.dock-preview')?.dataset.dockTarget === '${side}'`));
  if (cancel) {
    await window.screenshot("08a-git-dock-targets");
    await window.press("Escape");
  }
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
  if (!cancel) {
    await window.waitForSelector(`#shell-${tool}[data-side="${side}"][data-state="${side === "bottom" ? "row" : "column"}"]`);
  }
  await dockSettled(window);
}

const bottomDivider = '.region-divider[data-region="git"][data-side="bottom"]';
const gitGrip = '#shell-git [data-region-move="git"]';
const gitHeight = (window) => window.evaluate('document.querySelector("#shell-git").getBoundingClientRect().height');

async function checkBottomDock(window) {
  await window.click(".repository-panel .ps-search-input");
  await retype(window, "f07");
  await dragDock(window, "git", "bottom", true);
  await window.waitForSelector('#shell-git[data-side="left"][data-state="column"]');
  await dragDock(window, "git", "bottom");
  await window.waitUntil("the Git row beneath the workspace with the filtered list preserved", () =>
    window.evaluate(`(() => {
      const git = document.querySelector('#shell-git').getBoundingClientRect();
      const content = document.querySelector('.shell-content').getBoundingClientRect();
      const projects = document.querySelector('#shell-navigator').getBoundingClientRect();
      const query = document.querySelector('.repository-panel .ps-search-input').value;
      return Math.abs(git.top - content.bottom) < 1
        && Math.abs(git.right - projects.left) < 1 && Math.abs(git.bottom - innerHeight) < 1
        && query === 'f07' && document.querySelectorAll('.repository-branches [role="option"]').length === 1;
    })()`));
  await expectInsideWindow(window, "when docked below the workspace");
  const tops = await window.evaluate(`[...document.querySelectorAll(".repository-sections > section")].map((section) => section.getBoundingClientRect().top)`);
  if (tops.length !== 3 || tops.some((top) => Math.abs(top - tops[0]) > 1)) {
    throw new StepFailure(`Branches, worktrees and changes are not side by side in the bottom dock: ${JSON.stringify(tops)}.`);
  }
  await window.screenshot("08b-git-bottom-dark");

  const height = await gitHeight(window);
  const from = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(bottomDivider)}).getBoundingClientRect();
    return { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  })()`);
  const to = { x: from.x, y: from.y - 60 };
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...from, button: "left", buttons: 1, clickCount: 1 });
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", ...to, button: "left", buttons: 1 });
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...to, button: "left", buttons: 0, clickCount: 1 });
  await window.waitUntil("drag to grow the Git row", async () => (await gitHeight(window)) === height + 60);
  await window.evaluate(`document.querySelector(${JSON.stringify(bottomDivider)}).focus()`);
  await window.press("ArrowDown");
  await window.waitUntil("Down to shrink the Git row", async () => (await gitHeight(window)) === height + 50);

  await window.evaluate(`document.querySelector(${JSON.stringify(gitGrip)}).focus()`);
  await window.press("ArrowLeft");
  await window.waitForSelector('#shell-git[data-side="left"][data-state="column"]');
  await window.press("ArrowDown");
  await window.waitForSelector('#shell-git[data-side="bottom"][data-state="row"]');
  await window.waitUntil("the bottom dock to retain its own height", async () => (await gitHeight(window)) === height + 50);

  // The divider should release its preview and the iframe input shield if the panel closes mid-drag.
  await window.click('.repository-panel .ps-search-input');
  const handle = { x: from.x, y: from.y - 50 };
  await window.send("Input.dispatchMouseEvent", { type: "mousePressed", ...handle, button: "left", buttons: 1, clickCount: 1 });
  await window.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: handle.x, y: handle.y - 20, button: "left", buttons: 1 });
  await window.waitUntil("a live resize before closing Git", async () => (await gitHeight(window)) === height + 70);
  await window.press("Escape");
  await window.waitUntil("a closed Git row and a cleared resize shield", () =>
    window.evaluate(`document.querySelector('#shell-git').dataset.state === 'hidden'
      && !document.querySelector('.shell').hasAttribute('data-resizing')`));
  await window.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...handle, button: "left", buttons: 0, clickCount: 1 });
  await openPopover(window);
  await window.waitUntil("the reopened Git row to keep the last committed height", async () => (await gitHeight(window)) === height + 50);
}

async function dockSettled(window) {
  await window.waitUntil("the dock movement to settle", () => window.evaluate(`
    [...document.querySelectorAll('.shell-main, .shell-panel, .shell-navigator')]
      .flatMap(region => region.getAnimations()).every(animation => animation.playState !== 'running')
  `));
}

export async function run(app) {
  const { window } = app;
  commitExtraSpecifications(app.projectDirectory);
  addLinkedWorktrees(app.projectDirectory);
  const beforeBrowse = spawnSync("git", ["status", "--porcelain"], {cwd: app.projectDirectory, encoding: "utf8"});
  if (beforeBrowse.status !== 0) throw new StepFailure("Could not inspect the fixture checkout.");
  await addFixtureProject(app);
  await openPopover(window);
  const checkoutTitle = await window.evaluate('document.querySelector(".repository-header").title');
  const passive = spawnSync("git", ["status", "--porcelain"], {cwd: app.projectDirectory, encoding: "utf8"});
  if (passive.status !== 0 || passive.stdout !== beforeBrowse.stdout) throw new StepFailure("Opening Git changed the fixture checkout.");
  // One surface: no separate dialog, and the search icon, the header and the three lists are there.
  const surface = await window.evaluate(`({
    dialog: document.querySelector(".repository-dialog") !== null,
    expand: [...document.querySelectorAll("button")].some((button) => button.textContent.startsWith("All branches")),
    icon: document.querySelector(".repository-panel .ps-search-icon svg") !== null,
    sections: [...document.querySelectorAll(".repository-sections > section")].map((section) => section.getAttribute("aria-label")),
    commands: [...document.querySelectorAll(".repository-section-head button[aria-label]")].map((button) => button.getAttribute("aria-label")),
  })`);
  if (surface.dialog || surface.expand) throw new StepFailure("A second Git dialog or an All branches button is still there.");
  if (!surface.icon) throw new StepFailure("The Git popover's search field has no magnifier.");
  if (surface.sections.join("|") !== "Branches|Worktrees|Changes") {
    throw new StepFailure(`The panel's sections are ${JSON.stringify(surface.sections)}.`);
  }
  if (!surface.commands.includes("New branch…") || !surface.commands.includes("New worktree…")) {
    throw new StepFailure(`The section headings offer ${JSON.stringify(surface.commands)}; expected New branch… and New worktree….`);
  }
  await expectInsideWindow(window, "at the window's size");
  await window.screenshot("00-git-popover");

  // The current branch is the header, so the branch list holds the sixteen branches of the linked worktrees.
  const branches = await window.evaluate(rowGeometry("branches"));
  if (branches.rows.length !== LINKED || branches.headings.join("|") !== "Local branches") {
    throw new StepFailure(`The branch list shows ${String(branches.rows.length)} rows under ${JSON.stringify(branches.headings)}; expected ${String(LINKED)} local branches.`);
  }
  // The worktree list holds this checkout first, then the linked ones.
  const geometry = await window.evaluate(rowGeometry("worktrees"));
  if (geometry.rows.length !== LINKED + 1) {
    throw new StepFailure(`The worktree list shows ${String(geometry.rows.length)} rows; expected this checkout and the ${String(LINKED)} linked worktrees.`);
  }
  if (!geometry.scrollable) throw new StepFailure("The list does not scroll with many worktrees.");
  geometry.rows.forEach((row, index) => {
    const next = geometry.rows[index + 1];
    if (next !== undefined && next.top < row.bottom - 0.5) {
      throw new StepFailure(`Row ${String(index + 2)} (${next.title}) starts at ${String(next.top)} px, inside row ${String(index + 1)} ending at ${String(row.bottom)} px.`);
    }
    if (row.bottom - row.top < row.contentHeight) {
      throw new StepFailure(`Row ${String(index + 1)} is ${String(row.bottom - row.top)} px tall, shorter than its content (${String(row.contentHeight)} px).`);
    }
  });
  const linked = geometry.rows[1];
  if (!linked.path.startsWith("project") || !linked.path.includes("worktrees")) {
    throw new StepFailure(`A linked worktree's location reads ${JSON.stringify(linked.path)}; expected it from the main folder's name.`);
  }

  // Scrolled to the last worktree the list still shows whole rows.
  await window.evaluate(`document.querySelector('.repository-worktrees [role="listbox"]').scrollTop = 1e6`);
  await window.screenshot("01-worktrees-scrolled");
  await window.evaluate(`document.querySelector('.repository-worktrees [role="listbox"]').scrollTop = 0`);

  await checkSearch(window);
  await checkKeyboard(window);
  await checkBranchCreation(window);
  await checkCheckoutSheet(window);
  await closePopover(window);

  await window.emulateViewport(1400, 800);
  await openPopover(window);
  await window.click('#shell-git [data-region-move="git"]');
  await window.waitForSelector('#shell-git[data-side="right"]');
  await dragDock(window, "git", "left");
  await window.waitUntil("Projects to stay docked on the left behind Git", () =>
    window.evaluate(`document.querySelector('#shell-navigator').matches('[data-side="left"][data-state="hidden"]')`));
  await window.emulateViewport(700, 800);
  await window.waitForSelector('#shell-git[data-state="overlay"]');
  await window.click('.titlebar-content [data-focus-key="navigator-toggle"]');
  await window.waitForSelector('#shell-navigator[data-state="overlay"]');
  await window.evaluate(`document.querySelector('#shell-navigator [data-region-move="navigator"]').focus()`);
  await window.press("Escape");
  await window.waitForSelector('#shell-git[data-state="overlay"]');
  await window.emulateViewport(1400, 800);
  await window.waitForSelector('#shell-navigator[data-side="left"][data-state="column"]');
  await dragDock(window, "navigator", "right");
  await window.waitForSelector('#shell-git[data-side="left"][data-state="column"]');
  await window.clickByName("Search projects and specifications", { role: "button" });
  await window.waitUntil("Projects search to take focus", () =>
    window.evaluate(`document.activeElement?.matches('#shell-navigator .search-field-input') === true`));
  await window.type("no-matching-project-for-git-dock");
  await window.waitForText("No matches");
  await window.waitForSelector('#shell-git .repository-row-list');
  await window.press("Escape");
  await window.waitForText(FIXTURE_PROJECT_NAME);
  await window.screenshot("08-git-left-projects-right");
  await checkBottomDock(window);
  await window.clickByName("Close Git", { role: "button" });
  await window.evaluate('document.querySelector(\'#shell-navigator [data-region-move="navigator"]\').focus()');
  await window.press("ArrowLeft");
  await window.waitForSelector('#shell-navigator[data-side="left"][data-state="column"]');
  await window.emulateViewport(null);

  // A short window: the lists shrink and stay inside it.
  await window.emulateViewport(1280, 600);
  try {
    await openPopover(window);
    await window.waitForSelector('#shell-git[data-side="bottom"][data-state="row"]');
    await expectInsideWindow(window, "in a 600 px tall window");
    await window.screenshot("09-git-popover-short-window");
    await closePopover(window);
  } finally {
    await window.emulateViewport(null);
  }

  // The light appearance.
  await window.setAppearance("Light");
  await openPopover(window);
  await window.screenshot("10-git-bottom-light");
  await closePopover(window);

  // An empty .git inside an actual checkout must not steal the enclosing repository's identity.
  const nested = join(app.projectDirectory, "nested");
  mkdirSync(join(nested, ".git"), { recursive: true });
  const label = "Nested project";
  await invoke(window, "add_project", { operation_id: randomUUID(), path: nested, label, trust: "Trusted" });
  await window.click(`[role="treeitem"][aria-label^=${JSON.stringify(label)}] .tree-row-project`);
  await window.clickByName(`Git branches and worktrees for ${label}, main`, { role: "button" });
  await window.waitForSelector(".repository-header");
  const root = await window.evaluate('document.querySelector(".repository-header").title');
  if (root !== checkoutTitle) throw new StepFailure(`The nested project reported the wrong Git root: ${root}.`);

  await checkPlainProject(app);
}

/** Switch an open dock to a plain project through the project menu, before its first Git read. */
async function checkPlainProject(app) {
  const { window } = app;
  const workspace = join(app.runDirectory, "plain-workspace");
  mkdirSync(join(workspace, ".git"), { recursive: true });
  const path = join(workspace, "brainstorming");
  mkdirSync(path);
  const enclosing = spawnSync("git", ["-C", path, "rev-parse", "--show-toplevel"], {
    encoding: "utf8", env: { ...process.env, LC_ALL: "C" },
  });
  if (enclosing.status === 0) {
    console.log("    skipped plain-project check: the E2E data directory belongs to a Git checkout");
    return;
  }
  if (enclosing.status !== 128 || !enclosing.stderr.includes("not a git repository")) {
    throw new StepFailure(`Cannot determine whether the fixture is outside Git: ${enclosing.error ?? enclosing.stderr}`);
  }
  await invoke(window, "add_project", { operation_id: randomUUID(), path, label: "brainstorming", trust: "Trusted" });
  const selector = '[role="treeitem"][aria-label^="brainstorming"]';
  await window.waitForSelector(selector);
  await window.evaluate(`document.querySelector(${JSON.stringify(selector)}).focus()`);
  await window.press("ContextMenu");
  await window.clickByName("Git branches and worktrees…", { role: "menuitem" });
  await window.waitForText("This project is outside a Git repository.");
  const problem = await window.evaluate('document.querySelector(".repository-failure, .repository-actions") !== null');
  if (problem) throw new StepFailure("The plain project's Git panel showed an error or Git commands.");
  await window.screenshot("11-git-plain-project");
}

/** The search: focused when the popover opens, filtering as the person types, marking the match. */
async function checkSearch(window) {
  await window.click(".ps-search-input");
  await window.type("f07");
  await window.waitUntil("the list to filter to one row", async () => (await listedRows(window)) === 1);
  const marked = await window.evaluate(`document.querySelectorAll('.repository-branches [role="option"] mark').length > 0`);
  if (!marked) throw new StepFailure("The matching text of the found row is not marked.");
  await window.screenshot("02-search-filtered");
  await retype(window, "");
  await window.waitUntil("the list to show every row", async () => (await listedRows(window)) === LINKED);
  await window.type("agent-a00ac8dc8a4850f05");
  await window.waitUntil("the list to filter to one row by folder", async () => (await listedRows(window)) === 1);
  await retype(window, "");
  await window.waitUntil("the list to show every row", async () => (await listedRows(window)) === LINKED);
}

/** Arrow keys enter the list, the context-menu key opens a row's menu, Escape closes only the menu, ArrowUp and typing return to the search. */
async function checkKeyboard(window) {
  await window.press("ArrowDown");
  await window.waitUntil("ArrowDown to move into the list", () =>
    window.evaluate(`document.activeElement?.getAttribute("role") === "listbox"`),
  );
  await window.press("ContextMenu");
  await window.waitForSelector(".ps-menu-item");
  const items = await window.evaluate(`[...document.querySelectorAll(".ps-menu-item .ps-menu-label")].map((item) => item.textContent)`);
  if (items.join("|") !== "Open worktree|New branch from this…|Copy name|Delete worktree…") {
    throw new StepFailure(`A worktree row's menu offers ${JSON.stringify(items)}.`);
  }
  await window.screenshot("03-row-menu");
  await window.press("Escape");
  await window.waitUntil("Escape to close only the menu", () =>
    window.evaluate(`document.querySelector(".ps-menu-item") === null && document.querySelector(".repository-panel") !== null`),
  );
  await window.press("ArrowUp");
  await window.waitUntil("ArrowUp on the first row to return to the search", () =>
    window.evaluate(`document.activeElement?.getAttribute("aria-label") === "Find branch"`),
  );
  await window.press("ArrowDown");
  await window.press("f");
  await window.waitUntil("a letter typed in the list to reach the search", () =>
    window.evaluate(`document.activeElement?.getAttribute("aria-label") === "Find branch" && document.activeElement.value === "f"`),
  );
  await retype(window, "");
  await window.waitUntil("the list to show every row", async () => (await listedRows(window)) === LINKED);
}

/** A typed name that no branch has offers creation as the list's last line; it opens the form in place of the list. */
async function checkBranchCreation(window) {
  const typed = `feature/${"readable-name-".repeat(12)}`;
  await window.click(".repository-panel .ps-search-input");
  await window.type(typed);
  await window.waitForSelector(".repository-create-row");
  const room = await window.evaluate(`(() => {
    const row = document.querySelector('.repository-create-row');
    const box = row.getBoundingClientRect();
    const popover = row.closest('.repository-panel').getBoundingClientRect();
    return box.left >= popover.left && box.right <= popover.right && row.scrollWidth <= row.clientWidth + 1;
  })()`);
  if (!room) throw new StepFailure("The long branch-creation line is clipped or overflows the Git popover.");
  await window.screenshot("04-long-branch-creation");
  await window.click(".repository-create-row");
  await window.waitForSelector(".repository-new-branch");
  const form = await window.evaluate(`({
    name: document.querySelector('.repository-new-branch input[aria-label="New branch name"]').value,
    focused: document.activeElement?.getAttribute("aria-label") === "New branch name",
    list: document.querySelector('.repository-branches [role="listbox"]') !== null,
    buttons: [...document.querySelectorAll(".repository-new-branch .dialog-actions button")].map((button) => button.textContent),
    create: [...document.querySelectorAll(".repository-new-branch .dialog-actions button")].find((button) => button.textContent === "Create and check out")?.disabled,
  })`);
  if (form.name !== typed || !form.focused || form.list) {
    throw new StepFailure(`The new-branch form does not replace the list with the typed name focused: ${JSON.stringify(form)}.`);
  }
  if (form.buttons.join("|") !== "Cancel|Create and check out" || form.create !== false) {
    throw new StepFailure(`The new-branch form's buttons are ${JSON.stringify(form.buttons)} (Create disabled: ${String(form.create)}).`);
  }
  await window.screenshot("05-new-branch");
  // Escape leaves the form and keeps the popover.
  await window.press("Escape");
  await window.waitUntil("Escape to return from the form to the search with its Create branch offer", () =>
    window.evaluate(`document.querySelector(".repository-new-branch") === null && document.querySelector(".repository-panel") !== null && document.querySelector(".repository-create-row") !== null`),
  );
  await window.waitUntil("the search to take the focus again", () =>
    window.evaluate(`document.activeElement?.getAttribute("aria-label") === "Find branch"`),
  );
  await retype(window, "");
  await window.waitUntil("the list to show every row", async () => (await listedRows(window)) === LINKED);
}

/** Replaces the text of the focused field. */
async function retype(window, text) {
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  if (text !== "") await window.type(text);
}

/** The New worktree sheet: a filterable Source branch pop-up and a search field over the specifications. */
async function checkCheckoutSheet(window) {
  await window.clickByName("New worktree…", { role: "button" });
  await window.waitForSelector(".worktree-checkout-dialog");
  try {
    await window.waitUntil("the sheet to list the committed specifications", async () =>
      (await window.evaluate(`document.querySelectorAll(".repository-spec-list input[type=checkbox]").length`)) === 3,
    );
  } catch (error) {
    await window.screenshot("00-new-worktree-without-specifications");
    throw new StepFailure(`${error.message} The sheet reads ${JSON.stringify(await window.evaluate(`document.querySelector(".worktree-checkout-dialog")?.innerText ?? null`))}.`);
  }
  const allChecked = await window.evaluate(`[...document.querySelectorAll(".worktree-checkout-dialog input[type=checkbox]")].filter((box) => box.closest(".repository-spec-list") === null && box.parentElement.textContent.trim() === "All specifications").every((box) => box.checked)`);
  if (!allChecked) throw new StepFailure("All specifications is not checked by default in the New worktree sheet.");
  await window.screenshot("06-new-worktree");

  // Source branch: a menu with a filter field.
  await window.click("#worktree-source-branch");
  await window.waitForSelector(".ps-menu-filter-field");
  await window.click(".ps-menu-filter-field");
  await window.type("f09");
  await window.waitUntil("the Source branch menu to filter", async () =>
    (await window.evaluate(`document.querySelectorAll(".ps-menu-item").length`)) === 1,
  );
  await window.screenshot("07-source-branch-filtered");
  await window.press("Enter");
  await window.waitUntil("the Source branch to change", async () =>
    (await window.evaluate(`document.querySelector("#worktree-source-branch").textContent`)).endsWith("f09"),
  );
  const stillOpen = await window.evaluate(`document.querySelector(".worktree-checkout-dialog")?.open ?? false`);
  if (!stillOpen) throw new StepFailure("Choosing a Source branch closed the New worktree sheet.");
  // Another branch has the same committed specifications here.
  await window.waitUntil("the specifications of the new branch", async () =>
    (await window.evaluate(`document.querySelectorAll(".repository-spec-list input[type=checkbox]").length`)) === 3,
  );

  // Search the specifications; the ones the filter hides keep their choice.
  await window.click('.worktree-checkout-dialog input[aria-label="Find specification"]');
  await window.type("beta");
  await window.waitUntil("the specification list to filter", async () =>
    (await window.evaluate(`document.querySelectorAll(".repository-spec-list input[type=checkbox]").length`)) === 1,
  );
  await window.clickByName("All specifications", { role: "checkbox" });
  const checkedWhileFiltered = await window.evaluate(`[...document.querySelectorAll(".repository-spec-list input[type=checkbox]")].map((box) => box.checked)`);
  if (checkedWhileFiltered.length !== 1 || !checkedWhileFiltered[0]) {
    throw new StepFailure(`Choosing specifications does not start from all of them: ${JSON.stringify(checkedWhileFiltered)}.`);
  }
  await window.click(".repository-spec-list input[type=checkbox]");
  await window.screenshot("08-specifications-filtered");
  await window.click('.worktree-checkout-dialog input[aria-label="Find specification"]');
  await retype(window, "");
  await window.waitUntil("the specification list to show every row", async () =>
    (await window.evaluate(`document.querySelectorAll(".repository-spec-list input[type=checkbox]").length`)) === 3,
  );
  const checkedAll = await window.evaluate(`[...document.querySelectorAll(".repository-spec-list input[type=checkbox]")].map((box) => box.checked)`);
  if (checkedAll.filter(Boolean).length !== 2) {
    throw new StepFailure(`Clearing the search should show two of the three specifications chosen: ${JSON.stringify(checkedAll)}.`);
  }
  await window.press("Escape");
  // Closing the sheet leaves the popover where it was.
  await window.waitUntil("the sheet to close and the popover to stay", () =>
    window.evaluate(`document.querySelector(".worktree-checkout-dialog") === null && document.querySelector(".repository-panel") !== null`),
  );
}

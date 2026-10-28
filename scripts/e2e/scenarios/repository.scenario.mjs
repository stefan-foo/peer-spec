// The Git dialog's Worktrees list with many linked worktrees (desktop/DESIGN.md improvement 75):
// every row keeps its own height and the list scrolls, instead of rows shrinking into each other;
// the Branches and Worktrees search; and the New worktree sheet's filterable Source branch and
// specification search (all specifications chosen by default).

import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "repository";
export const description = "open the Git dialog's Worktrees list with sixteen linked worktrees and check that its rows do not overlap and the list scrolls, search branches and worktrees, and use the New worktree sheet's Source branch and specification search";

const LINKED = 16;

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

/** The rows' boxes in the list: top, bottom, the title's and caption's clipped text. */
const rowGeometry = `(() => {
  const list = document.querySelector('.repository-list [role="listbox"]');
  const rows = [...list.querySelectorAll('[role="option"]')];
  return {
    scrollable: list.scrollHeight > list.clientHeight + 1,
    scrollHeight: list.scrollHeight,
    clientHeight: list.clientHeight,
    rows: rows.map((row) => {
      const box = row.getBoundingClientRect();
      const content = row.firstElementChild.getBoundingClientRect();
      return {
        top: box.top,
        bottom: box.bottom,
        contentHeight: content.height,
        title: row.querySelector(".repository-row-title")?.textContent ?? "",
        path: row.querySelector(".repository-path-start")?.textContent ?? "",
      };
    }),
  };
})()`;

export async function run(app) {
  const { window } = app;
  commitExtraSpecifications(app.projectDirectory);
  addLinkedWorktrees(app.projectDirectory);
  const beforeBrowse = spawnSync("git", ["status", "--porcelain"], {cwd: app.projectDirectory, encoding: "utf8"});
  if (beforeBrowse.status !== 0) throw new StepFailure("Could not inspect the fixture checkout.");
  await addFixtureProject(app);
  await window.clickByName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button" });
  await window.waitForSelector(".repository-popover");
  await window.waitUntil("the footer popover search to be focused", () =>
    window.evaluate(`document.activeElement?.getAttribute("aria-label") === "Find branch"`),
  );
  const passive = spawnSync("git", ["status", "--porcelain"], {cwd: app.projectDirectory, encoding: "utf8"});
  if (passive.status !== 0 || passive.stdout !== beforeBrowse.stdout) throw new StepFailure("Opening Git changed the fixture checkout.");
  await window.screenshot("00-git-popover");
  await window.press("Escape");
  await window.waitUntil("Escape returns focus to the footer", () => window.evaluate(`document.activeElement?.classList.contains("sidebar-footer-button") ?? false`));
  await window.clickByName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button" });
  await window.waitForSelector(".repository-popover");
  await window.clickByName("All branches and worktrees…", { role: "button" });
  await window.waitForSelector(".repository-dialog");
  // The dialog opens on its search field, so typing finds a branch or worktree at once.
  await window.waitUntil("the Git dialog's search field to be focused", () =>
    window.evaluate(`document.activeElement?.classList.contains("ps-search-input") ?? false`),
  );
  // Like every modal sheet, the Git dialog dims the page behind it: it is shown modally and its backdrop is not transparent.
  const backdrop = await window.evaluate(`(() => {
    const dialog = document.querySelector(".repository-dialog");
    return { modal: dialog.matches(":modal"), color: getComputedStyle(dialog, "::backdrop").backgroundColor };
  })()`);
  if (!backdrop.modal || backdrop.color === "rgba(0, 0, 0, 0)" || backdrop.color === "transparent") {
    throw new StepFailure(`The Git dialog does not dim the page: modal ${String(backdrop.modal)}, backdrop ${backdrop.color}.`);
  }
  await window.clickByName(`Worktrees (${String(LINKED + 1)})`, { role: "radio" });
  await window.waitForSelector('.repository-list [role="option"]');

  const geometry = await window.evaluate(rowGeometry);
  if (geometry.rows.length !== LINKED + 1) {
    throw new StepFailure(`The list shows ${String(geometry.rows.length)} worktrees; expected ${String(LINKED + 1)}.`);
  }
  if (!geometry.scrollable) throw new StepFailure("The worktree list does not scroll with many worktrees.");
  geometry.rows.forEach((row, index) => {
    const next = geometry.rows[index + 1];
    if (next !== undefined && next.top < row.bottom - 0.5) {
      throw new StepFailure(`Worktree row ${String(index + 2)} (${next.title}) starts at ${String(next.top)} px, inside row ${String(index + 1)} ending at ${String(row.bottom)} px.`);
    }
    if (row.bottom - row.top < row.contentHeight) {
      throw new StepFailure(`Worktree row ${String(index + 1)} is ${String(row.bottom - row.top)} px tall, shorter than its content (${String(row.contentHeight)} px).`);
    }
  });
  const linked = geometry.rows[1];
  if (!linked.path.startsWith("project") || !linked.path.includes("worktrees")) {
    throw new StepFailure(`A linked worktree's location reads ${JSON.stringify(linked.path)}; expected it from the main folder's name.`);
  }
  await window.screenshot("01-worktrees");

  // Scrolled to the last worktree the list still shows whole rows.
  await window.evaluate(`document.querySelector('.repository-list [role="listbox"]').scrollTop = 1e6`);
  await window.screenshot("02-worktrees-scrolled");

  await checkSearch(window);
  await checkCheckoutSheet(window);
  await checkBranchCreationLabel(window);
  await window.press("Escape");
  await window.waitUntil("closing the expanded Git browser returns focus to the footer", () =>
    window.evaluate(`document.querySelector(".repository-dialog") === null && document.activeElement?.classList.contains("sidebar-footer-button") === true`),
  );
}

/** The visible rows of the dialog's list. */
const listedRows = (window) => window.evaluate(`document.querySelectorAll('.repository-list [role="option"]').length`);

/** Long names stay readable in the creation action without crossing the sheet. */
async function checkBranchCreationLabel(window) {
  await window.click(".repository-dialog .ps-search-input");
  await retype(window, `feature/${"readable-name-".repeat(12)}`);
  await window.waitForSelector(".repository-create-branch");
  const room = await window.evaluate(`(() => {
    const button = document.querySelector('.repository-create-branch > button');
    const box = button.getBoundingClientRect();
    const sheet = button.closest('dialog').getBoundingClientRect();
    return box.left >= sheet.left && box.right <= sheet.right && button.scrollWidth <= button.clientWidth + 1;
  })()`);
  if (!room) throw new StepFailure("The long branch-creation label is clipped or overflows the Git dialog.");
  await window.screenshot("08-long-branch-creation");
  await retype(window, "");
}

/** Replaces the text of the focused field. */
async function retype(window, text) {
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  if (text !== "") await window.type(text);
}

/** The Branches and Worktrees search: focused when the dialog opens and filtering as the person types. */
async function checkSearch(window) {
  const icon = await window.evaluate(`document.querySelector(".ps-search-icon svg") !== null`);
  if (!icon) throw new StepFailure("The Git dialog's search field has no magnifier.");
  await window.click(".ps-search-input");
  await window.type("f07");
  await window.waitUntil("the worktree list to filter to one row", async () => (await listedRows(window)) === 1);
  await window.screenshot("03-worktrees-filtered");
  await retype(window, "");
  await window.waitUntil("the worktree list to show every row", async () => (await listedRows(window)) === LINKED + 1);

  await window.clickByName("Branches", { role: "radio" });
  await window.waitUntil("the branch list to show every branch", async () => (await listedRows(window)) === LINKED + 1);
  await window.click(".ps-search-input");
  await window.type("agent-a00ac8dc8a4850f05");
  await window.waitUntil("the branch list to filter to one row", async () => (await listedRows(window)) === 1);
  await retype(window, "");
  await window.waitUntil("the branch list to show every branch", async () => (await listedRows(window)) === LINKED + 1);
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
  await window.screenshot("04-new-worktree");

  // Source branch: a menu with a filter field.
  await window.click("#worktree-source-branch");
  await window.waitForSelector(".ps-menu-filter-field");
  await window.click(".ps-menu-filter-field");
  await window.type("f09");
  await window.waitUntil("the Source branch menu to filter", async () =>
    (await window.evaluate(`document.querySelectorAll(".ps-menu-item").length`)) === 1,
  );
  await window.screenshot("05-source-branch-filtered");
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
  await window.screenshot("06-specifications-filtered");
  await window.click('.worktree-checkout-dialog input[aria-label="Find specification"]');
  await retype(window, "");
  await window.waitUntil("the specification list to show every row", async () =>
    (await window.evaluate(`document.querySelectorAll(".repository-spec-list input[type=checkbox]").length`)) === 3,
  );
  const checkedAll = await window.evaluate(`[...document.querySelectorAll(".repository-spec-list input[type=checkbox]")].map((box) => box.checked)`);
  if (checkedAll.filter(Boolean).length !== 2) {
    throw new StepFailure(`Clearing the search should show two of the three specifications chosen: ${JSON.stringify(checkedAll)}.`);
  }
  await window.screenshot("07-specifications-cleared");
  await window.press("Escape");
}

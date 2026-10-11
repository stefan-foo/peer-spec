// The Git dialog's Worktrees list with many linked worktrees (desktop/DESIGN.md improvement 75):
// every row keeps its own height and the list scrolls, instead of rows shrinking into each other.

import { spawnSync } from "node:child_process";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "repository";
export const description = "open the Git dialog's Worktrees list with sixteen linked worktrees and check that its rows do not overlap and the list scrolls";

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
  addLinkedWorktrees(app.projectDirectory);
  await addFixtureProject(app);
  await window.clickByName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button" });
  await window.waitForSelector(".repository-dialog");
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
  await window.press("Escape");
}

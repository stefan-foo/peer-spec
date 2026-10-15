// Match another person's version (SPEC-009 D16, 2026-10-15), two real apps on one computer: the
// guest's project is a clone of the host's fixture repository, so the guest's code watch links it by
// itself (no Link step). The host moves to a new branch with a commit the guest does not have; the
// guest's "Different code" warning offers Match Alex's version, which fetches from the clone's
// origin (the host's folder, no network), switches the guest's checkout to feature/x and confirms
// "You're on feature/x, same as Alex." with Switch back, which returns it to main. The guest's
// local copy of the shared specification in that checkout is marked Read only. Light and dark
// screenshots. Needs the machine to allow the host's listener on its local network address.

import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY, launchApp } from "../app.mjs";
import { knownConsoleError } from "../known-console-errors.mjs";
import { StepFailure } from "../window.mjs";
import { admitRequest, enableCollaboration, requestJoin, startSharing } from "./collaboration-steps.mjs";
import {
  addFixtureProject,
  FIXTURE_PROJECT_NAME,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  READER_FRAME,
} from "./fixture-project.mjs";

export const name = "match-version";
export const description =
  "a guest whose project is a clone of the host's repository matches the host's new branch from the Different code warning, sees the confirmation with Switch back, switches back, and sees the local copy of the shared specification marked Read only";

const NOTICE = ".code-context-notice";

function git(directory, ...args) {
  const result = spawnSync(
    "git",
    ["-c", "user.name=Peer Spec E2E", "-c", "user.email=e2e@peer-spec.invalid", "-c", "commit.gpgsign=false", ...args],
    { cwd: directory, encoding: "utf8" },
  );
  if (result.status !== 0) throw new StepFailure(`git ${args.join(" ")} failed: ${result.stderr.trim()}`);
  return result.stdout.trim();
}

/** The code notice under the guest's title bar: its text and buttons. */
function notice(window) {
  return window.evaluate(`(() => {
    const notice = document.querySelector(${JSON.stringify(NOTICE)});
    if (notice === null) return null;
    return {
      text: notice.querySelector(".code-context-text")?.textContent ?? "",
      severity: notice.querySelector(".ps-notice")?.dataset.severity ?? null,
      buttons: [...notice.querySelectorAll(".ps-notice-action button")].map((button) => ({
        label: button.textContent || button.getAttribute("aria-label"),
        disabled: button.disabled,
      })),
    };
  })()`);
}

/** Chooses the Light or Dark appearance in Settings > General. */
async function setAppearance(window, appearance) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

export async function run(app) {
  const host = app.window;
  await addFixtureProject(app);
  await openFixtureDocument(host, "requirements.md", "E2E-001 Reading fixture");
  await enableCollaboration(host, "Alex");
  const link = await startSharing(host, FIXTURE_SPECIFICATION);

  const guestOutput = join(REPOSITORY, ".build", "e2e", name, "guest");
  const guestApp = await launchApp(`${name}-guest`, guestOutput);
  const failures = [];
  try {
    const guest = guestApp.window;
    // The guest's project is a clone of the host's repository: the same identity, the host's folder as origin.
    const clone = join(guestApp.runDirectory, "clone");
    git(REPOSITORY, "clone", "--quiet", app.projectDirectory, clone);
    await addFixtureProject({ window: guest, projectDirectory: clone });
    await enableCollaboration(guest, "Anna");
    await requestJoin(guest, link);
    await admitRequest(host, guest, "Anna", "commenter");

    // The host moves to a new branch with a commit the guest's clone does not have.
    git(app.projectDirectory, "switch", "--quiet", "-c", "feature/x");
    writeFileSync(join(app.projectDirectory, "notes.txt"), "A change on feature/x\n");
    git(app.projectDirectory, "add", "notes.txt");
    git(app.projectDirectory, "commit", "--quiet", "-m", "Work on feature/x");

    // The guest's warning names the host's branch and offers the match, from the code watch alone.
    await guest.clickByName("Requirements", { role: "tab" });
    const warned = await guest.waitUntil(
      "the guest's Different code warning with Match Alex's version",
      async () => {
        const shown = await notice(guest);
        return shown?.text.includes("feature/x") && shown.buttons.some((button) => button.label === "Match Alex's version" && !button.disabled)
          ? shown
          : null;
      },
      { timeout: 60_000 },
    );
    await guest.screenshot("01-guest-different-code");
    if (warned.severity !== "warning") throw new StepFailure(`The warning is ${JSON.stringify(warned)}.`);
    const clipped = await guest.truncatedTexts(`${NOTICE} button`);
    if (clipped.length > 0) throw new StepFailure(`The warning cuts off ${JSON.stringify(clipped)}.`);

    // The arrow lists every way: switching the checkout and a new worktree.
    await guest.click(`${NOTICE} button[aria-label='Ways to match']`);
    await guest.waitForSelector("[role='menu']");
    const ways = await guest.evaluate(`[...document.querySelectorAll("[role='menu'] [role='menuitem']")].map((entry) => entry.textContent)`);
    await guest.screenshot("02-guest-ways-to-match");
    if (ways.join("|") !== "Switch to feature/x|Open feature/x in new worktree") {
      throw new StepFailure(`The ways to match are ${JSON.stringify(ways)}.`);
    }
    await guest.press("Escape");

    // Match: fetch from origin, switch, confirm.
    await guest.clickByName("Match Alex's version", { role: "button" });
    const confirmed = await guest.waitUntil(
      "the confirmation",
      async () => {
        const shown = await notice(guest);
        return shown?.severity === "information" ? shown : null;
      },
      { timeout: 60_000 },
    );
    await guest.screenshot("03-guest-matched");
    if (confirmed.text !== "You're on feature/x, same as Alex." || !confirmed.buttons.some((button) => button.label === "Switch back")) {
      throw new StepFailure(`The confirmation is ${JSON.stringify(confirmed)}.`);
    }
    const branch = git(clone, "branch", "--show-current");
    if (branch !== "feature/x") throw new StepFailure(`The guest's checkout is on ${branch}; expected feature/x.`);

    await setAppearance(guest, "Dark");
    await guest.screenshot("04-guest-matched-dark");

    // Switch back returns the checkout to main.
    await guest.clickByName("Switch back", { role: "button" });
    await guest.waitUntil(
      "the checkout to be back on main",
      () => git(clone, "branch", "--show-current") === "main",
      { timeout: 60_000 },
    );
    await guest.waitUntil("the confirmation to say so", async () => (await notice(guest))?.text === "You're back on main.", {
      timeout: 30_000,
    });
    await guest.screenshot("05-guest-back-dark");

    // The local copy of the shared specification in the linked checkout is read only.
    await guest.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] [role=treeitem][aria-label^=${JSON.stringify(FIXTURE_SPECIFICATION)}] > .tree-row-specification`);
    await guest.waitForSelector(".document-bar-marker", { timeout: 20_000 });
    const marker = await guest.evaluate(`document.querySelector(".document-bar-marker").textContent`);
    if (marker !== "Read only") throw new StepFailure(`The marker says ${JSON.stringify(marker)}.`);
    await guest.waitUntil("the reader to show the local copy", () =>
      guest.evaluateInFrame(READER_FRAME, `document.querySelector("h1") !== null`),
      { timeout: 20_000 },
    );
    await guest.screenshot("06-guest-read-only-copy-dark");
    await setAppearance(guest, "Light");
    await guest.screenshot("07-guest-read-only-copy-light");
  } catch (error) {
    failures.push(error);
  }
  const unexpected = guestApp.consoleErrors.filter((candidate) => knownConsoleError(candidate) === undefined);
  try {
    await guestApp.quit();
  } catch (error) {
    failures.push(error);
  }
  if (failures.length === 0 && unexpected.length === 0) {
    guestApp.removeRunDirectory();
  } else {
    if (unexpected.length > 0) failures.push(new StepFailure(`Guest console errors:\n  ${unexpected.join("\n  ")}`));
    console.log(`    guest run directory kept: ${guestApp.runDirectory}`);
    throw failures[0];
  }
}

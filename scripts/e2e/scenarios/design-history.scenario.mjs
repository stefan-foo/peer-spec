// SPEC-024 T3.4, Version history (REQ-240; SCN-569, SCN-570, SCN-572, SCN-573; D60, D62, D67). The
// history entries are seeded into the app's store while the app is stopped (no direct-edit UI exists
// yet, so no other way writes an own change), with the stored copies they name; the app then runs
// against them. Covers: Version history… in the Design menu and Ctrl+Shift+H (no design-bar button), the
// list newest first with who and what, a grouped run of own changes that expands, the agent change's
// Discussion link, the oldest kept version, viewing an older version read only ("Viewing ‹time›", frame
// shows its bytes, selection tool off), Restore this version (a new change; newer versions stay), Back to
// current, Clear history… (confirmation) for one design, Settings → Storage's Local history row for all,
// and the start-up retention (7 days → the last 5, 120 entries in a day → 100). Not covered: a guest
// (no replica can be joined here) and Undo of a dropped entry (Undo comes with T3.3).

import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { DESIGN_BAR, DESIGN_BUTTON, DESIGN_FRAME, chooseMenuEntry, inDesign, openDesign } from "./design-steps.mjs";
import { invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  pinDiscussionsPanel,
  selectedFileTab,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "design-history";
export const description =
  "Version history: opened from the Design menu and Ctrl+Shift+H, lists kept versions newest first with groups, views an older one read only, restores it, goes back to current, clears one design and (in Settings) all history; start-up keeps the last 5 days and 100 versions";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const HISTORY = "designs/history.html";
const DAYS = "designs/days.html";
const MANY = "designs/many.html";
const PANEL = ".version-panel";
const BAR = ".version-bar";

/** A design whose heading names `label`, so a shown version is recognisable in the frame. */
const page = (label) => `<!doctype html>\n<html>\n<head><meta charset="utf-8"><title>${label}</title></head>\n<body><h1 id="title">${label}</h1></body>\n</html>\n`;
const digestOf = (text) => createHash("sha256").update(text).digest("hex");

const pad = (number) => String(number).padStart(2, "0");
/** The device's local calendar date of an instant, as the store records it for the days rule. */
const localDay = (date) => `${String(date.getFullYear())}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
/** An RFC 3339 UTC time without fractions, as the store records it. */
const recordedAt = (date) => `${date.toISOString().slice(0, 19)}Z`;

/** The files of the run's specification that the scenario seeds history for. */
function installFiles(projectDirectory) {
  const designs = join(projectDirectory, ".specs", FIXTURE_SPECIFICATION, "designs");
  mkdirSync(designs, { recursive: true });
  writeFileSync(join(designs, "history.html"), page("Version 4"));
  writeFileSync(join(designs, "days.html"), page("Day 6"));
  writeFileSync(join(designs, "many.html"), page("Edit 120"));
}

/**
 * Writes the history rows and the stored copies they name into the stopped app's store, and returns
 * the fixture specification's id.
 */
function seed(dataDirectory) {
  const database = new DatabaseSync(join(dataDirectory, "workbench.sqlite"));
  const specification = database.prepare("SELECT id FROM specifications WHERE path LIKE ? LIMIT 1").get(`%${FIXTURE_SPECIFICATION}`);
  check(specification !== undefined, "The store has no fixture specification to seed history for.");
  const store = (text) => {
    const digest = digestOf(text);
    const directory = join(dataDirectory, "objects", digest.slice(0, 2));
    mkdirSync(directory, { recursive: true });
    writeFileSync(join(directory, digest), text);
    return digest;
  };
  const insert = database.prepare(
    `INSERT INTO local_history(specification_id,relative_path,recorded_at,local_day,kind,person_id,proposal_id,conversation_id,summary,before_digest,after_digest,undoes)
     VALUES(?,?,?,?,?,?,?,?,?,?,?,?)`,
  );
  const now = Date.now();
  const add = (path, minutesAgo, kind, summary, before, after, extra = {}) => {
    const at = new Date(now - minutesAgo * 60_000);
    insert.run(
      specification.id,
      path,
      recordedAt(at),
      localDay(at),
      kind,
      extra.person ?? (kind === "AgentChange" ? null : "self"),
      extra.proposal ?? null,
      extra.conversation ?? null,
      summary,
      before === null ? null : store(before),
      after === null ? null : store(after),
      extra.undoes ?? null,
    );
  };

  // SCN-569: two own edits four minutes apart (one group), an accepted agent change, then an undo of the second edit.
  add(HISTORY, 50, "OwnChange", "Text “Version 0” → “Version 1”", page("Version 0"), page("Version 1"));
  add(HISTORY, 46, "OwnChange", "Text “Version 1” → “Version 2”", page("Version 1"), page("Version 2"));
  add(HISTORY, 30, "AgentChange", "Changed the heading", page("Version 2"), page("Version 3"), {
    proposal: "proposal-e2e",
    conversation: "conversation-e2e",
  });
  add(HISTORY, 10, "Undo", "Undo Text “Version 1” → “Version 2”", page("Version 3"), page("Version 4"), { undoes: 2 });

  // SCN-572: a design changed on 7 different days (the last 5 stay), another with 120 edits in one day (the newest 100).
  for (let day = 6; day >= 0; day -= 1) {
    const before = day === 6 ? page("Day 0") : page(`Day ${String(5 - day)}`);
    add(DAYS, day * 24 * 60 + 5, "OwnChange", `Day ${String(6 - day)}`, before, page(`Day ${String(6 - day)}`));
  }
  const edits = Array.from({ length: 121 }, (_, index) => page(`Edit ${String(index)}`));
  for (let edit = 1; edit <= 120; edit += 1) {
    add(MANY, 121 - edit, "OwnChange", `Edit ${String(edit)}`, edits[edit - 1], edits[edit]);
  }
  database.close();
  return specification.id;
}

const rows = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} .version-row`)})].map((row) => ({
    who: row.querySelector(".version-who")?.textContent ?? "",
    summary: row.querySelector(".version-summary")?.textContent ?? "",
    expanded: row.getAttribute("aria-expanded"),
    pressed: row.getAttribute("aria-pressed"),
    disabled: row.disabled,
  }))`);

const clickRow = (window, index) =>
  window.evaluate(`document.querySelectorAll(${JSON.stringify(`${PANEL} .version-row`)})[${String(index)}].click()`);

const frameHeading = (window) => inDesign(window, `document.getElementById("title")?.textContent ?? null`).catch(() => null);

async function openHistoryFromMenu(window) {
  await window.click(`${DESIGN_BUTTON} button[aria-label="More design actions"]`);
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Version history…");
  await window.waitForSelector(PANEL);
}

/**
 * The panel, the bar and the frame lie inside the window and the frame stays clear of the panel, once
 * the layout settles after a change of the window's size.
 */
async function assertLayout(window, where) {
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await checkLayout(window, where);
    } catch (error) {
      if (!(error instanceof StepFailure) || attempt === 10) throw error;
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
  }
}

async function checkLayout(window, where) {
  const found = await window.evaluate(`(() => {
    const rect = (selector) => { const r = document.querySelector(selector)?.getBoundingClientRect(); return r === undefined ? null : { left: r.left, right: r.right, top: r.top, bottom: r.bottom }; };
    const root = document.documentElement;
    const body = document.querySelector(${JSON.stringify(`${PANEL} .version-body`)});
    return {
      panel: rect(${JSON.stringify(PANEL)}),
      stage: rect(".design-stage"),
      box: rect(".design-frame-box"),
      view: { width: root.clientWidth, height: root.clientHeight },
      horizontal: root.scrollWidth - root.clientWidth,
      bodyOverflow: body === null ? 0 : body.scrollWidth - body.clientWidth,
      docked: document.querySelector(".design-stage")?.dataset.sidePanel === "docked",
    };
  })()`);
  check(found.panel !== null && found.stage !== null && found.box !== null, `${where}: the panel, the stage or the frame is missing.`);
  check(found.horizontal <= 0 && found.bodyOverflow <= 0, `${where}: horizontal overflow ${JSON.stringify(found)}.`);
  check(
    found.panel.left >= found.stage.left - 1 && found.panel.right <= found.stage.right + 1 && found.panel.top >= found.stage.top - 1 && found.panel.bottom <= found.stage.bottom + 1,
    `${where}: the panel leaves the stage ${JSON.stringify(found)}.`,
  );
  check(found.box.right - found.box.left >= 150, `${where}: the design is squeezed out ${JSON.stringify(found)}.`);
  // Docked, the design keeps clear of the panel; in a stage too narrow for the design, the panel and the floating
  // Discussions panel, the panel lies over the design instead of squeezing it (T3.3's shared side panel slot).
  if (found.docked) {
    check(found.box.right <= found.panel.left + 1, `${where}: the design lies under the docked panel ${JSON.stringify(found)}.`);
  }
}

export async function run(app) {
  const { window } = app;
  installFiles(app.projectDirectory);
  await addFixtureProject(app);
  await app.quit();
  const spec = seed(join(app.runDirectory, "data"));
  await app.restart();
  const history = app.window;

  // SCN-572: start-up kept the last 5 days of the design changed on 7 days, and 100 of the 120 edits.
  const days = await invoke(history, "version_history", { specification_id: spec, relative_path: DAYS });
  check(days.entries.length === 5 && days.entries[0].summary === "Day 6" && days.entries[4].summary === "Day 2", `The design changed on 7 days keeps ${JSON.stringify(days.entries.map((entry) => entry.summary))}; expected Day 6 to Day 2.`);
  const many = await invoke(history, "version_history", { specification_id: spec, relative_path: MANY });
  check(many.entries.length === 100 && many.entries[0].summary === "Edit 120" && many.entries[99].summary === "Edit 21", `The design with 120 edits keeps ${String(many.entries.length)} (${many.entries[0]?.summary}…${many.entries.at(-1)?.summary}); expected Edit 120 to Edit 21.`);

  await history.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  await history.waitUntil("the document tabs", async () => (await selectedFileTab(history)) !== null, { timeout: 20_000 });
  // D67: a Markdown document shows no design control and Ctrl+Shift+H does nothing.
  await history.focusApplicationPage();
  await history.press("h", { ctrl: true, shift: true });
  await new Promise((resolve) => setTimeout(resolve, 500));
  check(await history.evaluate(`document.querySelector(${JSON.stringify(DESIGN_BUTTON)}) === null && document.querySelector(${JSON.stringify(PANEL)}) === null`), "A Markdown document offers Version history.");

  await openDesign(history, HISTORY);
  await history.waitUntil("the current version", async () => (await frameHeading(history)) === "Version 4", { timeout: 20_000 });
  check(await history.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BAR} button[aria-label*="istory" i], ${DESIGN_BAR} button[aria-label*="ersion" i]`)}) === null`), "The design bar has a Version history button (D62).");
  await showDiscussionsPanel(history);
  await pinDiscussionsPanel(history);

  // SCN-569: the Design menu opens the panel; newest first, who and what, a grouped run, the agent change's discussion, the oldest version.
  await openHistoryFromMenu(history);
  await history.waitUntil("the kept versions", async () => (await rows(history)).length >= 4);
  let listed = await rows(history);
  check(
    listed.map((row) => row.who).join("|") === "You|Agent|You|Oldest kept version",
    `The panel lists ${JSON.stringify(listed.map((row) => row.who))}; expected You, Agent, You (the group), Oldest kept version.`,
  );
  check(listed[0].summary.startsWith("Undo "), `The newest row reads ${JSON.stringify(listed[0].summary)}.`);
  check(listed[2].expanded === "false" && listed[2].summary.includes("2 changes"), `The group row is ${JSON.stringify(listed[2])}.`);
  check(
    await history.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} .version-link`)})].map((link) => link.textContent).join() === "Discussion"`),
    "The agent change has no Discussion link, or another change has.",
  );
  await clickRow(history, 2);
  await history.waitUntil("the group to expand", async () => (await rows(history)).length === 6);
  listed = await rows(history);
  check(listed[3].summary.includes("(undone)") && listed[4].summary.includes("Version 0"), `The expanded group lists ${JSON.stringify(listed.slice(3, 5))}; the newer edit (undone) comes first.`);
  await history.screenshot("01-panel-1400");
  await assertLayout(history, "Panel at 1400 px");
  await clickRow(history, 2);

  // The shortcut closes and opens the panel (REQ-240.1).
  await history.focusApplicationPage();
  await history.press("h", { ctrl: true, shift: true });
  await history.waitUntil("the shortcut to close the panel", () => history.evaluate(`document.querySelector(${JSON.stringify(PANEL)}) === null`));
  await history.press("h", { ctrl: true, shift: true });
  await history.waitForSelector(PANEL);
  await history.waitUntil("the kept versions again", async () => (await rows(history)).length >= 4);

  // SCN-570: an older version is shown read only; Restore writes it as a new change; Back to current returns.
  await history.click(`${DESIGN_BUTTON} > .ps-button`);
  await history.waitForSelector(DESIGN_BAR);
  await clickRow(history, 1);
  await history.waitUntil("the agent change's version", async () => (await frameHeading(history)) === "Version 3", { timeout: 20_000 });
  const viewing = await history.evaluate(`document.querySelector(${JSON.stringify(BAR)})?.textContent ?? null`);
  check(viewing !== null && /Viewing (today|yesterday|\d)/.test(viewing) && viewing.includes("Back to current") && viewing.includes("Restore this version"), `The version bar reads ${JSON.stringify(viewing)}.`);
  check(await history.evaluate(`document.querySelector(${JSON.stringify(`${DESIGN_BAR} button[aria-label="Select"]`)})?.disabled === true`), "Select is not disabled while a version is shown.");
  check((await rows(history))[1].pressed === "true", "The viewed version is not marked in the list.");
  await history.screenshot("02-viewing-1400");
  await assertLayout(history, "Viewing at 1400 px");
  await history.clickByName("Restore this version", { role: "button" });
  await history.waitUntil("the restore to be listed", async () => (await rows(history)).length >= 5 && (await rows(history))[0].summary.startsWith("Restored"), { timeout: 20_000 });
  check(await history.evaluate(`document.querySelector(${JSON.stringify(BAR)}) === null`), "The version bar stays after Restore.");
  const restored = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, HISTORY), "utf8");
  check(restored === page("Version 3"), `The file after Restore is ${JSON.stringify(restored)}.`);
  await history.waitUntil("the restored design", async () => (await frameHeading(history)) === "Version 3");
  listed = await rows(history);
  check(listed.map((row) => row.who).join("|") === "You|You|Agent|You|Oldest kept version", `After Restore the panel lists ${JSON.stringify(listed.map((row) => row.who))}; the newer versions should stay.`);
  // The oldest version, then Back to current.
  await clickRow(history, listed.length - 1);
  await history.waitUntil("the oldest version", async () => (await frameHeading(history)) === "Version 0", { timeout: 20_000 });
  check((await history.evaluate(`document.querySelector(${JSON.stringify(BAR)})?.textContent ?? ""`)).includes("oldest kept version"), "The oldest version is not named on the bar.");
  await history.clickByName("Back to current", { role: "button" });
  await history.waitUntil("the current version again", async () => (await frameHeading(history)) === "Version 3" && (await history.evaluate(`document.querySelector(${JSON.stringify(BAR)}) === null`)), { timeout: 20_000 });

  // Layout at 900 px, light and dark, with the Discussions panel pinned.
  for (const appearance of ["Light", "Dark"]) {
    await history.setAppearance(appearance);
    for (const width of [1400, 900]) {
      await history.emulateViewport(width, 800);
      await assertLayout(history, `${appearance} at ${String(width)} px`);
      await history.screenshot(`03-${appearance.toLowerCase()}-${String(width)}`);
    }
    await history.emulateViewport(null);
  }
  await history.setAppearance("Light");
  await clickRow(history, 1);
  await history.waitUntil("a version to be shown", async () => (await history.evaluate(`document.querySelector(${JSON.stringify(BAR)}) !== null`)));
  await history.emulateViewport(900, 800);
  await assertLayout(history, "Viewing at 900 px");
  await history.screenshot("04-viewing-900");
  await history.emulateViewport(null);
  await history.clickByName("Back to current", { role: "button" });

  // SCN-573: Clear history… empties this design's list after confirmation; the file stays; other designs keep theirs.
  await history.click(`${PANEL} button[aria-label="More version history actions"]`);
  await history.waitForSelector('[role="menu"]');
  await chooseMenuEntry(history, "Clear history…");
  await history.waitForName("Clear version history?", { role: "dialog" });
  await history.screenshot("05-clear-confirmation");
  await history.clickByName("Clear history", { role: "button" });
  await history.waitUntil("the list to empty", async () => (await rows(history)).length === 0);
  check((await history.evaluate(`document.querySelector(${JSON.stringify(`${PANEL} .version-empty`)})?.textContent ?? null`)) === "No versions kept", "The emptied panel does not say so.");
  check(readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, HISTORY), "utf8") === page("Version 3"), "Clearing history changed the file.");
  check((await invoke(history, "version_history", { specification_id: spec, relative_path: DAYS })).entries.length === 5, "Clearing one design's history cleared another's.");
  await history.screenshot("06-cleared");

  // Settings → Storage: the Local history row with its size, and Clear history… for every document.
  await history.focusApplicationPage();
  await history.press(",", { ctrl: true });
  await history.waitForSelector(".settings-view");
  await history.clickByName("Storage and diagnostics", { role: "option" });
  await history.waitForText("Local history");
  await history.waitUntil("the size", async () => /kept on this device/.test(await history.evaluate(`document.querySelector(".settings-view")?.textContent ?? ""`)), { timeout: 20_000 });
  await history.screenshot("07-settings-local-history");
  const size = await invoke(history, "local_history_size");
  check(size > 0, `Local history size is ${String(size)} bytes while other designs keep versions.`);
  await history.clickByName("Clear history…", { role: "button" });
  await history.waitForName("Clear local history?", { role: "dialog" });
  await history.screenshot("08-settings-clear-confirmation");
  await history.clickByName("Clear history", { role: "button" });
  await history.waitUntil("local history to be empty", async () => (await invoke(history, "local_history_size")) === 0 && (await invoke(history, "version_history", { specification_id: spec, relative_path: DAYS })).entries.length === 0, { timeout: 20_000 });
  await history.screenshot("09-settings-cleared");
}

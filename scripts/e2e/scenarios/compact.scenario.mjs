// Compact now from the composer: after a fake-Codex turn the `/` list offers /compact (enabled,
// "Compact your agent's context"); choosing it and sending shows the run line "Compacting…" with a
// spinner while the fake holds its compaction, then the line goes away, the field is empty, no
// failure notice shows and no message was posted. The fake received `thread/compact/start` on the
// discussion's thread. Needs fake-codex.exe.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { FIELD, fixtureSpecification, messageCounts, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "compact";
export const description =
  "after a fake-Codex turn the / list offers /compact; sending it shows the Compacting… run line with a spinner until the fake's compaction ends, then nothing is left and no message is posted (needs the fake-codex binary)";

const QUESTION = "Which retry rule is the longest?";
const COMPOSER = `${PANEL_THREAD} .composer`;
const ROW = ".skill-popup-row";
const COMPACTING = `${COMPOSER} .agent-run-line .agent-run-status[role=status]`;

/** The `/compact` row of the open `/` list: its tooltip and whether it is disabled, or `null`. */
const compactRow = (window) =>
  window.evaluate(`(() => {
    const row = [...document.querySelectorAll(${JSON.stringify(ROW)})].find((row) => row.querySelector(".skill-popup-name")?.textContent === "/compact");
    return row === undefined ? null : { title: row.title, disabled: row.getAttribute("aria-disabled") === "true" };
  })()`);

/** The text of the composer's run line, or `null` when it shows none. */
const runLine = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(COMPACTING)})?.textContent.trim() ?? null`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Codex answer.", { requests });

  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "Codex answer.");
  // The context reading names the ended turn's context, so the command is offered.
  await window.click(FIELD);
  await window.type("/comp");
  await window.waitUntil("the / list to offer /compact enabled", async () => (await compactRow(window))?.disabled === false, { timeout: 30_000 })
    .catch(async () => { throw new StepFailure(`The /compact row is ${JSON.stringify(await compactRow(window))}; expected it enabled.`); });
  const row = await compactRow(window);
  if (row.title !== "Compact your agent's context") throw new StepFailure(`The /compact row's tooltip reads ${JSON.stringify(row.title)}.`);
  await window.screenshot("01-compact-offered");

  const before = await messageCounts(window, specification.id);
  await window.press("Enter");
  await window.waitUntil("the chosen /compact to close the list", () => window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value === "/compact "`));
  await window.waitUntil("the / list to close", () => window.evaluate(`document.querySelector(${JSON.stringify(ROW)}) === null`));
  await window.press("Enter");
  await window.waitUntil("the composer to say Compacting…", async () => (await runLine(window)) === "Compacting…", { timeout: 30_000 });
  const spinner = await window.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} .agent-run-line .composer-progress`)}) !== null`);
  if (!spinner) throw new StepFailure("The Compacting… line has no spinner.");
  await window.screenshot("02-compacting");

  await window.waitUntil("the Compacting… line to go away", async () => (await runLine(window)) === null, { timeout: 60_000 });
  const after = await window.evaluate(`(() => ({
    field: document.querySelector(${JSON.stringify(FIELD)}).value,
    notices: [...document.querySelectorAll(${JSON.stringify(`${COMPOSER} .ps-notice`)})].map((notice) => notice.textContent.trim()),
  }))()`);
  if (after.field !== "" || after.notices.length > 0) throw new StepFailure(`After compacting the composer shows ${JSON.stringify(after)}.`);
  const counts = await messageCounts(window, specification.id);
  if (counts.human !== before.human || counts.agent !== before.agent) {
    throw new StepFailure(`Compacting posted a message: ${JSON.stringify(before)} before, ${JSON.stringify(counts)} after.`);
  }
  if (!readFileSync(requests, "utf8").includes("thread/compact/start")) {
    throw new StepFailure("The fake Codex did not receive thread/compact/start.");
  }
  await window.screenshot("03-compacted");
}

// SPEC-020 SCN-397 and D9 with SPEC-035 D5: with Apply directly, in two discussions of one app.
// Applied: the agent edits in place; its turn change's card reads Accepted with every changed file listed.
// Once someone writes after it the card folds to one line; a click shows it again.
// Deleted: a change that deletes a file (design.md) is applied in place too (nothing is held any more). Its
// card offers Undo, and Undo brings design.md back.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { enableAutoAccept, sendMessage, startDiscussion, transcriptShows, waitForCards } from "./conversation-steps.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "change-card-auto-accept";
export const description =
  "with Apply directly, an in-place change shows its card open with the file rows, folds to one line after a later message and opens again on a click; deleting design.md is applied in place and Undo on its card brings the file back";

const CARD = `${PANEL_THREAD} .proposal-card`;
const DELETE_REQUEST = "Remove the design document";
const ELSEWHERE_REQUEST = "Note the retry rules in the project notes";
const OUTSIDE_ONLY_REQUEST = "Write the project changelog";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enableAutoAccept(window);
  const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");
  await installFakeProvider(app, "Retries stop on a hard failure.\n\nAdded the retries section.", {
    workspaceSteps: [{ write: { path: "requirements.md", contents: `${original}\n## Retries\n\nRetries stop on a hard failure.\n` } }],
    answers: [
      { contains: DELETE_REQUEST, finalText: "The design is obsolete.\n\nRemoved the design.", workspaceSteps: [{ delete: "design.md" }] },
      // Two folders up from the specification is the project folder: a write there is outside the specification.
      // A turn that changes nothing in the specification, only a file beside it.
      { contains: OUTSIDE_ONLY_REQUEST, finalText: "Noted the changes.\n\nWrote the changelog.", workspaceSteps: [{ write: { path: "../../CHANGELOG.md", contents: "# Changes\n" } }] },
      { contains: ELSEWHERE_REQUEST, finalText: "Noted the rules.\n\nWrote the project notes.", workspaceSteps: [{ write: { path: "notes.md", contents: "# Notes\n" } }, { write: { path: "../../project-notes.md", contents: "Retries stop on a hard failure.\n" } }] },
    ],
  });

  // Applied: the change is applied at once; its card names the file and stays open while nobody wrote after it.
  await startDiscussion(window);
  await sendMessage(window, "Add a retries section");
  const [applied] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Accepted"), "the applied change card");
  await transcriptShows(window, "Added the retries section.");
  if (applied.folded || applied.files !== 1) {
    throw new StepFailure(`The applied card reads ${JSON.stringify(applied)}; expected it open with one file row.`);
  }
  await window.screenshot("01-applied-open");

  // A message after it folds the card to one line (title, state and counts remain).
  await setRecipient(window, PANEL_THREAD, "chat");
  await sendMessage(window, "Thanks, that is what I wanted");
  await transcriptShows(window, "Thanks, that is what I wanted");
  const [folded] = await waitForCards(window, 1, (cards) => cards[0].folded, "the applied card to fold");
  if (folded.files !== 0 || !folded.header.includes("Accepted") || !/\+\d+ −\d+/.test(folded.header)) {
    throw new StepFailure(`The folded card reads ${JSON.stringify(folded)}; expected one line with its state and counts and no file rows.`);
  }
  await window.screenshot("02-applied-folded");

  // A click shows the card again.
  await window.click(`${CARD} .change-card-folded`);
  await waitForCards(window, 1, (cards) => !cards[0].folded && cards[0].files === 1, "the card to open again");
  await window.screenshot("03-applied-opened-again");

  // Deleted: a second discussion asks to delete design.md; the change is applied in place and Undo brings it back.
  const designFile = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "design.md");
  const design = readFileSync(designFile, "utf8");
  await startDiscussion(window);
  await sendMessage(window, DELETE_REQUEST);
  const [deleted] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Accepted"), "the deletion's card").catch(async (error) => {
    await window.screenshot("failed-deletion");
    throw error;
  });
  await transcriptShows(window, "Removed the design.");
  await window.waitUntil("design.md to be deleted", () => !existsSync(designFile), { timeout: 30_000 });
  if (deleted.header.includes("Held") || !deleted.buttons.includes("Undo")) {
    throw new StepFailure(`The card reads ${JSON.stringify(deleted)}; expected an applied change with Undo and no hold.`);
  }
  await window.screenshot("04-deleted-in-place");

  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].find((button) => button.textContent.trim() === "Undo")?.click()`);
  await window.waitUntil("design.md to come back", () => existsSync(designFile) && readFileSync(designFile, "utf8") === design, { timeout: 30_000 });
  // The older change is a summary; the Undo itself is a second card with its own details.
  await waitForCards(window, 2, (cards) => cards[0].buttons.includes("Show changes") && cards[1].header.includes("Accepted"), "the older summary beside the Undo's own card");
  await window.waitUntil("the older change to read Undone without loading evidence", () => window.evaluate(`(() => {
    const card = document.querySelector(${JSON.stringify(CARD)});
    return card.querySelector('.proposal-secondary')?.textContent === 'Undone' && !card.innerText.includes('Loading suggestion');
  })()`));
  await window.screenshot("05-undone");
  await window.clickByName("Show changes", { role: "button" });
  await waitForCards(window, 2, (cards) => cards[0].header.includes("Undone") && cards[0].files === 1, "the older change to load its file when opened");

  // Elsewhere: a file the agent wrote outside the specification folder is a plain row of the turn change's card, after
  // the specification's files: its name and the Added mark, no lines, no Undo of its own, no helper text.
  await startDiscussion(window);
  await sendMessage(window, ELSEWHERE_REQUEST);
  await transcriptShows(window, "Wrote the project notes.").catch(async (error) => {
    await window.screenshot("failed-elsewhere-transcript");
    throw error;
  });
  await waitForCards(window, 1, (cards) => cards[0].header.includes("Accepted"), "the card of the turn that also wrote elsewhere");
  const rows = JSON.parse(await window.evaluate(`JSON.stringify({
    title: document.querySelector(${JSON.stringify(`${CARD} .change-card-title`)})?.textContent ?? null,
    rows: [...document.querySelectorAll(${JSON.stringify(`${CARD} .change-card-file-row`)})].map((row) => ({
      text: row.innerText.replace(/\\s+/g, " ").trim(),
      button: row.tagName === "BUTTON",
      mark: row.querySelector(".changed-file-mark")?.textContent ?? null,
      counts: row.querySelector(".change-card-count") !== null,
    })),
    leftover: /no Undo|Elsewhere in the project|Changed elsewhere|Not included/.test(document.querySelector(${JSON.stringify(PANEL_THREAD)}).innerText),
  })`));
  const elsewhere = rows.rows.find((row) => row.text.includes("project-notes.md"));
  if (rows.title !== "2 files changed" || elsewhere === undefined || elsewhere.button || elsewhere.mark !== "A" || elsewhere.counts || /Undo|suggestion|elsewhere/i.test(elsewhere.text) || rows.leftover) {
    throw new StepFailure(`The card reads ${JSON.stringify(rows)}; expected "2 files changed" with project-notes.md as a plain row marked A, with no counts or helper text, and no separate list.`);
  }
  await window.screenshot("06-changed-elsewhere");

  // The review's file list shows the same file as a row beside its diff list.
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector(".proposal-review-outside-row");
  await window.screenshot("07-review-changed-elsewhere");
  await window.press("Escape");

  // Only outside: a turn that changed nothing in the specification still shows its card, with the file, no Undo.
  await startDiscussion(window);
  await sendMessage(window, OUTSIDE_ONLY_REQUEST);
  await transcriptShows(window, "Wrote the changelog.");
  const [only] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Accepted"), "the card of the turn that changed only a file outside the specification");
  const onlyFacts = JSON.parse(await window.evaluate(`JSON.stringify({
    title: document.querySelector(${JSON.stringify(`${CARD} .change-card-title`)})?.textContent ?? null,
    rows: [...document.querySelectorAll(${JSON.stringify(`${CARD} .change-card-file-row`)})].map((row) => row.innerText.replace(/\\s+/g, " ").trim()),
  })`));
  if (only.buttons.includes("Undo") || !only.buttons.includes("Review") || onlyFacts.title !== "1 file changed" || onlyFacts.rows.length !== 1 || !onlyFacts.rows[0].includes("CHANGELOG.md")) {
    throw new StepFailure(`The outside-only card reads ${JSON.stringify({ only, onlyFacts })}; expected "1 file changed" listing CHANGELOG.md with Review and no Undo.`);
  }
  await window.screenshot("08-changed-only-elsewhere");
  await window.clickByName("Review", { role: "button" });
  await window.waitForSelector(".proposal-review-outside-row");
  // No specification file changed: the dialog is its file list, as tall as that list, with no diff pane.
  const sizes = JSON.parse(await window.evaluate(`JSON.stringify((() => {
    const height = (selector) => document.querySelector(selector)?.getBoundingClientRect().height ?? null;
    return {
      dialog: height(".proposal-review"),
      body: height(".proposal-review-body"),
      panes: height(".proposal-review-panes"),
      files: height(".proposal-review-files"),
      pane: document.querySelector(".proposal-review-file") !== null,
    };
  })())`));
  if (sizes.pane || sizes.dialog > 400) throw new StepFailure(`The review of a change outside the specification is ${JSON.stringify(sizes)}; expected a dialog as tall as its file list without a diff pane.`);
  await window.screenshot("09-review-only-elsewhere");
  await window.press("Escape");
}

// SPEC-020 SCN-397 and D9, with auto-accept on, in two discussions of one app.
// Applied: the agent's change is applied and its card reads Accepted with every changed file listed.
// Once someone writes after it the card folds to one line; a click shows it again. The change is three
// lines: the fixture document is short, and a larger share of it would be held for review instead.
// Held: a change that deletes a file (design.md) is not applied (a modified design document is, since
// a74ef66d). Its card says why ("Held: deletes a file"), still offers Accept and Reject, and stays open
// after a later message, because a card that needs a decision never folds.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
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
  "with auto-accept on, an applied change shows its card open with the file rows, folds to one line after a later message and opens again on a click; deleting design.md is held for review: its card says why, offers Accept and Reject, and stays open after a later message";

const CARD = `${PANEL_THREAD} .proposal-card`;
const HELD_REQUEST = "Remove the design document";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await enableAutoAccept(window, specification.id);
  const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");
  await installFakeProvider(app, "Retries stop on a hard failure.\n\nAdded the retries section.", {
    workspaceSteps: [{ write: { path: "requirements.md", contents: `${original}\n## Retries\n\nRetries stop on a hard failure.\n` } }],
    answers: [{ contains: HELD_REQUEST, finalText: "The design is obsolete.\n\nRemoved the design.", workspaceSteps: [{ delete: "design.md" }] }],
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

  // Held: a second discussion asks to delete design.md.
  await startDiscussion(window);
  await sendMessage(window, HELD_REQUEST);
  const [held] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Held"), "the held change card");
  await transcriptShows(window, "Removed the design.");
  if (!held.header.includes("Held: deletes a file") || held.header.includes("Accepted")) {
    throw new StepFailure(`The card reads ${JSON.stringify(held.header)}; expected "Held: deletes a file" and not Accepted.`);
  }
  for (const label of ["Accept", "Reject"]) {
    if (!held.buttons.includes(label)) throw new StepFailure(`The held card offers ${JSON.stringify(held.buttons)}; expected ${label}.`);
  }
  await window.screenshot("04-held");

  // A message after it does not fold it: it still waits for a decision.
  await setRecipient(window, PANEL_THREAD, "chat");
  await sendMessage(window, "I will look at it later");
  await transcriptShows(window, "I will look at it later");
  const [after] = await waitForCards(window, 1, () => true, "the held card after a later message");
  if (after.folded || after.files !== 1 || !after.buttons.includes("Accept")) {
    throw new StepFailure(`After a later message the held card reads ${JSON.stringify(after)}; expected it open with Accept.`);
  }
  await window.screenshot("05-held-still-open");
}

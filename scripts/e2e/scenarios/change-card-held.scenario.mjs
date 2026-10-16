// SPEC-020 SCN-397 (held part) and D9: with auto-accept on, a change to a design document is not
// applied. Its card says why ("Held: design document"), still offers Accept and Reject, and stays open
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

export const name = "change-card-held";
export const description =
  "with auto-accept on, a change to design.md is held for review: its card says why, offers Accept and Reject, and stays open after a later message";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await enableAutoAccept(window, specification.id);
  const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "design.md"), "utf8");
  await installFakeProvider(app, JSON.stringify({ answer: "Added a note to the design.", proposal: { rationale: "Record the retry decision." } }), {
    workspaceSteps: [{ write: { path: "design.md", contents: `${original}\n## Retries\n\nRetries stop on a hard failure.\n` } }],
  });

  await startDiscussion(window);
  await sendMessage(window, "Record the retry decision in the design");
  const [held] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Held"), "the held change card");
  await transcriptShows(window, "Added a note to the design.");
  if (!held.header.includes("Held: design document") || held.header.includes("Accepted")) {
    throw new StepFailure(`The card reads ${JSON.stringify(held.header)}; expected "Held: design document" and not Accepted.`);
  }
  for (const label of ["Accept", "Reject"]) {
    if (!held.buttons.includes(label)) throw new StepFailure(`The held card offers ${JSON.stringify(held.buttons)}; expected ${label}.`);
  }
  await window.screenshot("01-held");

  // A message after it does not fold it: it still waits for a decision.
  await setRecipient(window, PANEL_THREAD, "chat");
  await sendMessage(window, "I will look at it later");
  await transcriptShows(window, "I will look at it later");
  const [after] = await waitForCards(window, 1, () => true, "the card after a later message");
  if (after.folded || after.files !== 1 || !after.buttons.includes("Accept")) {
    throw new StepFailure(`After a later message the held card reads ${JSON.stringify(after)}; expected it open with Accept.`);
  }
  await window.screenshot("02-held-still-open");
}

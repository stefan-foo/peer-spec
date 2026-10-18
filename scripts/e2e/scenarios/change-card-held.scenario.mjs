// SPEC-020 SCN-397 (held part) and D9: with auto-accept on, a change that deletes a file (design.md) is
// not applied (a modified design document is, since a74ef66d). Its card says why ("Held: deletes a file"), still offers Accept and Reject, and stays open
// after a later message, because a card that needs a decision never folds.

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { enableAutoAccept, sendMessage, startDiscussion, transcriptShows, waitForCards } from "./conversation-steps.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "change-card-held";
export const description =
  "with auto-accept on, deleting design.md is held for review: its card says why, offers Accept and Reject, and stays open after a later message";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await enableAutoAccept(window, specification.id);
  await installFakeProvider(app, JSON.stringify({ answer: "Removed the design.", proposal: { rationale: "The design is obsolete." } }), {
    workspaceSteps: [{ delete: "design.md" }],
  });

  await startDiscussion(window);
  await sendMessage(window, "Remove the design document");
  const [held] = await waitForCards(window, 1, (cards) => cards[0].header.includes("Held"), "the held change card");
  await transcriptShows(window, "Removed the design.");
  if (!held.header.includes("Held: deletes a file") || held.header.includes("Accepted")) {
    throw new StepFailure(`The card reads ${JSON.stringify(held.header)}; expected "Held: deletes a file" and not Accepted.`);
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

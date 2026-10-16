// SPEC-020 SCN-397 (applied part): with auto-accept on, the agent's change is applied and its card
// reads Accepted with every changed file listed. Once someone writes after it the card folds to one
// line; a click shows it again. The change is three lines: the fixture document is short, and a larger
// share of it would be held for review instead (see `change-card-held`).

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

export const name = "change-card-folding";
export const description =
  "with auto-accept on, an applied change shows its card open with the file rows; after a later message it folds to one line, and a click opens it again";

const CARD = `${PANEL_THREAD} .proposal-card`;

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await enableAutoAccept(window, specification.id);
  const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");
  await installFakeProvider(app, JSON.stringify({ answer: "Added the retries section.", proposal: { rationale: "Retries stop on a hard failure." } }), {
    workspaceSteps: [{ write: { path: "requirements.md", contents: `${original}\n## Retries\n\nRetries stop on a hard failure.\n` } }],
  });

  // The change is applied at once; its card names the file and stays open while nobody wrote after it.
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
}

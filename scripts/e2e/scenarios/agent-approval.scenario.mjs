// An action outside the turn's rules asks the person in the discussion: the fake Codex asks to run
// a command that needs the network, the discussion shows the approval card (command and host) and
// holds the turn. Allow lets the turn finish with the answer it gives when allowed; in a second
// discussion Deny finishes it with the answer it gives when refused. The card is gone after each.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "agent-approval";
export const description =
  "A command that needs the network asks in the discussion with an approval card; Allow and Deny each answer the held turn and the card goes";

const CARD = `${PANEL_THREAD} .agent-approval`;
const COMMAND = "glab mr view 7";
const HOST = "gitlab.com";

/** Clicks the card's button named `label` once it is enabled. */
async function decide(window, label) {
  const button = `[...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].find((button) => button.textContent.trim() === ${JSON.stringify(label)})`;
  await window.waitUntil(`${label} to be enabled`, async () => window.evaluate(`${button}?.disabled === false`));
  await window.evaluate(`${button}.click()`);
}

/** Waits for the card and checks what it shows. */
async function expectCard(window) {
  await window.waitForSelector(CARD, { timeout: 60_000 });
  const card = await window.evaluate(`document.querySelector(${JSON.stringify(CARD)}).innerText`);
  for (const text of ["Allow network access?", COMMAND, HOST, "Deny", "Allow"]) {
    if (!card.includes(text)) throw new StepFailure(`The approval card lacks ${JSON.stringify(text)}: ${JSON.stringify(card)}.`);
  }
}

export async function run(app) {
  await addFixtureProject(app);
  await installFakeProvider(app, "unused", { approval: { command: COMMAND, host: HOST, allowedText: "The merge request was read.", deniedText: "Not read: the network was refused." } });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  await ask(window, specification.id, "Read merge request 7");
  await openDiscussionRow(window, "Read merge request 7");
  await expectCard(window);
  const status = await window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .agent-run-status`)})?.textContent ?? null`);
  if (status !== "Waiting for your approval") throw new StepFailure(`The status line reads ${JSON.stringify(status)}, expected "Waiting for your approval".`);
  await window.screenshot("01-approval-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-approval-dark");
  await window.setAppearance("Light");
  await decide(window, "Allow");
  await transcriptShows(window, "The merge request was read.");
  await window.waitUntil("the approval card to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });

  await ask(window, specification.id, "Read merge request 8");
  await openDiscussionRow(window, "Read merge request 8");
  await expectCard(window);
  await decide(window, "Deny");
  await transcriptShows(window, "Not read: the network was refused.");
  await window.waitUntil("the approval card to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });
  await window.screenshot("03-after-deny");
}

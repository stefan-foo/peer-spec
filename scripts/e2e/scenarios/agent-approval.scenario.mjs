// An action outside the turn's rules asks the person in the discussion: the fake Codex asks to run
// a command that needs the network, the discussion shows the approval card (command and host) and
// holds the turn. Allow lets the turn finish with the answer it gives when allowed; in a second
// discussion Deny finishes it with the answer it gives when refused. A native command request
// also shows the sandbox exception warning and the provider's reason.

import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";

export const name = "agent-approval";
export const description =
  "A command that needs the network asks in the discussion with an approval card; Allow and Deny each answer the held turn and the card goes";

const CARD = `${PANEL_THREAD} .agent-approval`;
const COMMAND = "glab mr view 7";
const HOST = "gitlab.com";

/** Waits for the card with the core's question, the command and the host, and its answers enabled. */
async function expectCard(window) {
  await window.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
  for (const text of ["Allow this network access?", COMMAND, HOST]) await window.waitForText(text);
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
  // The form replaces the run's status line; the transcript's work line says the turn waits.
  await window.waitUntil(
    "the work line to wait for you",
    () => window.evaluateInFrame(TRANSCRIPT, `[...document.querySelectorAll(".discussion-work-label")].some((label) => label.textContent === "Waiting for you")`),
    { timeout: 20_000 },
  );
  await window.screenshot("01-approval-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-approval-dark");
  await window.setAppearance("Light");
  await window.clickByName("Allow", { role: "button" });
  await transcriptShows(window, "The merge request was read.");
  await window.waitUntil("the approval card to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });

  await ask(window, specification.id, "Read merge request 8");
  await openDiscussionRow(window, "Read merge request 8");
  await expectCard(window);
  await window.clickByName("Deny", { role: "button" });
  await transcriptShows(window, "Not read: the network was refused.");
  await window.waitUntil("the approval card to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });
  await window.screenshot("03-after-deny");

  const signingCommand = 'git commit -S -m "Fixture"';
  await installFakeProvider(app, "unused", {
    fileName: "signing-provider",
    approval: {
      command: signingCommand,
      reason: "Signing needs the configured Git key.",
      allowedText: "The signed fixture commit was allowed.",
      deniedText: "The signed fixture commit was declined.",
    },
  });
  await app.restart();
  const signingWindow = app.window;
  await openFixtureDocument(signingWindow, "requirements.md", "E2E-001 Reading fixture");
  await ask(signingWindow, specification.id, "Create a signed fixture commit");
  await openDiscussionRow(signingWindow, "Create a signed fixture commit");
  await signingWindow.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
  for (const text of ["Allow this command?", signingCommand, "outside the sandbox", "Signing needs the configured Git key."]) {
    await signingWindow.waitForText(text);
  }
  await signingWindow.screenshot("04-sandbox-exception");
  await signingWindow.clickByName("Allow", { role: "button" });
  await transcriptShows(signingWindow, "The signed fixture commit was allowed.");

}

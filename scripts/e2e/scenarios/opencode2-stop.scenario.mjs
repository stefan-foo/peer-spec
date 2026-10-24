// Stop over OpenCode 2.x's HTTP server on the real window: a turn of the fake OpenCode 2.x server
// starts a subagent session and holds; Stop (the empty composer's send button) interrupts the
// subagent's session and the turn's session, the run ends Stopped with the neutral "Stopped" line
// and no error notice. Needs fake-opencode.exe.

import { StepFailure } from "../window.mjs";
import { TRANSCRIPT, fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeOpenCode2, invoke, OPENCODE2_CHOICE } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "opencode2-stop";
export const description =
  "Stop during a held fake OpenCode 2.x turn with a subagent interrupts both sessions (checked in the fake's requests); the run ends Stopped with the neutral Stopped line and no error notice";

const COMPOSER = `${PANEL_THREAD} .composer`;
const STOP = `${COMPOSER} button[aria-label="Stop"]`;

export async function run(app) {
  await addFixtureProject(app);
  const requests = await installFakeOpenCode2(app, { turns: [[
    { text: "Working on it." },
    { child: "A subagent's text is not shown." },
    { wait_interrupt: true },
  ]] });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, "Question to stop", OPENCODE2_CHOICE);
  await openDiscussionRow(window, "Question to stop");
  await window.waitUntil("the turn to be held", async () =>
    (await invoke(window, "agent_run", { run_id: turn.submission_id })).status === "Running"
      && requests().some((request) => request.path.endsWith("/prompt")),
  { timeout: 30_000 });
  // Let the subagent's session be created before stopping.
  await new Promise((resolve) => setTimeout(resolve, 500));
  await window.waitForSelector(STOP, { timeout: 30_000 });
  await window.click(STOP);
  await window.waitUntil("the run to be stopped", async () =>
    (await invoke(window, "agent_run", { run_id: turn.submission_id })).status === "Stopped",
  { timeout: 60_000 });
  await window.waitUntil("the transcript to say Stopped", () =>
    window.evaluateInFrame(TRANSCRIPT, `document.querySelector(".discussion-work.is-stopped") !== null`).catch(() => false),
  { timeout: 30_000 });
  await transcriptShows(window, "Working on it.");
  const shown = await window.evaluateInFrame(TRANSCRIPT, "document.body.innerText");
  if (shown.includes("subagent's text")) throw new StepFailure("The subagent's text is shown as the answer.");
  const interrupts = requests().filter((request) => request.path.endsWith("/interrupt")).map((request) => request.path);
  const session = requests().find((request) => request.path.endsWith("/prompt")).path.replace("/prompt", "/interrupt");
  if (interrupts.length !== 2 || interrupts[1] !== session) {
    throw new StepFailure(`The fake OpenCode received the interrupts ${JSON.stringify(interrupts)}; expected the subagent's, then ${session}.`);
  }
  const alerts = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${COMPOSER} [role=alert]`)})].map((alert) => alert.textContent.trim())`);
  if (alerts.length > 0) throw new StepFailure(`Stopping raised an error: ${JSON.stringify(alerts)}.`);
  await window.screenshot("01-stopped");
}

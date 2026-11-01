// An OpenCode command asks the person in the discussion, as Codex's approvals do: the fake OpenCode
// (the scripted fake-codex speaking ACP) asks to run a command and holds the turn. The discussion shows
// the approval card (Deny, Allow and the menu next to Allow); Allow lets the command run once. In a
// second discussion "Allow all" from that menu lets the turn go on, the second command of the turn runs
// without a card, and Settings > Providers > OpenCode shows Approvals as Full access.

import { StepFailure } from "../window.mjs";
import {
  ask,
  installFakeOpenCode,
  invoke,
  OPENCODE_CHOICE,
  openCodeChunk,
  openCodeEnd,
  openCodePermission,
} from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";

export const name = "opencode-approval";
export const description =
  "an OpenCode command asks with the approval card in the discussion; Allow runs it once, Allow all (from the menu next to Allow) runs the turn's second command without a card and sets Approvals to Full access in Settings";

const CARD = `${PANEL_THREAD} .agent-approval`;
const COMMAND = "git status";
const MORE = "button[aria-label='More approval options']";

/** The agent's reply to a permission request answered with allow once: `then` runs next. */
const allowedOnce = (id, then) => ({ reply: true, id, when: [{ pointer: "/result/outcome/optionId", equals: "once" }], steps: then });

/** Waits for the card of the held turn `turn`: the command, and its answers enabled; a missing card reports the run's state. */
async function expectCard(window, turn) {
  try {
    await window.waitForSelector(`${CARD} button:enabled`, { timeout: 60_000 });
  } catch (error) {
    const run = await invoke(window, "agent_run", { run_id: turn.submission_id });
    throw new StepFailure(`No approval card in the discussion. The run is ${run.status} (error ${JSON.stringify(run.error)}, question request ${JSON.stringify(run.question_request)}).`);
  }
  await window.waitForText(COMMAND);
}

/** Waits until the discussion has no approval card. */
const cardGoes = (window) =>
  window.waitUntil("the approval card to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)}) === null`), { timeout: 30_000 });

export async function run(app) {
  await addFixtureProject(app);
  await installFakeOpenCode(app, {
    asDefault: true,
    prompt: [openCodeChunk("Checking the status."), openCodePermission("first", COMMAND)],
    rules: [allowedOnce("first", [openCodeChunk("The command ran once."), openCodeEnd])],
  });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // Ask: the card is in the discussion, with Deny, Allow and the menu beside Allow.
  const first = await ask(window, specification.id, "Run one command", OPENCODE_CHOICE);
  await openDiscussionRow(window, "Run one command");
  await expectCard(window, first);
  // The form replaces the run's status line; the transcript's work line says the turn waits.
  await window.waitUntil(
    "the work line to wait for you",
    () => window.evaluateInFrame(TRANSCRIPT, `[...document.querySelectorAll(".discussion-work-label")].some((label) => label.textContent === "Waiting for you")`),
    { timeout: 20_000 },
  );
  const buttons = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${CARD} button`)})].map((button) => button.getAttribute("aria-label") ?? button.textContent)`);
  if (JSON.stringify(buttons) !== JSON.stringify(["Deny", "Allow", "More approval options"])) {
    throw new StepFailure(`The card's buttons are ${JSON.stringify(buttons)}; expected Deny, Allow and More approval options.`);
  }
  await window.clickByName("Allow", { role: "button" });
  await transcriptShows(window, "The command ran once.");
  await cardGoes(window);

  // Allow all: the second command of the turn runs without asking.
  // A core keeps one provider session per discussion, so this one opens another session id.
  const session = "oc-session-2";
  await installFakeOpenCode(app, {
    session,
    prompt: [openCodeChunk("Checking twice.", session), openCodePermission("first", COMMAND, session)],
    rules: [
      allowedOnce("first", [openCodePermission("second", "git log", session)]),
      allowedOnce("second", [openCodeChunk("Both commands ran.", session), openCodeEnd]),
    ],
  });
  const second = await ask(window, specification.id, "Run both commands", OPENCODE_CHOICE);
  await openDiscussionRow(window, "Run both commands");
  await expectCard(window, second);
  // The window starts in the system's appearance: set each one before its screenshots.
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`01-approval-${appearance.toLowerCase()}`);
    await window.click(`${CARD} ${MORE}`);
    await window.waitForSelector(".ps-menu");
    await window.screenshot(`02-approval-menu-${appearance.toLowerCase()}`);
    await window.press("Escape");
    await window.waitUntil("the menu to close", () => window.evaluate("document.querySelector('.ps-menu') === null"));
  }
  await window.setAppearance("Light");
  await window.click(`${CARD} ${MORE}`);
  await window.waitForSelector(".ps-menu");
  await window.clickByName("Allow all", { role: "menuitem" });
  await transcriptShows(window, "Both commands ran.");
  await cardGoes(window);

  // The provider is on Full access now, as Settings shows.
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Providers", { role: "option" });
  await window.waitForSelector(".settings-view .provider-layout [role=option]:nth-child(3)");
  await window.click(".settings-view .provider-layout [role=option]:nth-child(3)");
  const trigger = 'button[aria-label="Approvals"]';
  await window.waitUntil("OpenCode's approvals to read Full access", async () => (await window.evaluate(`document.querySelector(${JSON.stringify(trigger)})?.textContent.trim()`)) === "Full access");
  await window.screenshot("05-settings-full-access");
}

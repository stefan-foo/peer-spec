// An OpenCode command asks the person in the discussion, as Codex's approvals do: the fake OpenCode
// (the scripted fake-codex speaking ACP) asks to run a command and holds the turn. The discussion shows
// the approval card (Deny, Allow and the menu next to Allow); Allow lets the command run once. In a
// second discussion "Allow for this discussion" from that menu lets the turn go on, the second command
// of the turn runs without a card, and the composer's Access chip shows a checked "Commands allowed" row
// (SPEC-035 D3) that turns the allowance off again. The mode itself stays Ask and the specification changes Review first.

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
  "an OpenCode command asks with the approval card in the discussion; Allow runs it once, Allow for this discussion (from the menu next to Allow) runs the turn's second command without a card, and the Access chip lists Commands allowed, which turns it off";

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

  // Allow for this discussion: the second command of the turn runs without asking.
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
  await window.clickByName("Allow for this discussion", { role: "menuitem" });
  await transcriptShows(window, "Both commands ran.");
  await cardGoes(window);

  // The discussion allows commands now, as its Access chip shows; the mode and the specification changes are unchanged.
  const chip = `${PANEL_THREAD} button[aria-label^="Access:"]`;
  await window.waitForSelector(chip);
  await window.waitUntil("the Access chip to name the allowance", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(chip)})?.getAttribute("aria-label")`)) === "Access: Ask · Review first, commands allowed",
  );
  await window.click(chip);
  const menu = '.ps-menu[aria-label="Access"]';
  await window.waitForSelector(menu);
  const rows = await window.evaluate(`[...document.querySelector(${JSON.stringify(menu)}).querySelectorAll("[role^=menuitem]")].map((item) => ({ role: item.getAttribute("role"), label: item.textContent.trim(), checked: item.getAttribute("aria-checked") }))`);
  const expected = [
    { role: "menuitemradio", label: "Ask", checked: "true" },
    { role: "menuitemradio", label: "Auto review", checked: "false" },
    { role: "menuitemradio", label: "Full access", checked: "false" },
    { role: "menuitemradio", label: "Review first", checked: "true" },
    { role: "menuitemradio", label: "Apply directly", checked: "false" },
    { role: "menuitemcheckbox", label: "Commands allowed", checked: "true" },
  ];
  if (JSON.stringify(rows) !== JSON.stringify(expected)) {
    throw new StepFailure(`The Access menu reads ${JSON.stringify(rows)}; expected ${JSON.stringify(expected)}.`);
  }
  await window.screenshot("05-access-menu");
  await window.clickByName("Commands allowed", { role: "menuitemcheckbox" });
  await window.waitUntil("the allowance to turn off", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(chip)})?.getAttribute("aria-label")`)) === "Access: Ask · Review first",
  );
  await window.screenshot("06-access-chip-allowance-off");
}

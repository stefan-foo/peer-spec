// SPEC-020 SCN-392 and the single-app part of SCN-393: one To chip decides where a message goes and
// stays where it was put. In a discussion only you read, To starts on Your agent, with no agent tag and
// no Ask / Edit control; a note (Chat) runs no agent; an instruction to the scripted agent yields a
// change card, a question yields an answer; To never changes by itself.
//
// The scripted provider answers every turn the same way, so "an instruction yields a change and a
// question yields an answer" is shown by installing a provider that edits the specification's copy for
// the first turn and one that does not for the second; the agent's own choice is not tested here. The
// "Switch to Chat" offer after another person's message needs a second person and is not covered here.

import { readFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import {
  expectNoOldControls,
  expectRecipient,
  FIELD,
  sendMessage,
  startDiscussion,
  messageCounts,
  transcriptShows,
  waitForCards,
} from "./conversation-steps.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
  TO_CHIP,
} from "./fixture-project.mjs";

export const name = "composer-recipient";
export const description =
  "a new private discussion sends To Your agent with no agent tag; a note runs no agent; an instruction yields a change card and a question an answer; To stays on Your agent";

const NOTE = "Note to self: timeouts need a decision";
const INSTRUCTION = "Add a rule that retries stop on a hard failure";
const QUESTION = "What about timeouts?";

const placeholder = (window) => window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).placeholder`);

/** Keep the recipient readable in the real narrow panel and the expanded thread. */
async function checkRecipientRoom(window) {
  const check = async (state) => {
    const problem = await window.evaluate(`(() => {
      const chip = document.querySelector(${JSON.stringify(`${PANEL_THREAD} ${TO_CHIP}`)});
      const name = chip.querySelector(".composer-chip-name");
      if (!name.checkVisibility() || name.textContent !== "Your agent" || name.scrollWidth > name.clientWidth + 1) {
        return "Your agent is hidden or shortened";
      }
      const pill = chip.closest(".composer-send-pill").getBoundingClientRect();
      const row = chip.closest(".composer-controls").getBoundingClientRect();
      if (pill.left < row.left - 1 || pill.right > row.right + 1 || Math.abs(pill.height - 28) > 1) {
        return "the send pill overflows its row or lost its 28 px height";
      }
      return null;
    })()`);
    if (problem !== null) throw new StepFailure(`${state}: ${problem}.`);
    await window.screenshot(`recipient-room-${state}`);
  };
  try {
    for (const appearance of ["Light", "Dark"]) {
      await window.setAppearance(appearance);
      for (const width of [1400, 1000]) {
        await window.emulateViewport(width);
        await check(`${appearance.toLowerCase()}-${width}`);
      }
      await window.clickByName("Expand discussion", { role: "button" });
      await window.waitForName("Collapse discussion", { role: "button" });
      await check(`${appearance.toLowerCase()}-expanded`);
      await window.clickByName("Collapse discussion", { role: "button" });
      await window.waitForName("Expand discussion", { role: "button" });
    }
  } finally {
    await window.emulateViewport(null);
  }
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");

  // The agent that adds the rule: it edits the specification's copy and proposes the change.
  await installFakeProvider(app, "Retries stop on a hard failure.\n\nAdded the retry rule.", {
    fileName: "provider-edit",
    workspaceSteps: [{ write: { path: "requirements.md", contents: `${original}\n## Retries\n\nRetries stop on a hard failure.\n` } }],
  });

  // A private discussion starts on Your agent; the chip is the only recipient control.
  await startDiscussion(window);
  await expectRecipient(window, "own_agent");
  await expectNoOldControls(window);
  await checkRecipientRoom(window);
  // The placeholder says what the next message does and the key that matters; there is no hint row.
  const agentPlaceholder = "Message your agent · /ask for an answer only";
  if ((await placeholder(window)) !== agentPlaceholder) {
    throw new StepFailure(`The empty field reads ${JSON.stringify(await placeholder(window))}; expected ${JSON.stringify(agentPlaceholder)}.`);
  }
  const fitsOneLine = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    const probe = document.createElement("span");
    probe.style.cssText = "position:absolute;visibility:hidden;white-space:nowrap;font:" + getComputedStyle(field).font;
    probe.textContent = field.placeholder;
    document.body.append(probe);
    const style = getComputedStyle(field);
    const room = field.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const fits = probe.getBoundingClientRect().width <= room;
    probe.remove();
    return fits;
  })()`);
  if (!fitsOneLine) throw new StepFailure("The placeholder does not fit on one line of the field.");
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer-key-hints`)}) !== null`)) {
    throw new StepFailure("The composer shows a key hint row.");
  }
  await window.screenshot("01-to-your-agent");

  // The To menu, open (a private discussion lists Your agent and the note choice).
  await window.click(`${PANEL_THREAD} ${TO_CHIP}`);
  await window.waitForSelector('[role="menu"][aria-label="Send to"]');
  await window.screenshot("01b-to-menu");
  await window.press("Escape");
  await window.waitUntil("the To menu to close", () => window.evaluate(`document.querySelector('[role="menu"][aria-label="Send to"]') === null`));
  await expectRecipient(window, "own_agent");

  // Alt+1 switches to a note (Chat); the note is posted and runs no agent.
  await window.press("1", { alt: true });
  await expectRecipient(window, "chat");
  if ((await placeholder(window)) !== "Write a note · /agent to ask your agent") {
    throw new StepFailure(`The empty field reads ${JSON.stringify(await placeholder(window))} for a note; expected the note placeholder.`);
  }
  await sendMessage(window, NOTE);
  await transcriptShows(window, NOTE);
  await window.screenshot("02-note-posted");

  // Choosing Your agent once is enough: the instruction becomes a change card.
  await setRecipient(window, PANEL_THREAD, "own_agent");
  await sendMessage(window, INSTRUCTION);
  await waitForCards(window, 1, (cards) => cards[0].files === 1, "the change card for the instruction");
  await transcriptShows(window, "Added the retry rule.");
  await expectRecipient(window, "own_agent");
  await window.screenshot("03-instruction-yields-a-change");

  // The next message needs no tag and no new choice; this agent only answers.
  await installFakeProvider(app, "Timeouts are retried like other failures.", { fileName: "provider-answer" });
  await sendMessage(window, QUESTION);
  await transcriptShows(window, "Timeouts are retried like other failures.");
  await expectRecipient(window, "own_agent");
  const cards = await waitForCards(window, 1, () => true, "the change card to remain the only one");
  if (cards.length !== 1) throw new StepFailure(`The question produced a change card: ${JSON.stringify(cards)}.`);
  await window.screenshot("04-question-yields-an-answer");

  // Three messages of yours and two agent answers (instruction, question): the note ran nothing.
  const counts = await messageCounts(window, specification.id);
  if (counts.human !== 3 || counts.agent !== 2) {
    throw new StepFailure(`The discussion holds ${JSON.stringify(counts)}; expected 3 of yours and 2 agent answers (the note must run no agent).`);
  }
}

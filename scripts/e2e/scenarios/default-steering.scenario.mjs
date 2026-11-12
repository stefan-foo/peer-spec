// Real composer shortcuts during a held turn; the placeholder never becomes draft text.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { FIELD, TRANSCRIPT, fixtureSpecification, openDiscussionRow, runStatus } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "default-steering";
export const description = "Enter and Send steer. Ctrl+Enter and Ctrl+Send queue. Shortcuts appear only in the empty field's placeholder. Steering separates earlier work from later commentary and commands through completion.";

const COMPOSER = `${PANEL_THREAD} .composer`;
const SEND = `${COMPOSER} button[aria-label="Send"]`;
const HINT = `${COMPOSER} .composer-steering-hint`;
const QUEUED = "Save this for the next turn";
const STEERED = "Adjust the current work";
const LATER_COMMENTARY = "I’ll adjust the work as requested.";
const LATER_COMMAND = "fixture command after steering";

async function typeDraft(window, text) {
  await window.click(FIELD);
  await window.type(text);
  await window.waitUntil("Send enabled", () => window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled === false`));
}

async function screenshotComposer(window, state) {
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    for (const [width, height] of [[1200, 800], [900, 600]]) {
      await window.emulateViewport(width, height);
      const fits = await window.evaluate(`(() => {
        const field = document.querySelector(${JSON.stringify(FIELD)}).getBoundingClientRect();
        const box = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-box`)}).getBoundingClientRect();
        return field.left >= box.left && field.right <= box.right && field.top >= box.top && field.bottom <= box.bottom;
      })()`);
      if (!fits) throw new StepFailure(`The ${state} field overflows the composer at ${String(width)} px.`);
      await window.screenshot(`01-${state}-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(1200, 800);
}

async function assertWorkBeforeSteer(window, text) {
  await window.waitUntil("existing agent work before the delivered steer", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector('.discussion-work');
    const steer = [...document.querySelectorAll('article.is-own:not(.is-agent)')].find(row => row.textContent.includes(${JSON.stringify(text)}));
    return work !== null && steer !== undefined && Boolean(work.compareDocumentPosition(steer) & Node.DOCUMENT_POSITION_FOLLOWING);
  })()`), { timeout: 30_000 });
}

async function assertSteeringOrder(window, completed) {
  await window.waitUntil("work on both sides of the delivered steer", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const rows = [...document.querySelectorAll('.discussion-transcript > article')];
    const index = (text) => rows.findIndex(row => row.textContent.includes(text));
    const before = index('fixture reported command');
    const steer = index(${JSON.stringify(STEERED)});
    const after = index(${JSON.stringify(LATER_COMMENTARY)});
    if (before < 0 || !(before < steer && steer < after)) return false;
    const group = rows[before].querySelector('details.work-group-details');
    return group?.open === true && rows[after].textContent.includes(${JSON.stringify(LATER_COMMAND)}) &&
      (${completed} ? rows[after].textContent.includes('Finished the adjusted work.') : rows[after].querySelector('.is-running') !== null);
  })()`), { timeout: 30_000 });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const release = join(app.runDirectory, "release");
  const continueAfterSteer = join(app.runDirectory, "continue-after-steer");
  const finish = join(app.runDirectory, "finish");
  const completedItem = (item) => ({ emit: { method: "item/completed", params: {
    threadId: "${/params/threadId}", turnId: "fixture-turn", item,
  } } });
  await installFakeProvider(app, "Finished the adjusted work.", {
    workSteps: true, releaseFile: release,
    workspaceSteps: [
      { read: "frame" }, { respond: { turnId: "fixture-turn" } }, { wait_file: continueAfterSteer },
      completedItem({ id: "post-steer-comment", type: "agentMessage", phase: "commentary", text: LATER_COMMENTARY }),
      completedItem({ id: "post-steer-command", type: "commandExecution", command: LATER_COMMAND, exitCode: 0 }),
      { wait_file: finish },
    ],
    answers: [{ contains: QUEUED, finalText: "Finished the queued work." }],
  });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, "Start work for steering");
  await openDiscussionRow(window, "Start work for steering");
  await window.waitUntil("the provider ready", async () => (await invoke(window, "run_work_steps", { run_id: turn.submission_id })).length > 0, { timeout: 30_000 });

  await window.waitUntil("steering shortcuts in the placeholder", () => window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    return field?.placeholder.includes("Enter to steer") && field.placeholder.includes("Ctrl+Enter to queue");
  })()`));
  await window.click(FIELD);
  await window.press("Tab");
  const empty = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    return { value: field.value, placeholderShown: field.matches(':placeholder-shown'), card: document.querySelector(${JSON.stringify(HINT)}) !== null };
  })()`);
  if (empty.value !== "" || !empty.placeholderShown || empty.card) {
    throw new StepFailure(`The empty composer lost its placeholder or Tab inserted text: ${JSON.stringify(empty)}`);
  }
  await screenshotComposer(window, "empty");
  await typeDraft(window, QUEUED);
  await window.press("Tab");
  const draft = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    return { value: field.value, placeholderShown: field.matches(':placeholder-shown'), card: document.querySelector(${JSON.stringify(HINT)}) !== null };
  })()`);
  if (draft.value !== QUEUED || draft.placeholderShown || draft.card) {
    throw new StepFailure(`The typed composer still shows shortcut help or changed the draft: ${JSON.stringify(draft)}`);
  }
  await screenshotComposer(window, "typed");
  await window.click(FIELD);
  await window.press("Enter", { ctrl: true });
  await window.waitUntil("Ctrl+Enter queued the message", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes(${JSON.stringify(QUEUED)}) === true`));
  const before = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
  if (before.messages.some(message => message.body === QUEUED)) throw new StepFailure("Ctrl+Enter steered instead of queuing.");

  await window.waitUntil("the initial work disclosure to open", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const group = document.querySelector('details.work-group-details');
    if (group === null) return false;
    group.open = true;
    return group.open;
  })()`));
  await typeDraft(window, STEERED);
  await window.press("Enter");
  await window.waitUntil("Enter submitted steering", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sending') || document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sent, waiting')`));
  writeFileSync(release, "release");
  await window.waitUntil("the steer posted", async () => (await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 })).messages.some(message => message.body === STEERED), { timeout: 60_000 });
  writeFileSync(continueAfterSteer, "continue");
  await assertSteeringOrder(window, false);
  await window.screenshot("03-live-steering-order");
  writeFileSync(finish, "finish");
  await window.waitUntil("the original turn completed", async () => (await runStatus(window, turn.submission_id)) === "Completed", { timeout: 60_000 });
  await assertSteeringOrder(window, true);
  await window.screenshot("04-completed-steering-order");
  await window.waitUntil("queued work completed", () => window.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Stop"]`)}) === null && document.querySelector('ul[aria-label="Follow-ups"]') === null`), { timeout: 60_000 });

  // A second held turn exercises pointer parity, including a real Ctrl-modified mouse click.
  const pointerRelease = join(app.runDirectory, "pointer-release");
  await installFakeProvider(app, "Finished pointer steering.", {
    workSteps: true, releaseFile: pointerRelease, fileName: "pointer-provider",
    workspaceSteps: [{ read: "frame" }, { respond: { turnId: "fixture-turn" } }],
    answers: [{ contains: "Queued by modified Send", finalText: "Finished the pointer queue." }],
  });
  const pointerTurn = await ask(window, specification.id, "Start work for pointer steering");
  await openDiscussionRow(window, "Start work for pointer steering");
  await window.waitUntil("the pointer provider ready", async () => (await invoke(window, "run_work_steps", { run_id: pointerTurn.submission_id })).length > 0, { timeout: 30_000 });
  await typeDraft(window, "Queued by modified Send");
  const point = await window.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(SEND)}).getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  for (const type of ["mousePressed", "mouseReleased"]) await window.send("Input.dispatchMouseEvent", { type, ...point, button: "left", clickCount: 1, modifiers: 2 });
  await window.waitUntil("Ctrl+Send queued", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Queued by modified Send') === true`));
  await typeDraft(window, "Steered by Send");
  await window.click(SEND);
  await window.waitUntil("Send submitted steering", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sending') || document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sent, waiting')`));
  writeFileSync(pointerRelease, "release");
  await window.waitUntil("pointer steer posted", async () => (await invoke(window, "message_page", { conversation_id: pointerTurn.conversation_id, after: 0 })).messages.some(message => message.body === "Steered by Send"), { timeout: 60_000 });
  await assertWorkBeforeSteer(window, "Steered by Send");
  await window.waitUntil("pointer queued work completed", () => window.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} button[aria-label="Stop"]`)}) === null && document.querySelector('ul[aria-label="Follow-ups"]') === null`), { timeout: 60_000 });
}

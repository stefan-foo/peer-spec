// Real composer shortcuts during a held turn; the hint stays outside editable/submitted text.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { FIELD, TRANSCRIPT, fixtureSpecification, openDiscussionRow, runStatus } from "./conversation-steps.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "default-steering";
export const description = "Enter and Send steer; Ctrl+Enter and Ctrl+Send queue; the shortcut card is not draft text or a Tab completion, and delivered steering stays after existing work through completion";

const COMPOSER = `${PANEL_THREAD} .composer`;
const SEND = `${COMPOSER} button[aria-label="Send"]`;
const HINT = `${COMPOSER} .composer-steering-hint`;
const QUEUED = "Save this for the next turn";
const STEERED = "Adjust the current work";

async function typeDraft(window, text) {
  await window.click(FIELD);
  await window.type(text);
  await window.waitUntil("Send enabled", () => window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled === false`));
}

async function assertWorkBeforeSteer(window, text) {
  await window.waitUntil("existing agent work before the delivered steer", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const work = document.querySelector('.discussion-work');
    const steer = [...document.querySelectorAll('article.is-own:not(.is-agent)')].find(row => row.textContent.includes(${JSON.stringify(text)}));
    return work !== null && steer !== undefined && Boolean(work.compareDocumentPosition(steer) & Node.DOCUMENT_POSITION_FOLLOWING);
  })()`), { timeout: 30_000 });
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const release = join(app.runDirectory, "release");
  const finish = join(app.runDirectory, "finish");
  await installFakeProvider(app, "Finished the adjusted work.", {
    workSteps: true, releaseFile: release,
    workspaceSteps: [{ read: "frame" }, { respond: { turnId: "fixture-turn" } }, { wait_file: finish }],
    answers: [{ contains: QUEUED, finalText: "Finished the queued work." }],
  });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  const turn = await ask(window, specification.id, "Start work for steering");
  await openDiscussionRow(window, "Start work for steering");
  await window.waitUntil("the provider ready", async () => (await invoke(window, "run_work_steps", { run_id: turn.submission_id })).length > 0, { timeout: 30_000 });

  await window.click(FIELD);
  await window.press("Tab");
  const empty = await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value`);
  if (empty !== "") throw new StepFailure(`Tab inserted text during work: ${JSON.stringify(empty)}`);
  await typeDraft(window, QUEUED);
  await window.waitForSelector(HINT);
  await window.press("Tab");
  const draft = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    const hint = document.querySelector(${JSON.stringify(HINT)});
    return { value: field.value, hint: hint.textContent, described: field.getAttribute('aria-describedby') === hint.id, editable: hint.matches('textarea, input, [contenteditable=true]') };
  })()`);
  if (draft.value !== QUEUED || !draft.hint.includes("Enter to steer") || !draft.hint.includes("Ctrl+Enter to queue") || !draft.described || draft.editable) {
    throw new StepFailure(`Shortcut hint or draft incorrect: ${JSON.stringify(draft)}`);
  }
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`01-hint-${appearance.toLowerCase()}`);
  }
  await window.emulateViewport(900, 600);
  const fits = await window.evaluate(`(() => {
    const hint = document.querySelector(${JSON.stringify(HINT)}).getBoundingClientRect();
    const box = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-box`)}).getBoundingClientRect();
    return hint.left >= box.left && hint.right <= box.right && hint.bottom <= box.bottom;
  })()`);
  if (!fits) throw new StepFailure("The hint overflows the composer at minimum window size.");
  await window.screenshot("02-hint-minimum");
  await window.emulateViewport(1200, 800);
  await window.click(FIELD);
  await window.press("Enter", { ctrl: true });
  await window.waitUntil("Ctrl+Enter queued the message", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes(${JSON.stringify(QUEUED)}) === true`));
  const before = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
  if (before.messages.some(message => message.body === QUEUED)) throw new StepFailure("Ctrl+Enter steered instead of queuing.");

  await typeDraft(window, STEERED);
  await window.press("Enter");
  await window.waitUntil("Enter submitted steering", () => window.evaluate(`document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sending') || document.querySelector('ul[aria-label="Follow-ups"]')?.textContent.includes('Sent, waiting')`));
  writeFileSync(release, "release");
  await window.waitUntil("the steer posted", async () => (await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 })).messages.some(message => message.body === STEERED), { timeout: 60_000 });
  await assertWorkBeforeSteer(window, STEERED);
  await window.screenshot("03-live-steering-order");
  writeFileSync(finish, "finish");
  await window.waitUntil("the original turn completed", async () => (await runStatus(window, turn.submission_id)) === "Completed", { timeout: 60_000 });
  await assertWorkBeforeSteer(window, STEERED);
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

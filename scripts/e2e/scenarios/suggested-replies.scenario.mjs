// SPEC-026 D15 (SCN-431) on the real window: a fake-Codex answer ends with the hidden trailer
// offering "Yes, make this change". The transcript shows the reply as a button under the answer
// and none of the trailer's text; a click sends the text to the agent as the person's message, a
// new turn starts, and only the newest answer carries the button. Light, dark and 420 px
// screenshots. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";
import { TRANSCRIPT, fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";

export const name = "suggested-replies";
export const description =
  "an answer's hidden trailer becomes a suggested reply button under the answer (no trailer text shown); a click sends it as the person's message, starts a new turn and leaves the button on the newest answer only; light, dark and 420 px";

const QUESTION = "Should the retry rules change?";
const REPLY = "Yes, make this change";
const ANSWER = `The timeout rule is too long for the last attempt. Shall I tighten it?\n\n<!-- peer-spec\nreply: ${REPLY}\n-->`;
const BUTTON = "button.discussion-suggested-reply";

/** The discussion's messages as the core holds them: author kind and body, in order. */
async function messages(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const { messages: held } = await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 });
  return held.map((message) => ({ human: message.author === "LocalHuman", body: message.body, replies: message.suggested_replies }));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, ANSWER);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);

  await window.waitUntil("the suggested reply button", async () => window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll(${JSON.stringify(BUTTON)}).length === 1`).catch(() => false), { timeout: 60_000 });
  const shown = await window.evaluateInFrame(TRANSCRIPT, `(() => {
    const button = document.querySelector(${JSON.stringify(BUTTON)});
    return { text: button.textContent, disabled: button.disabled, cursor: getComputedStyle(button).cursor,
      transcript: document.body.innerText, inBubble: button.closest(".discussion-bubble") !== null };
  })()`);
  if (shown.text !== REPLY || shown.disabled || shown.cursor !== "default" || !shown.inBubble) {
    throw new StepFailure(`The suggested reply reads ${JSON.stringify(shown)}.`);
  }
  if (!shown.transcript.includes("Shall I tighten it?") || /peer-spec|reply:|<!--/.test(shown.transcript)) {
    throw new StepFailure(`The answer shows the trailer or lost its text: ${JSON.stringify(shown.transcript)}.`);
  }
  const held = await messages(window, specification.id);
  if (held.length !== 2 || held[1].human || held[1].replies.join("|") !== REPLY || held[1].body.includes("peer-spec")) {
    throw new StepFailure(`The core holds ${JSON.stringify(held)}; expected the question and one answer with the reply and no trailer.`);
  }
  await window.setAppearance("Light");
  await window.screenshot("01-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-dark");
  await window.setAppearance("Light");
  await window.emulateViewport(420);
  const narrow = await window.evaluateInFrame(TRANSCRIPT, `(() => {
    const rect = document.querySelector(${JSON.stringify(BUTTON)}).getBoundingClientRect();
    return { right: rect.right, width: window.innerWidth, height: rect.height };
  })()`);
  if (narrow.right > narrow.width) throw new StepFailure(`The button leaves the frame at 420 px: ${JSON.stringify(narrow)}.`);
  await window.screenshot("03-narrow");
  await window.emulateViewport(1200);

  // The click sends the text as the person's message and the agent answers it.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelector(${JSON.stringify(BUTTON)}).click()`);
  const after = await window.waitUntil("the reply and the second answer", async () => {
    const now = await messages(window, specification.id);
    return now.length === 4 ? now : null;
  }, { timeout: 30_000 }).catch(async (error) => {
    await window.screenshot("99-no-reply");
    console.log(JSON.stringify(await messages(window, specification.id)), await window.evaluate("document.querySelector('#shell-panel').innerText"));
    throw error;
  });
  if (!after[2].human || after[2].body !== REPLY || after[3].human) {
    throw new StepFailure(`The conversation reads ${JSON.stringify(after)}; expected the reply from the person and a new answer.`);
  }
  await window.waitUntil("the button on the newest answer only", async () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const buttons = document.querySelectorAll(${JSON.stringify(BUTTON)});
    const articles = document.querySelectorAll("article.discussion-message[id^=message-]");
    return buttons.length === 1 && buttons[0].closest("article") === articles[articles.length - 1];
  })()`).catch(() => false), { timeout: 30_000 });
  await window.screenshot("04-after-click");
}

// SPEC-034 D10 on the real window: a fake-Codex answer holds an options block of three cards, one with
// a preview. The transcript shows the cards (no block source), the preview in a frame with `sandbox=""`,
// and "Something else…"; choosing a card posts "Option 2 — Outline" as the person's message, and the
// cards of that answer then show the choice and take no more input. "Something else…" on the next
// answer focuses the composer. Light, dark and 420 px screenshots. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";
import { FIELD, TRANSCRIPT, fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";

export const name = "options";
export const description =
  "an answer's options block shows as cards with a sandboxed preview; choosing one posts it as the person's message and marks it; Something else… focuses the composer; light, dark and 420 px";

const QUESTION = "Give me three send button styles";
const BLOCK = {
  question: "Which send button?",
  options: [
    { title: "Solid", description: "Filled with the accent colour.", preview: "<style>b{padding:4px 12px;border-radius:99px;background:#0b62d6;color:#fff}</style><b>Send</b>" },
    { title: "Outline", description: "Accent border, no fill." },
    { title: "Text", description: "Just the word." },
  ],
};
const ANSWER = `Here are three styles.\n\n\`\`\`peer-spec-options\n${JSON.stringify(BLOCK)}\n\`\`\``;
const CARDS = "article.discussion-message.is-agent div.peer-options";

/** The discussion's messages as the core holds them: author kind and body, in order. */
async function messages(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const { messages: held } = await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 });
  return held.map((message) => ({ human: message.author === "LocalHuman", body: message.body }));
}

/** What the transcript shows of each options block, in order. */
const blocks = (window) => window.evaluateInFrame(TRANSCRIPT, `Array.from(document.querySelectorAll(${JSON.stringify(CARDS)})).map((block) => ({
  open: block.classList.contains("is-open"),
  answered: block.classList.contains("is-answered"),
  cards: Array.from(block.querySelectorAll("div.peer-option")).map((card) => ({
    title: card.querySelector(".peer-option-title")?.textContent,
    chosen: card.classList.contains("is-chosen"),
    role: card.getAttribute("role"),
    frames: Array.from(card.querySelectorAll("iframe")).map((frame) => frame.getAttribute("sandbox")),
  })),
  other: block.querySelector(".peer-options-other") !== null,
  source: block.closest("article").innerText.includes("peer-spec-options"),
}))`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, ANSWER);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);

  const shown = await window.waitUntil("the option cards", async () => {
    const found = await blocks(window).catch(() => []);
    return found.length === 1 && found[0].open ? found : null;
  }, { timeout: 60_000 });
  const [first] = shown;
  if (first.source || !first.other || first.cards.map((card) => card.title).join("|") !== "Solid|Outline|Text"
    || first.cards.some((card) => card.role !== "button")
    || first.cards[0].frames.length !== 1 || first.cards[0].frames[0] !== "" || first.cards[1].frames.length !== 0) {
    throw new StepFailure(`The options are not shown as three cards with one sandboxed preview: ${JSON.stringify(shown)}.`);
  }
  await window.setAppearance("Light");
  await window.screenshot("01-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-dark");
  await window.setAppearance("Light");
  await window.emulateViewport(420);
  await window.screenshot("03-narrow");
  await window.emulateViewport(1200);

  // Choosing the second card sends it at once as the person's message.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll(${JSON.stringify(`${CARDS} div.peer-option`)})[1].click()`);
  const after = await window.waitUntil("the choice and the next answer", async () => {
    const now = await messages(window, specification.id);
    return now.length === 4 ? now : null;
  }, { timeout: 30_000 });
  if (!after[2].human || after[2].body !== "Option 2 — Outline" || after[3].human) {
    throw new StepFailure(`The conversation reads ${JSON.stringify(after)}; expected the choice from the person and a new answer.`);
  }
  const marked = await window.waitUntil("the answered cards", async () => {
    const found = await blocks(window);
    return found.length === 2 && found[0].answered ? found : null;
  }, { timeout: 30_000 });
  if (marked[0].open || marked[0].other || marked[0].cards.map((card) => card.chosen).join() !== "false,true,false"
    || marked[0].cards.some((card) => card.role !== null) || !marked[1].open) {
    throw new StepFailure(`The first answer's cards do not show the choice read-only, or the new answer's are closed: ${JSON.stringify(marked)}.`);
  }
  await window.screenshot("04-chosen");

  // "Something else…" on the latest answer hands the focus to the composer and sends nothing.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll(${JSON.stringify(`${CARDS} .peer-options-other`)})[0].click()`);
  await window.waitUntil("the focused composer", () => window.evaluate(`document.activeElement === document.querySelector(${JSON.stringify(FIELD)})`));
  if ((await messages(window, specification.id)).length !== 4) throw new StepFailure("Something else… sent a message.");
  await window.screenshot("05-something-else");
}

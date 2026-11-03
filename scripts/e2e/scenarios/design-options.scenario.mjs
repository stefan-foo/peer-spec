// SPEC-035 T13 on the real window: a design request "Redesign this button" on the selection fixture's Pay button goes
// to a fake Codex whose answer holds an options block of three cards, two with an HTML preview. In the design
// discussion the block carries the design's context: each preview frame (`sandbox=""`) holds the design's own
// stylesheet and the fragment at the button's width, and is scaled to fit its card. Arrow keys move between the
// cards; Enter on the second sends "Option 2 — Outline" with its HTML in a fenced block as the person's message.
// Light, dark and 420 px screenshots. Needs fake-codex.exe.

import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { TRANSCRIPT } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, addFixtureProject, pinDiscussionsPanel, sendButton, setRecipient, showDiscussionsPanel } from "./fixture-project.mjs";
import { DIALOG, DIALOG_FIELD, SELECT, dialogState, enterDesignMode, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-options";
export const description =
  "options in a design discussion: previews show in the design's styles at the place's size, arrows move between cards and Enter sends the chosen option with its HTML; light, dark and 420 px";

const REQUEST = "Redesign this button";
const PILL = '<button id="pay" type="button" style="border-radius:99px">Pay</button>';
const OUTLINE = '<button id="pay" type="button" style="background:none;border:1px solid currentColor">Pay</button>';
const BLOCK = {
  question: "Which Pay button?",
  options: [
    { title: "Pill", description: "Fully rounded.", preview: PILL },
    { title: "Outline", description: "Border only.", preview: OUTLINE },
    { title: "Text", description: "Just the word." },
  ],
};
const ANSWER = `Three directions for the button.\n\n\`\`\`peer-spec-options\n${JSON.stringify(BLOCK)}\n\`\`\``;
const CARDS = "article.discussion-message.is-agent div.peer-options";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

/** The design discussion's messages as the core holds them: author kind and body, in order. */
async function messages(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const { messages: held } = await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 });
  return held.map((message) => ({ human: message.author === "LocalHuman", body: message.body }));
}

/** What the transcript shows of the first options block: its classes, cards, preview frames and the focused card. */
const shownBlock = (window) => window.evaluateInFrame(TRANSCRIPT, `(() => {
  const block = document.querySelector(${JSON.stringify(CARDS)});
  if (!block) return null;
  const cards = Array.from(block.querySelectorAll("div.peer-option"));
  return {
    open: block.classList.contains("is-open"),
    designed: block.classList.contains("is-designed"),
    answered: block.classList.contains("is-answered"),
    focused: cards.indexOf(document.activeElement),
    cards: cards.map((card) => {
      const stage = card.querySelector(".peer-option-stage");
      const frame = card.querySelector("iframe.peer-option-preview");
      const box = card.getBoundingClientRect();
      return {
        title: card.querySelector(".peer-option-title")?.textContent,
        chosen: card.classList.contains("is-chosen"),
        sandbox: frame?.getAttribute("sandbox") ?? null,
        styled: frame ? frame.srcdoc.includes("button { padding: 8px 16px; }") : false,
        fragment: frame ? frame.srcdoc.includes('style="border-radius:99px"') || frame.srcdoc.includes("border:1px solid currentColor") : false,
        scripts: frame ? frame.srcdoc.includes("Made by script") : false,
        frameWidth: frame ? parseFloat(frame.style.width) : null,
        stageHeight: stage ? stage.getBoundingClientRect().height : null,
        overflows: stage ? stage.getBoundingClientRect().right > box.right + 0.5 : false,
      };
    }),
  };
})()`);

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  await installFakeProvider(app, ANSWER);
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(FIXTURE_SPECIFICATION));
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // The request on the Pay button goes to the agent, whose answer offers three directions.
  await pickElement(window, "#pay", "the dialog on #pay", async () => (await dialogState(window))?.quote.includes("Button “Pay”") ?? false);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
  await setRecipient(window, DIALOG, "own_agent");
  await window.type(REQUEST);
  await window.waitUntil("the field to hold the request", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(REQUEST)})`));
  await window.waitUntil("Send to be enabled", async () => (await sendButton(window, DIALOG))?.disabled === false);
  await window.press("Enter");

  const shown = await window.waitUntil("the option cards in the design's context", async () => {
    const block = await shownBlock(window).catch(() => null);
    return block?.open && block.designed ? block : null;
  }, { timeout: 60_000 });
  check(shown.cards.map((card) => card.title).join("|") === "Pill|Outline|Text", `The cards read ${JSON.stringify(shown.cards)}.`);
  const [pill, outline, text] = shown.cards;
  for (const card of [pill, outline]) {
    check(card.sandbox === "" && card.styled && card.fragment && !card.scripts,
      `A preview is not the fragment in a sandboxed frame with the design's styles and none of its scripts: ${JSON.stringify(card)}.`);
    // The frame keeps the button's natural width plus the 16 px margin on each side.
    check(card.frameWidth !== null && card.frameWidth > 32 && card.frameWidth < 400, `A preview frame is ${String(card.frameWidth)} px wide.`);
    check(card.stageHeight !== null && card.stageHeight > 32 && !card.overflows, `A preview does not fit its card: ${JSON.stringify(card)}.`);
  }
  check(text.sandbox === null, "The card without a preview shows a frame.");
  await window.setAppearance("Light");
  await window.screenshot("01-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-dark");
  await window.setAppearance("Light");
  await window.emulateViewport(420);
  await window.screenshot("03-narrow");
  const narrow = await shownBlock(window);
  check(narrow.cards.every((card) => !card.overflows), `A preview overflows its card at 420 px: ${JSON.stringify(narrow.cards)}.`);
  await window.emulateViewport(1200);

  // Arrow keys move between the cards; Enter chooses the focused one.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelector(${JSON.stringify(`${CARDS} div.peer-option`)}).focus()`);
  await window.press("ArrowRight");
  await window.waitUntil("the second card to have the focus", async () => (await shownBlock(window)).focused === 1, { timeout: 5_000 });
  await window.press("End");
  await window.waitUntil("the last card to have the focus", async () => (await shownBlock(window)).focused === 2, { timeout: 5_000 });
  await window.press("ArrowLeft");
  await window.waitUntil("the second card again", async () => (await shownBlock(window)).focused === 1, { timeout: 5_000 });
  await window.press("Enter");

  const after = await window.waitUntil("the choice and the next answer", async () => {
    const now = await messages(window, specification.id);
    return now.length === 4 ? now : null;
  }, { timeout: 30_000 });
  const expected = `Option 2 — Outline\n\n\`\`\`html\n${OUTLINE}\n\`\`\``;
  check(after[2].human && after[2].body === expected && !after[3].human,
    `The conversation reads ${JSON.stringify(after)}; expected the chosen option with its HTML from the person and a new answer.`);
  const marked = await window.waitUntil("the answered cards", async () => {
    const block = await shownBlock(window);
    return block?.answered ? block : null;
  }, { timeout: 30_000 });
  check(marked.cards.map((card) => card.chosen).join() === "false,true,false", `The chosen card is not marked: ${JSON.stringify(marked.cards)}.`);
  await window.screenshot("04-chosen");
}

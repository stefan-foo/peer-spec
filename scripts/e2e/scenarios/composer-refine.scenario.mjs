// Refine prompt is a quiet button in its own slot at the end of the composer's input, beside the text so it
// never covers the text or its scroll bar: absent while the input is empty, hidden while the text is written
// but the input is neither hovered nor focused, visible on hover, and clear of the control row (it takes no
// room there). A three-line draft does not scroll. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "composer-refine";
export const description =
  "the composer's Refine prompt button sits beside the input's text, not over it, only while the input has text and is hovered or focused, and is not in the control row; a short draft does not scroll";

const COMPOSER = `${PANEL_THREAD} .composer`;
const INPUT = `${COMPOSER} .composer-input`;
const REFINE = `${COMPOSER} .composer-refine`;

/** The refine button's presence, opacity and its box against the input's and the control row's. */
const refine = (window) =>
  window.evaluate(`(() => {
    const wrapper = document.querySelector(${JSON.stringify(REFINE)});
    if (wrapper === null) return null;
    const button = wrapper.querySelector('button');
    if (button === null) return null;
    const box = button.getBoundingClientRect();
    const input = document.querySelector(${JSON.stringify(INPUT)});
    const field = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-field`)}).getBoundingClientRect();
    const frame = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-box`)}).getBoundingClientRect();
    const controls = document.querySelector(${JSON.stringify(`${COMPOSER} .composer-controls`)});
    return {
      opacity: Number(getComputedStyle(wrapper).opacity),
      label: button.getAttribute('aria-label'),
      besideText: box.left >= field.right && box.right <= frame.right && box.bottom <= field.bottom,
      scrolls: getComputedStyle(input).overflowY !== 'hidden' || input.scrollHeight > input.clientHeight + 1,
      inControls: controls.contains(wrapper),
    };
  })()`);

export async function run(app) {
  await addFixtureProject(app);
  await installFakeProvider(app, "Codex answer.");
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, "Which refine button?");
  await openDiscussionRow(window, "Which refine button?");
  await transcriptShows(window, "Codex answer.");
  await window.waitForSelector(INPUT, { timeout: 30_000 });

  if ((await refine(window)) !== null) throw new StepFailure("The Refine prompt button is present while the input is empty.");

  await window.click(INPUT);
  await window.type("Make this clearer");
  await window.waitForSelector(REFINE);
  // The button fades in; read it once the fade ended, as the hover checks below do.
  let focused = null;
  try {
    await window.waitUntil("the Refine prompt button to show", async () => (focused = await refine(window))?.opacity === 1, { timeout: 3000 });
  } catch {
    // Reported below with the button's state.
  }
  if (focused === null || focused.opacity !== 1 || focused.label !== "Refine prompt" || !focused.besideText || focused.inControls || focused.scrolls) {
    throw new StepFailure(`The focused input shows the Refine prompt button as ${JSON.stringify(focused)}; expected it visible beside the text, outside the control row, with the short draft not scrolling.`);
  }
  await window.screenshot("01-focused");

  // Neither focused nor hovered: the button is hidden but still in the DOM.
  await window.click(`${PANEL_THREAD} .composer-controls`);
  await window.hoverAt(5, 5);
  await window.waitUntil("the Refine prompt button to hide", async () => (await refine(window))?.opacity === 0);

  const rect = await window.evaluate(`(() => { const r = document.querySelector(${JSON.stringify(INPUT)}).getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
  await window.hoverAt(rect.x, rect.y);
  await window.waitUntil("the Refine prompt button to show on hover", async () => (await refine(window))?.opacity === 1);
  await window.screenshot("02-hovered");
}

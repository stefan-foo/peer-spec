// SPEC-024 T5.2 (REQ-186, SCN-483): the change card of a design proposal shows Rendered first: before and
// after side by side at the design's declared size (393 × 852) with the changed elements outlined (the
// button after, the button before), and Source shows the diff. Reject leaves the file unchanged. A second
// proposal is reviewed in the full review: Rendered scrolls both sides together; in Changes one block is
// accepted on its own, then the rest, and Revert restores the file. Screenshots at 1400 and 900 px, light
// and dark. The rendered card of a new design from Design a screen… (SCN-484) is checked in design-create.
// Needs the fake-codex binary.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit } from "./agent-edit.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "design-review";
export const description =
  "a design proposal's change card renders before and after side by side with outlines and a size; Source shows the diff; Reject, then a new proposal reviewed rendered (scroll sync) and accepted block by block, then Revert";

const FIXTURES = join(dirname(fileURLToPath(import.meta.url)), "..", "fixtures", "design-review");
const ORIGINAL = readFileSync(join(FIXTURES, "review.html"), "utf8");
const AFTER = readFileSync(join(FIXTURES, "review-after.html"), "utf8");
const DESIGN = "designs/review.html";
const CARD = `${PANEL_THREAD} .proposal-card`;
const DIALOG = "dialog[open]";
const frameIn = (scope, side) => `${scope} iframe.rendered-review-frame[data-side="${side}"]`;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const theme = (window) => window.evaluate(`document.documentElement.dataset.theme ?? "dark"`);

/** A screenshot named for the current appearance. */
async function shot(window, label) {
  await window.screenshot(`${label}-${await theme(window)}`);
}

/** What the rendered display in `scope` shows: its panes, frames, outlines and size label. */
const rendered = (window, scope) =>
  window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(`${scope} .rendered-review`)});
    if (root === null) return null;
    const box = (side) => root.querySelector('.rendered-review-frame-box[data-side="' + side + '"]')?.getBoundingClientRect() ?? null;
    const size = root.parentElement?.querySelector('.design-bar-text-button')
      ?? document.querySelector(${JSON.stringify(`${scope} .proposal-review-selectors .design-bar-text-button`)});
    const before = box("before");
    const after = box("after");
    return {
      labels: [...root.querySelectorAll(".rendered-review-label")].map((label) => label.textContent),
      before: before && { width: before.width, height: before.height, top: before.top },
      after: after && { width: after.width, height: after.height, top: after.top },
      frames: root.querySelectorAll("iframe.rendered-review-frame").length,
      added: [...root.querySelectorAll('.rendered-review-frame-box[data-side="after"] .design-mark[data-kind="added"]')].map((mark) => mark.getBoundingClientRect().width),
      removed: [...root.querySelectorAll('.rendered-review-frame-box[data-side="before"] .design-mark[data-kind="removed"]')].map((mark) => mark.getBoundingClientRect().width),
      size: size?.getAttribute("aria-label") ?? null,
      failure: root.querySelector(".rendered-review-failure")?.textContent ?? null,
    };
  })()`);

/** Waits until both sides render in `scope` with an outline on each. */
async function waitForRendered(window, scope, description) {
  return window.waitUntil(description, async () => {
    const found = await rendered(window, scope);
    if (found?.failure) throw new StepFailure(`The rendered review failed: ${found.failure}`);
    return found !== null && found.frames === 2 && found.added.length > 0 && found.removed.length > 0 ? found : null;
  }, { timeout: 30_000 });
}

/** The labels of the buttons of the thread's last card. */
const cardButtons = (window) =>
  window.evaluate(`[...(document.querySelectorAll(${JSON.stringify(CARD)}).item(document.querySelectorAll(${JSON.stringify(CARD)}).length - 1)?.querySelectorAll("button") ?? [])].map((button) => ({ label: button.textContent.trim(), disabled: button.disabled }))`);

/** Clicks the enabled button `label` of the thread's last card. */
async function clickCardButton(window, label) {
  await window.waitUntil(`${label} on the card`, () =>
    window.evaluate(`(() => {
      const cards = document.querySelectorAll(${JSON.stringify(CARD)});
      const button = [...(cards.item(cards.length - 1)?.querySelectorAll("button") ?? [])].find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)} && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 20_000 });
}

/** Chooses `label` in the radio group named `group` inside `scope`. */
async function chooseSegment(window, scope, group, label) {
  await window.waitUntil(`${label} in ${group}`, () =>
    window.evaluate(`(() => {
      const radios = [...document.querySelectorAll(${JSON.stringify(scope)} + ' [role="radiogroup"]')]
        .filter((candidate) => candidate.getAttribute("aria-label")?.startsWith(${JSON.stringify(group)}))
        .flatMap((candidate) => [...candidate.querySelectorAll('[role="radio"]')]);
      const radio = radios.find((candidate) => candidate.textContent.trim() === ${JSON.stringify(label)});
      if (radio === undefined) return false;
      radio.click();
      return radio.getAttribute("aria-checked") === "true";
    })()`));
}

/**
 * Screenshots of `label` at 1400 and 900 px in light and dark. Settings does not open over the modal
 * full review, so `close` closes it before the appearance changes and `open` opens it again.
 */
async function shotsAtSizes(window, label, { open, close, ready }) {
  for (const appearance of ["Light", "Dark"]) {
    await close();
    await window.setAppearance(appearance);
    await open();
    for (const width of [1400, 900]) {
      await window.emulateViewport(width, 820);
      await ready();
      await window.screenshot(`${label}-${appearance.toLowerCase()}-${String(width)}`);
    }
  }
  await window.emulateViewport(null);
}

export async function run(app) {
  const { window } = app;
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  mkdirSync(join(folder, "designs"), { recursive: true });
  writeFileSync(join(folder, DESIGN), ORIGINAL);
  const read = () => readFileSync(join(folder, DESIGN), "utf8");
  await addFixtureProject(app);
  await installFakeProvider(app, "Made the pay button full width and changed the footer.\n\nChanged designs/review.html.", {
    workspaceSteps: [{ write: { path: DESIGN, contents: AFTER } }],
  });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);

  // SCN-483: the card renders before and after at the declared 393 × 852 with the changed button outlined.
  await requestEdit(window, specification.id, "Make the pay button full width.", "Rendered review one");
  await openRequestThread(window, "Rendered review one");
  const card = await waitForRendered(window, CARD, "the card's rendered before and after with outlines");
  check(card.labels.join() === "Before,After", `The card's panes read ${JSON.stringify(card.labels)}.`);
  check(card.size?.startsWith("Size: 393 × 852"), `The card's size reads ${JSON.stringify(card.size)}; expected 393 × 852.`);
  check(Math.abs(card.before.width - card.after.width) < 1 && Math.abs(card.before.height - card.after.height) < 1, `The sides differ in size: ${JSON.stringify(card)}.`);
  check(Math.abs(card.after.width / card.after.height - 393 / 852) < 0.02, `The after side is not 393 × 852: ${JSON.stringify(card.after)}.`);
  check(card.after.height <= 241, `The card's rendered display is taller than its source lines would be: ${JSON.stringify(card.after)}.`);
  await shotsAtSizes(window, "01-card-rendered", {
    open: async () => {},
    close: async () => {},
    ready: () => waitForRendered(window, CARD, "the card's rendered display after the resize"),
  });

  // Source shows the diff; Rendered comes back.
  await chooseSegment(window, CARD, "Display of", "Source");
  await window.waitForSelector(`${CARD} .proposal-diff`);
  check((await rendered(window, CARD)) === null, "Source still shows the rendered display.");
  await shot(window, "02-card-source");
  await chooseSegment(window, CARD, "Display of", "Rendered");
  await waitForRendered(window, CARD, "the rendered display again");

  // Reject leaves the file unchanged.
  await clickCardButton(window, "Reject");
  await window.waitUntil("the card to read Rejected", () => window.evaluate(`document.querySelector(${JSON.stringify(CARD)})?.innerText.includes("Rejected") ?? false`), { timeout: 20_000 });
  check(read() === ORIGINAL, "Reject changed the design.");

  // A second proposal, reviewed in the full review.
  await requestEdit(window, specification.id, "Make the pay button full width, please.", "Rendered review two");
  await openRequestThread(window, "Rendered review two");
  await waitForRendered(window, CARD, "the second card's rendered display");
  const openReview = async () => {
    await clickCardButton(window, "Open in review");
    await window.waitForName("Suggested changes", { role: "dialog" });
  };
  const closeReview = async () => {
    await window.focusApplicationPage();
    await window.press("Escape");
    await window.waitUntil("the full review to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  };
  await openReview();
  const full = await waitForRendered(window, DIALOG, "the full review's rendered before and after");
  check(full.after.width > card.after.width, `The full review is not larger than the card: ${JSON.stringify({ full: full.after, card: card.after })}.`);
  check(full.size?.startsWith("Size: 393 × 852"), `The full review's size reads ${JSON.stringify(full.size)}.`);

  // Scrolled together: scrolling the after side scrolls the before side to the same place, and back.
  await window.waitUntil("the after side to follow the scroll", async () => {
    await window.evaluateInFrame(frameIn(DIALOG, "after"), "window.scrollTo(0, 400), true");
    return (await window.evaluateInFrame(frameIn(DIALOG, "before"), "window.scrollY")) === 400;
  }, { timeout: 20_000 });
  await window.evaluateInFrame(frameIn(DIALOG, "before"), "window.scrollTo(0, 120), true");
  await window.waitUntil("the after side to follow back", async () => (await window.evaluateInFrame(frameIn(DIALOG, "after"), "window.scrollY")) === 120);
  await shotsAtSizes(window, "03-full-review-rendered", {
    open: openReview,
    close: closeReview,
    ready: () => waitForRendered(window, DIALOG, "the rendered review after the resize"),
  });

  // Changes holds the source with per-block decisions: accept the first block alone.
  await chooseSegment(window, DIALOG, "View", "Changes");
  await window.waitUntil("two blocks with Accept", () => window.evaluate(`document.querySelectorAll(${JSON.stringify(`${DIALOG} .proposal-block-actions button`)}).length === 2`));
  await shot(window, "04-full-review-changes");
  await window.evaluate(`document.querySelector(${JSON.stringify(`${DIALOG} .proposal-block-actions button`)}).click()`);
  await window.waitUntil("the first block on disk", () => read().includes('class="wide"'), { timeout: 30_000 });
  check(read().includes("Write to us."), "Accepting one block also applied the other.");

  // The rest: Accept in the footer applies the remaining block.
  await window.waitUntil("Accept for the rest", () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${DIALOG} .proposal-review-footer button`)})].find((candidate) => candidate.textContent.trim().startsWith("Accept") && !candidate.disabled);
      if (button === undefined) return false;
      button.click();
      return true;
    })()`), { timeout: 30_000 });
  await window.waitUntil("the whole proposal on disk", () => read() === AFTER, { timeout: 30_000 });
  await shot(window, "05-full-review-accepted");
  await window.waitUntil("the full review to close", () =>
    window.evaluate(`(() => {
      const dialog = document.querySelector(${JSON.stringify(DIALOG)});
      if (dialog === null) return true;
      [...dialog.querySelectorAll(".proposal-review-footer button")].find((button) => button.textContent.trim() === "Close" && !button.disabled)?.click();
      return false;
    })()`), { timeout: 20_000 });

  // Revert undoes the whole proposal, both blocks.
  await clickCardButton(window, "Revert");
  await window.waitUntil("the design to be reverted", () => read() !== AFTER, { timeout: 30_000 });
  check(read() === ORIGINAL, "Revert did not restore the design as it was before the proposal.");
  await shot(window, "06-reverted");
  check((await cardButtons(window)).length > 0, "The thread shows no card after Revert.");
}

// A directly applied design retains before/after previews, diff views and exact Undo.
// Screenshots at 1400 and 900 px, light and dark.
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
export const description = "direct design edits retain before/after previews, synchronized scrolling, diff views and exact Undo";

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
      ?? document.querySelector(${JSON.stringify(`${scope} .proposal-review-views .design-bar-text-button`)});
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

  // SCN-483: the card lists the design and renders nothing; its row opens the review on the design, which
  // previews before and after at the declared 393 × 852 with the changed button outlined.
  await requestEdit(window, specification.id, "Make the pay button full width.", "Rendered review one");
  await openRequestThread(window, "Rendered review one");
  await window.waitForSelector(`${CARD} .change-card-file-row [data-path="${DESIGN}"]`, { timeout: 30_000 });
  check((await rendered(window, CARD)) === null, "The change card renders the design; it lists the file only.");
  const openReview = async (viaRow) => {
    if (viaRow) await window.click(`${CARD} .change-card-file-row`);
    else await clickCardButton(window, "Review");
    await window.waitForName("Changes during this turn", { role: "dialog" });
  };
  const closeReview = async () => {
    await window.focusApplicationPage();
    await window.press("Escape");
    await window.waitUntil("the review to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  };
  await openReview(true);
  const full = await waitForRendered(window, DIALOG, "the review's preview of before and after with outlines");
  check(full.labels.join() === "Before,After", `The preview's panes read ${JSON.stringify(full.labels)}.`);
  check(full.size?.startsWith("Size: 393 × 852"), `The preview's size reads ${JSON.stringify(full.size)}; expected 393 × 852.`);
  check(Math.abs(full.before.width - full.after.width) < 1 && Math.abs(full.before.height - full.after.height) < 1, `The sides differ in size: ${JSON.stringify(full)}.`);
  check(Math.abs(full.after.width / full.after.height - 393 / 852) < 0.02, `The after side is not 393 × 852: ${JSON.stringify(full.after)}.`);
  await shotsAtSizes(window, "01-review-preview", {
    open: () => openReview(false),
    close: closeReview,
    ready: () => waitForRendered(window, DIALOG, "the preview after the resize"),
  });

  // Changes shows the diff; Preview comes back.
  await chooseSegment(window, DIALOG, "View", "Changes");
  await window.waitForSelector(`${DIALOG} .change-diff`);
  check((await rendered(window, DIALOG)) === null, "Changes still shows the preview.");
  await shot(window, "02-review-changes");
  await chooseSegment(window, DIALOG, "View", "Preview");
  await waitForRendered(window, DIALOG, "the preview again");
  await closeReview();

  check(read() === AFTER, "The design edit was not already on disk.");
  await openReview(false);
  await waitForRendered(window, DIALOG, "the retained before and after");
  // Scrolled together: scrolling the after side scrolls the before side to the same place, and back.
  await window.waitUntil("the after side to follow the scroll", async () => {
    await window.evaluateInFrame(frameIn(DIALOG, "after"), "window.scrollTo(0, 400), true");
    return (await window.evaluateInFrame(frameIn(DIALOG, "before"), "window.scrollY")) === 400;
  }, { timeout: 20_000 });
  await window.evaluateInFrame(frameIn(DIALOG, "before"), "window.scrollTo(0, 120), true");
  await window.waitUntil("the after side to follow back", async () => (await window.evaluateInFrame(frameIn(DIALOG, "after"), "window.scrollY")) === 120);
  await shot(window, "03-review-preview-scrolled");

  await closeReview();
  await clickCardButton(window, "Undo");
  await window.waitUntil("the design restored from its checkpoint", () => read() === ORIGINAL, { timeout: 30_000 });
  await shot(window, "04-undone");
}

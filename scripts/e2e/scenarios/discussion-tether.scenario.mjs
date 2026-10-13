// The discussion tether (Settings > General > Reading): off by default, nothing of it exists in the
// window; turned on, a ribbon connects the open block discussion's pin in the document to the
// quoted passage at the top of its thread in the Discussions panel beside the reader. It follows
// another open discussion, leaves a pin scrolled out of view as a sliver at the reader's edge, and
// goes away with the thread and with the setting.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  pointAtWord,
  POINTED_COMPOSER,
  READER_FRAME,
  setMessageMode,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "discussion-tether";
export const description =
  "turn on the discussion tether, check its ribbon from the open pin to the quoted passage in light and dark, follow a second discussion and a pin scrolled out of view, and remove it with the thread and the setting";

const READER_SCROLLER = "main.reader .content-surface-scroller";
const TETHER = ".discussion-tether";
const SWITCH = "Connect open discussion to its passage";
/** How far a drawn end may be from the element it is drawn to, in CSS pixels. */
const TOLERANCE = 1.5;

/** Posts a block comment on `word` of the first paragraph (comment pointer mode) and waits for its thread. */
async function postBlockComment(window, word, text) {
  await pointAtWord(window, "c", word);
  await setMessageMode(window, POINTED_COMPOSER, "comment");
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
  await window.waitUntil("the pointed composer to close", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`),
  );
  await window.waitForSelector(`${PANEL_THREAD} .discussion-passage-quote`);
}

/** Opens Settings > General, sets the tether switch to `on` and closes Settings. */
async function setTether(window, on) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  const selector = `button[role="switch"][aria-label=${JSON.stringify(SWITCH)}]`;
  await window.waitForSelector(selector);
  const checked = await window.evaluate(`document.querySelector(${JSON.stringify(selector)}).getAttribute("aria-checked")`);
  if ((checked === "true") !== on) await window.click(selector);
  await window.waitUntil(`the tether switch to be ${on ? "on" : "off"}`, () =>
    window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.getAttribute("aria-checked") === ${JSON.stringify(String(on))}`),
  );
  await window.screenshot(`settings-tether-${on ? "on" : "off"}`);
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** Chooses the Light or Dark appearance in Settings > General. */
async function setAppearance(window, appearance) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

/** The open pin's rectangle in the reader frame, or null when no pin is open. */
const openPin = (window) =>
  window.evaluateInFrame(READER_FRAME, `(() => {
    const pin = document.querySelector("button.discussion-pin.discussion-pin-open");
    if (pin === null || pin.hidden) return null;
    const rect = pin.getBoundingClientRect();
    return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width };
  })()`);

/** The drawn tether: its rims' end points in window coordinates, the quote card and the reader. */
const drawnTether = (window) =>
  window.evaluate(`(() => {
    const svg = document.querySelector(${JSON.stringify(TETHER)});
    if (svg === null || !svg.hasAttribute("data-shown")) return null;
    const origin = svg.getBoundingClientRect();
    const ends = [...svg.querySelectorAll(".discussion-tether-rim")].map((rim) => {
      const numbers = (rim.getAttribute("d") ?? "").match(/-?\\d+(?:\\.\\d+)?/g)?.map(Number) ?? [];
      return { x1: origin.left + numbers[0], y1: origin.top + numbers[1], x2: origin.left + numbers[6], y2: origin.top + numbers[7] };
    });
    const quote = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .discussion-passage`)});
    const frame = document.querySelector(${JSON.stringify(`main.reader ${READER_FRAME}`)}).getBoundingClientRect();
    const reader = document.querySelector(${JSON.stringify(READER_SCROLLER)}).getBoundingClientRect();
    const card = quote?.getBoundingClientRect();
    return {
      edge: svg.hasAttribute("data-edge"),
      upper: ends[0],
      lower: ends[1],
      frame: { left: frame.left, top: frame.top },
      reader: { top: reader.top, bottom: reader.bottom },
      quote: card === undefined ? null : { left: card.left, top: card.top, bottom: card.bottom },
      tethered: quote?.hasAttribute("data-tethered") ?? false,
    };
  })()`);

const near = (actual, expected) => Math.abs(actual - expected) <= TOLERANCE;

/** Waits until the ribbon leaves the open pin and meets the quote card, and returns where it starts. */
async function expectRibbonAtOpenPin(window, what) {
  let last = null;
  await window.waitUntil(`the tether to connect ${what}`, async () => {
    const pin = await openPin(window);
    const tether = await drawnTether(window);
    last = { pin, tether };
    if (pin === null || tether === null || tether.edge || tether.quote === null) return false;
    const left = tether.frame.left + pin.left;
    const top = tether.frame.top + pin.top;
    const right = left + pin.width;
    const bottom = top + pin.width;
    return (
      near(tether.upper.x1, right - 3) &&
      near(tether.upper.y1, top + 1) &&
      near(tether.lower.y1, bottom - 1) &&
      near(tether.upper.x2, tether.quote.left - 2) &&
      near(tether.upper.y2, tether.quote.top) &&
      near(tether.lower.y2, tether.quote.bottom) &&
      tether.tethered
    );
  }).catch((error) => {
    throw new StepFailure(`${error.message} Last seen: ${JSON.stringify(last)}`);
  });
  return last.tether.upper;
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // 1. Off (the default): a block discussion opens beside the reader and nothing of the tether exists.
  await postBlockComment(window, "small", "E2E tether first");
  const offState = await window.evaluate(`({
    tether: document.querySelector(${JSON.stringify(TETHER)}) !== null,
    tethered: document.querySelector("[data-tethered]") !== null,
  })`);
  if (offState.tether || offState.tethered) {
    throw new StepFailure(`With the setting off the window draws the tether: ${JSON.stringify(offState)}.`);
  }
  await window.screenshot("01-off");

  // 2. On: the ribbon leaves the open pin and widens to the quoted passage; light and dark.
  await setTether(window, true);
  await setAppearance(window, "Light");
  const first = await expectRibbonAtOpenPin(window, "the first discussion");
  await window.screenshot("02-on-light");
  await setAppearance(window, "Dark");
  await expectRibbonAtOpenPin(window, "the first discussion in dark");
  await window.screenshot("03-on-dark");

  // 3. A second discussion on the same paragraph: the ribbon follows the newly open pin.
  await postBlockComment(window, "harness", "E2E tether second");
  const second = await expectRibbonAtOpenPin(window, "the second discussion");
  if (near(first.x1, second.x1) && near(first.y1, second.y1)) {
    throw new StepFailure(`The ribbon did not move to the second pin: ${JSON.stringify({ first, second })}.`);
  }
  await window.screenshot("04-second-discussion");

  // Zoomed in, the pins move with the text and the ribbon with the open pin.
  await window.focusApplicationPage();
  await window.press("=", { ctrl: true });
  await window.press("=", { ctrl: true });
  await expectRibbonAtOpenPin(window, "the open pin when zoomed in");
  // Each pin is centred on the room reserved for it at its passage's end, not over the text.
  const offSpace = await window.evaluateInFrame(READER_FRAME, `(() => {
    const spaces = [...document.querySelectorAll(".discussion-pin-space")].map((space) => space.getBoundingClientRect());
    return [...document.querySelectorAll("button.discussion-pin")].filter((pin) => {
      const rect = pin.getBoundingClientRect();
      const x = rect.left + rect.width / 2;
      const y = rect.top + rect.height / 2;
      return !spaces.some((space) => x >= space.left - 1 && x <= space.right + 1 && y >= space.top - 1 && y <= space.bottom + 1);
    }).length;
  })()`);
  if (offSpace > 0) throw new StepFailure(`Zoomed in, ${String(offSpace)} pins are not on their reserved space.`);
  await window.screenshot("04b-zoomed-in");
  await window.press("0", { ctrl: true });
  await expectRibbonAtOpenPin(window, "the open pin at actual size");

  // Source shows no pins, so no ribbon; Read brings it back.
  await window.press("2", { ctrl: true });
  await window.waitUntil("the tether to go in Source", async () => (await drawnTether(window)) === null);
  await window.press("1", { ctrl: true });
  await expectRibbonAtOpenPin(window, "the open pin back in Read");

  // 4. The pin scrolled above the reader: a sliver at the reader's top edge.
  await window.evaluate(`(() => {
    const scroller = document.querySelector(${JSON.stringify(READER_SCROLLER)});
    scroller.scrollTop = scroller.scrollHeight;
  })()`);
  await window.waitUntil("the tether to leave from the reader's top edge", async () => {
    const tether = await drawnTether(window);
    return tether !== null && tether.edge && near(tether.upper.y1, tether.reader.top);
  });
  await window.screenshot("05-pin-scrolled-out");
  await window.evaluate(`document.querySelector(${JSON.stringify(READER_SCROLLER)}).scrollTop = 0`);
  await expectRibbonAtOpenPin(window, "the pin scrolled back");

  // 5. Back to the list: no thread is open, so nothing is drawn.
  await showPanelList(window);
  await window.waitUntil("the tether to go with the thread", async () => (await drawnTether(window)) === null);
  await window.screenshot("06-list");

  // 6. Off again: the overlay is gone from the window.
  await setTether(window, false);
  await window.waitUntil("the tether to be removed", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(TETHER)}) === null`),
  );
}

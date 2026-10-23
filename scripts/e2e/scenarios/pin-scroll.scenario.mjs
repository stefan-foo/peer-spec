// Discussion pins in horizontally scrolling blocks. A code block (or a table) wider than the reading
// column scrolls sideways inside itself; the pins of discussions anchored in it stay at the block's edge
// while the content scrolls, instead of moving with the scrolled text. The pin of a block that does not
// overflow stays at the end of its passage.

import { appendFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  POINTED_COMPOSER,
  showDiscussionsPanel,
  pinDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "pin-scroll";
export const description =
  "discussion pins of a code block or table that scrolls sideways stay at the block's edge instead of moving with the scrolled content";

const READER_FRAME = "main.reader iframe.content-surface-frame";
const LONG_LINE = `const wide = ${JSON.stringify("x".repeat(40))}; ${"call(argument); ".repeat(24)}`;
const SECTION = `
## Wide blocks

\`\`\`js
${LONG_LINE}
const short = 1;
\`\`\`

| Column one | Column two | Column three | Column four | Column five | Column six | Column seven | Column eight | Column nine | Column ten |
|---|---|---|---|---|---|---|---|---|---|
| ${Array.from({ length: 10 }, (_, column) => `${"cell".repeat(5)}${String(column)}`).join(" | ")} |

\`\`\`js
const narrow = true;
\`\`\`
`;

/** Runs `body` (an expression returning a JSON value) in the reader frame. */
const inFrame = (window, body) => window.evaluateInFrame(READER_FRAME, `(() => { ${body} })()`);

/** Selects the text of `selector`'s element from character `from` to `to` (the whole text when omitted). */
function selectText(window, selector, from, to) {
  return inFrame(
    window,
    `const element = document.querySelector(${JSON.stringify(selector)});
     element.scrollIntoView({ block: "center" });
     const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
     const texts = [];
     for (let node = walker.nextNode(); node; node = walker.nextNode()) texts.push(node);
     const range = document.createRange();
     range.setStart(texts[0], ${from ?? 0});
     const last = texts.at(-1);
     range.setEnd(${to === undefined ? "last, last.length" : `texts[0], ${String(to)}`});
     getSelection().removeAllRanges();
     getSelection().addRange(range);`,
  );
}

/** Comments on the current selection in the frame (Chat) and waits for its composer to close. */
async function commentOnSelection(window, text) {
  await window.waitForSelector(".selection-comment-bar").catch(async (error) => {
    await window.screenshot("no-selection-bar");
    throw error;
  });
  await window.click('.selection-comment-bar button[aria-label="Chat"]');
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
  await window.waitUntil("the composer to close", () => window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`));
}

/** The pin whose centre lies within `block`'s vertical extent: its box and the block's, in the frame. */
function pinIn(window, blockSelector) {
  return inFrame(
    window,
    `const block = document.querySelector(${JSON.stringify(blockSelector)});
     const box = block.getBoundingClientRect();
     const pins = [...document.querySelectorAll("button.discussion-pin")].filter((pin) => !pin.hidden).map((pin) => {
       const rect = pin.getBoundingClientRect();
       return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
     }).filter((pin) => pin.y >= box.top - 12 && pin.y <= box.bottom + 12);
     return { pins, block: { left: box.left, right: box.right, top: box.top, bottom: box.bottom } };`,
  );
}

/** Scrolls the horizontally scrolling element of `selector` to `left` and returns where it ended. */
function scrollSideways(window, selector, left) {
  return inFrame(
    window,
    `const element = document.querySelector(${JSON.stringify(selector)});
     element.scrollLeft = ${String(left)};
     return { scrollLeft: element.scrollLeft, overflow: element.scrollWidth - element.clientWidth };`,
  );
}

const settle = (window) =>
  inFrame(window, `return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 120))));`);

async function expectFixedPin(window, label, blockSelector, scroller) {
  await scrollSideways(window, scroller, 0);
  await settle(window);
  const before = await pinIn(window, blockSelector);
  if (before.pins.length !== 1) throw new StepFailure(`${label}: expected one pin at the block, found ${JSON.stringify(before)}.`);
  const scrolled = await scrollSideways(window, scroller, 400);
  if (scrolled.scrollLeft <= 0) throw new StepFailure(`${label}: the block did not scroll sideways (${JSON.stringify(scrolled)}).`);
  await settle(window);
  // Scrolling inside a block lays nothing out again; any later layout (a resize, a new pin) does, and must
  // not follow the scrolled text either.
  await inFrame(window, `window.dispatchEvent(new Event("resize"));`);
  await settle(window);
  const after = await pinIn(window, blockSelector);
  await window.screenshot(`${label}-scrolled`);
  if (after.pins.length !== 1) throw new StepFailure(`${label}: the pin is gone after scrolling: ${JSON.stringify(after)}.`);
  const moved = Math.abs(after.pins[0].x - before.pins[0].x);
  if (moved > 0.5) {
    throw new StepFailure(`${label}: the pin moved ${String(moved)} px sideways with the scrolled content (${JSON.stringify({ before, after })}).`);
  }
  if (Math.abs(after.pins[0].y - before.pins[0].y) > 0.5) throw new StepFailure(`${label}: the pin moved vertically while scrolling sideways.`);
  // The pin sits on the block, at its right edge, not out in the scrolled text.
  if (Math.abs(after.pins[0].x - after.block.right) > 14) {
    throw new StepFailure(`${label}: the pin is not at the block's right edge (${JSON.stringify(after)}).`);
  }
  return after.pins[0];
}

export async function run(app) {
  const { window } = app;
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 900, deviceScaleFactor: 1, mobile: false });
  appendFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", "requirements.md"), SECTION);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  const wide = "#document pre:nth-of-type(1) code";
  const narrow = "#document pre:nth-of-type(2) code";
  const wideBlock = "#document pre:nth-of-type(1)";
  const narrowBlock = "#document pre:nth-of-type(2)";

  // Passages inside the wide code block's first line and a table cell, and the narrow block's text.
  await selectText(window, wide, 0, 11);
  await commentOnSelection(window, "E2E code line");
  await selectText(window, "#document table:nth-of-type(2) td:nth-of-type(2)");
  await commentOnSelection(window, "E2E table cell");
  await selectText(window, narrow, 0, 13);
  await commentOnSelection(window, "E2E narrow code");
  await window.waitUntil("three pins", async () => (await inFrame(window, `return [...document.querySelectorAll("button.discussion-pin")].filter((pin) => !pin.hidden).length;`)) === 3);
  await window.screenshot("01-pins");

  await expectFixedPin(window, "code", wideBlock, wide);
  await expectFixedPin(window, "table", "#document table:nth-of-type(2)", "#document table:nth-of-type(2)");

  // A block that does not overflow keeps its pin at the end of the passage.
  const short = await pinIn(window, narrowBlock);
  const overflow = await scrollSideways(window, narrow, 40);
  if (overflow.overflow > 0) throw new StepFailure(`The narrow block overflows: ${JSON.stringify(overflow)}.`);
  if (short.pins.length !== 1 || short.pins[0].x > short.block.left + 200) {
    throw new StepFailure(`The narrow block's pin is not at the end of its passage: ${JSON.stringify(short)}.`);
  }
}

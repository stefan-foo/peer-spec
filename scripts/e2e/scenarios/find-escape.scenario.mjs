// Escape goes to what the focus belongs to. With a discussion open in the Discussions panel and the
// document's find bar open, Escape pressed with focus in the document (its sandboxed reader frame, which
// never reports its keys to the application page by itself) closes the find bar and leaves the discussion
// open; with the find bar closed it leaves the discussion open too. Escape pressed in the panel is still the
// panel's own (back to the list, covered by the discussions-panel scenario).

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL_THREAD,
  pinDiscussionsPanel,
  pointAtWord,
  POINTED_COMPOSER,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "find-escape";
export const description =
  "with a discussion open in the panel and the document's find bar open, Escape pressed in the document closes the find bar and keeps the discussion open";

const READER = "main.reader";
const READER_FRAME = `${READER} iframe.content-surface-frame`;
const FIND_BAR = `${READER} .find-bar`;

/** Clicks inside the reader frame with the real mouse, which puts the keyboard focus in it. */
async function clickIntoReader(window) {
  const point = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { x: Math.round(rect.left + 80), y: Math.round(rect.top + 40) };
  })()`);
  await window.clickAt(point.x, point.y);
  const focused = await window.evaluate(`document.activeElement === document.querySelector(${JSON.stringify(READER_FRAME)})`);
  if (!focused) throw new StepFailure("A click in the document did not move the focus into the reader frame.");
}

const exists = (window, selector) =>
  window.evaluate(`document.querySelector(${JSON.stringify(selector)}) !== null`);

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  // A block discussion, left open beside the document.
  await pointAtWord(window, "c", "small");
  await setRecipient(window, POINTED_COMPOSER, "chat");
  await window.click(`${POINTED_COMPOSER} .composer textarea`);
  await window.type("E2E find escape");
  await window.press("Enter");
  await window.waitUntil("the pointed composer to close", () => window.evaluate(`document.querySelector(${JSON.stringify(POINTED_COMPOSER)}) === null`));
  await window.waitForSelector(`${PANEL_THREAD} .discussion-passage-quote`);

  // Ctrl+F in the document opens its find bar (the frame forwards the shortcut).
  await clickIntoReader(window);
  await window.press("f", { ctrl: true });
  await window.waitForSelector(FIND_BAR);
  await window.screenshot("01-find-open");

  // The focus returns to the document, as a click there does; Escape must close the find bar.
  await clickIntoReader(window);
  await window.press("Escape");
  await window.waitUntil("Escape in the document to close the find bar", async () => !(await exists(window, FIND_BAR)));
  if (!(await exists(window, PANEL_THREAD))) {
    throw new StepFailure("Escape in the document closed the open discussion instead of the find bar.");
  }
  await window.screenshot("02-find-closed");

  // With no find bar, Escape in the document does not touch the discussion.
  await clickIntoReader(window);
  await window.press("Escape");
  await window.press("Escape");
  // The frame reports Escape to the page by message, after the key press returned: let both arrive
  // before the checks, or a late one closes the find bar Ctrl+F opens below.
  await new Promise((resolve) => setTimeout(resolve, 500));
  if (!(await exists(window, PANEL_THREAD))) {
    throw new StepFailure("Escape in the document returned the open discussion to the list.");
  }

  // Find reopens and Escape from its own field closes it as before.
  await window.focusApplicationPage();
  await window.press("f", { ctrl: true });
  await window.waitForSelector(FIND_BAR);
  await window.press("Escape");
  await window.waitUntil("Escape in the find field to close the find bar", async () => !(await exists(window, FIND_BAR)));
  if (!(await exists(window, PANEL_THREAD))) {
    throw new StepFailure("Escape in the find field closed the open discussion.");
  }
}

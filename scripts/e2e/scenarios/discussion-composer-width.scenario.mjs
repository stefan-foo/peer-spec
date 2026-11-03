// The expanded Discussions panel gives a discussion without messages the same column as one with
// messages: with the discussion width set to Narrow in Settings, the composer of a new discussion and
// the composer of the same discussion after its first message have the same left edge and width.

import { StepFailure } from "../window.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "discussion-composer-width";
export const description =
  "expand a new discussion with Narrow discussion width: its composer has the width and edge it has once the first message is posted";

const COMPOSER = `${PANEL_THREAD} .discussion-thread > .composer`;

/** The composer's box and the reading column the thread's gutter leaves. */
const composerBox = (window) =>
  window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(COMPOSER)});
    const thread = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .discussion-thread`)});
    const field = composer.querySelector("textarea").getBoundingClientRect();
    return { fieldLeft: field.left, fieldWidth: field.width, thread: thread.getBoundingClientRect().width };
  })()`);

async function chooseNarrowDiscussionWidth(window) {
  await window.focusApplicationPage();
  await window.evaluate(`document.querySelector('.shell .sidebar-footer button[aria-label="Settings"]').focus()`);
  await window.press("Enter");
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.waitForSelector('.settings-view select[aria-label="Discussion width"]');
  await window.evaluate(`(() => {
    const select = document.querySelector('.settings-view select[aria-label="Discussion width"]');
    const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set;
    setter.call(select, "narrow");
    select.dispatchEvent(new Event("change", { bubbles: true }));
  })()`);
  // The select is disabled while the choice is saved and shows it once it is.
  await window.waitUntil("the Narrow discussion width to be saved", () =>
    window.evaluate(`(() => {
      const select = document.querySelector('.settings-view select[aria-label="Discussion width"]');
      return select.value === "narrow" && !select.disabled;
    })()`),
  );
  await window.clickByName("Back", { role: "button" });
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1400, height: 800, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil("the window to lay out at 1400 px", async () => (await window.evaluate("innerWidth")) === 1400);
  try {
    await chooseNarrowDiscussionWidth(window);
    await showDiscussionsPanel(window);
    await pinDiscussionsPanel(window);

    // A new discussion has no messages yet; expanded, it takes the document area.
    await window.click(`${PANEL} .discussion-start-field`);
    await window.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
    await window.clickByName("Expand discussion", { role: "button" });
    await window.waitUntil("the discussion to expand", () => window.evaluate(`document.querySelector(".shell")?.hasAttribute("data-expanded") ?? false`));
    await window.waitUntil("the layout motion to finish", () =>
      window.evaluate(`document.getAnimations().every((animation) => animation.playState !== "running")`),
    );
    // The Refine prompt slot beside the field exists only for a message to the agent, so both states are
    // measured with the same recipient.
    await setRecipient(window, PANEL_THREAD, "chat");
    const empty = await composerBox(window);
    await window.screenshot("01-empty-discussion-expanded");

    await window.click(`${PANEL_THREAD} .composer textarea`);
    await window.type("First message of the width check");
    await window.press("Enter");
    await window.waitUntil("the thread to show the message", () =>
      window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, `document.body.innerText.includes("First message of the width check")`),
    );
    await window.waitForSelector(COMPOSER);
    const posted = await composerBox(window);
    await window.screenshot("02-posted-discussion-expanded");

    // The composer's own box spans the thread; its field sits in the gutters the discussion width leaves.
    for (const key of ["thread", "fieldLeft", "fieldWidth"]) {
      if (Math.abs(empty[key] - posted[key]) > 1) {
        throw new StepFailure(`The composer's ${key} is ${String(empty[key])} px in a discussion without messages and ${String(posted[key])} px with one (${JSON.stringify({ empty, posted })}).`);
      }
    }
    if (empty.fieldWidth > empty.thread - 80) {
      throw new StepFailure(`The composer field fills the ${String(empty.thread)} px thread (${String(empty.fieldWidth)} px); Narrow discussion width should leave a gutter.`);
    }
    await window.clickByName("Collapse discussion", { role: "button" });
    await window.waitUntil("the discussion to collapse", async () => !(await window.evaluate(`document.querySelector(".shell")?.hasAttribute("data-expanded") ?? false`)));
  } finally {
    await window.send("Emulation.clearDeviceMetricsOverride");
  }
}

// Home: with nothing selected the reader's place holds the Home composer and its specification chip.

import { StepFailure } from "../window.mjs";
import { addFixtureProject, assertHomeTitleBar, FIXTURE_SPECIFICATION, titleBarContents } from "./fixture-project.mjs";

export const name = "home";
export const description = "reopen the app with nothing selected and start a discussion on Home";

const CHIP = 'select[aria-label="Specification"]';
const COMPOSER = 'main.home textarea[placeholder="Start a discussion…"]';

export async function run(app) {
  await addFixtureProject(app);
  // Selection is window state: a reopened app starts with nothing selected, so Home shows.
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await window.waitForText("Start a discussion");
  await window.waitForSelector(CHIP);
  assertHomeTitleBar(await titleBarContents(window));
  await window.screenshot("01-home");

  const chipText = `document.querySelector(${JSON.stringify(CHIP)}).selectedOptions[0]?.textContent ?? ""`;
  const chosen = await window.evaluate(chipText);
  if (!chosen.startsWith(FIXTURE_SPECIFICATION)) {
    // The chip is a native pop-up: focus it and step to the specification with the keyboard, as
    // its open menu is a separate system popup the protocol cannot click into.
    await window.evaluate(`document.querySelector(${JSON.stringify(CHIP)}).focus()`);
    await window.press("ArrowDown");
  }
  await window.waitUntil(`the chip to show ${FIXTURE_SPECIFICATION}`, () =>
    window.evaluate(`(${chipText}).startsWith(${JSON.stringify(FIXTURE_SPECIFICATION)})`),
  );
  await window.waitForSelector(COMPOSER, { timeout: 20_000 });
  const cut = await window.truncatedTexts(".home-chip select, .home-title");
  if (cut.length > 0) throw new StepFailure(`Home truncates: ${cut.join(", ")}`);
  await window.screenshot("02-home-specification");
}

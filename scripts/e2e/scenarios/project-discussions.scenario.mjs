// Project discussions (SPEC-014 D11, T5, SPEC-015 D6): Home's start composer with its project menu
// and no To chip, the project's page (name, folder, a composer with the project fixed, its
// discussions) and a project discussion's thread on that page.

import { StepFailure } from "../window.mjs";
import { installFakeProvider } from "./fake-provider.mjs";
import { FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "project-discussions";
export const description =
  "check Send waits for a project on Home, add the project through the composer's Add project…, offer no To chip, post a message to the agent, find it on the project page, open it from the list, and keep an unsent draft across a restart";

const HOME_ROW = "button.sidebar-home-row";
const PROJECT_BUTTON = ".home-project-button";
const START = ".home-start-composer";
const SEND = `${START} button[data-variant="prominent"][aria-label="Send"]`;
const TO_CHIP = ".composer-to-chip";
const THREAD = "section.home-project-thread";
const PROJECT_ROW = `[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`;
const FIRST_COMMENT = "Which specification should come first?";
const UNSENT = "An unsent thought about exports";

/**
 * Whether the start composer's Send is disabled, and what it says about why. With no project chosen
 * Send is the icon button naming its reason; with one it is the icon button "Send".
 */
// Both Sends are icon buttons named "Send"; only the unbound one describes itself with a hidden reason.
const sendState = (window) =>
  window.evaluate(`(() => {
    const send = document.querySelector(${JSON.stringify(SEND)});
    if (send === null) return null;
    const reason = (send.getAttribute("aria-describedby") ?? "")
      .split(" ")
      .map((id) => document.getElementById(id))
      .find((element) => element?.classList.contains("ps-visually-hidden"));
    return {
      disabled: send.disabled || send.getAttribute("aria-disabled") === "true",
      label: send.getAttribute("aria-label"),
      reason: reason?.textContent ?? null,
    };
  })()`);

/** The start composer's field text. */
const startText = (window) => window.evaluate(`document.querySelector(${JSON.stringify(`${START} textarea`)})?.value ?? null`);

/** How many To chips the start composer draws (none: everything typed there goes to the agent). */
const toChips = (window) =>
  window.evaluate(`document.querySelector(${JSON.stringify(START)}).querySelectorAll(${JSON.stringify(TO_CHIP)}).length`);

/** The title of the Home or project page. */
const pageTitle = (window) => window.evaluate(`document.querySelector("main.home .home-title")?.textContent ?? null`);

/** Chooses the Light or Dark appearance in Settings > General. */
async function appearance(window, choice) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(choice, { role: "radio" });
  const theme = choice.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

export async function run(app) {
  let { window } = app;
  // A new window with no project: Home's composer has none chosen.
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.waitForSelector(PROJECT_BUTTON);
  const label = await window.evaluate(`document.querySelector(${JSON.stringify(PROJECT_BUTTON)}).textContent`);
  if (label !== "Choose project") throw new StepFailure(`The project pop-up reads ${JSON.stringify(label)}; expected "Choose project".`);

  // Text can be written before a project is chosen, but Send waits and says why.
  await window.click(`${START} textarea`);
  await window.type(FIRST_COMMENT);
  const waiting = await sendState(window);
  if (waiting?.disabled !== true || waiting.reason !== "Choose a project to send") {
    throw new StepFailure(`Send without a project: ${JSON.stringify(waiting)}; expected disabled with "Choose a project to send".`);
  }
  await window.screenshot("01-home-no-project");

  // Add project… in the composer's menu runs Add project (the folder typed: the native dialog
  // cannot be driven); the added project is selected and its page shows it chosen.
  await window.click(PROJECT_BUTTON);
  await window.clickByName("Add project…", { role: "menuitem" });
  await window.waitForName("Add project", { role: "dialog" });
  await window.click(".add-project-dialog input[type=text]:not([placeholder])");
  await window.type(FIXTURE_PROJECT_NAME);
  await window.click('.add-project-dialog input[placeholder="Choose a folder"]');
  await window.type(app.projectDirectory);
  await window.clickByName("Trust", { role: "radio" });
  await window.clickByName("Add", { role: "button" });
  await window.waitForSelector(`main.home[aria-label=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`, { timeout: 30_000 });
  await window.waitUntil("the page to name the project", async () => (await pageTitle(window)) === FIXTURE_PROJECT_NAME);
  // A project page fixes its project: its composer has no project pop-up.
  if (await window.evaluate(`document.querySelector(${JSON.stringify(PROJECT_BUTTON)}) !== null`)) {
    throw new StepFailure("The project page's composer offers a project pop-up.");
  }
  // The repository read lands a second or two later; wait so its notice does not race the steps below.
  await window.waitForName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button", timeout: 20_000 });
  await window.waitUntil("the written text to move into the project's composer", async () =>
    (await startText(window))?.includes(FIRST_COMMENT) === true,
  );
  // Everything typed on Home and on a project page goes to the agent (SPEC-015 D6): no To chip,
  // and Send needs an agent.
  if ((await toChips(window)) !== 0) throw new StepFailure("The start composer offers a To chip.");
  await installFakeProvider(app, "I can answer from the project.");
  await window.waitUntil("Send to be available", async () => (await sendState(window))?.disabled === false);
  await window.screenshot("02-project-page-text-moved");

  // On Home the composer keeps the project; its menu lists it checked, then Add project…, and
  // choosing in the menu stays on Home.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home[aria-label=Home]");
  await window.waitUntil("Home's composer to keep the project", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(PROJECT_BUTTON)})?.textContent`)) === FIXTURE_PROJECT_NAME,
  );
  await window.click(PROJECT_BUTTON);
  await window.waitForName("Add project…", { role: "menuitem" });
  const checked = await window.evaluate(
    `[...document.querySelectorAll('[role=menuitemradio]')].map((item) => [item.textContent, item.getAttribute("aria-checked")])`,
  );
  if (JSON.stringify(checked) !== JSON.stringify([[FIXTURE_PROJECT_NAME, "true"]])) {
    throw new StepFailure(`The project menu lists ${JSON.stringify(checked)}.`);
  }
  await window.screenshot("03-project-menu");
  await window.clickByName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  if ((await window.evaluate(`document.querySelector("main.home[aria-label=Home]") !== null`)) !== true) {
    throw new StepFailure("Choosing a project in the composer's menu left Home.");
  }
  await window.waitUntil("Home's composer to hold the project's text", async () =>
    (await startText(window))?.includes(FIRST_COMMENT) === true,
  );
  await window.screenshot("03b-home-project-chosen");
  const cut = await window.truncatedTexts(`${PROJECT_BUTTON} span, .home-title`);
  if (cut.length > 0) throw new StepFailure(`Home truncates: ${cut.join(", ")}`);

  // Posting a message addresses the sender's agent (REQ-091.6) and opens the new project discussion
  // on the project's page.
  await window.click(`${START} textarea`);
  await window.press("Enter");
  await window.waitForSelector(THREAD, { timeout: 20_000 });
  await window.waitUntil(`the thread to show ${JSON.stringify(FIRST_COMMENT)}`, () =>
    window.evaluateInFrame(`${THREAD} iframe.content-surface-frame`, `document.body.innerText.includes(${JSON.stringify(FIRST_COMMENT)})`),
  );
  const projectSelected = await window.evaluate(`document.querySelector(${JSON.stringify(PROJECT_ROW)})?.getAttribute("aria-selected") === "true"`);
  if (!projectSelected) throw new StepFailure("The project's row is not selected while its discussion is shown.");
  // A project discussion always goes to your agent: its thread's To chip says so and has no other choice,
  // and the old Ask / Edit control is gone.
  const thread = await window.evaluate(`(() => {
    const composer = document.querySelector(${JSON.stringify(`${THREAD} .composer`)});
    const chip = composer?.querySelector(${JSON.stringify(TO_CHIP)});
    return { name: chip?.textContent.trim() ?? null, title: chip?.title ?? null,
      oldControl: composer?.querySelector('[role="radiogroup"][aria-label="Agent action"], .composer-tag') !== null };
  })()`);
  if (thread.name !== "Your agent" || thread.title !== "A project discussion goes to your agent" || thread.oldControl) {
    throw new StepFailure(`A project discussion's composer reads ${JSON.stringify(thread)}; expected the To chip "Your agent" alone.`);
  }
  // The conversation uses the fluid discussion width: on this wide page its transcript is the centred
  // column of the project pages (at least 640 px, or nearly the whole frame when that is narrower), not squeezed to ~70ch.
  const measure = await window.evaluateInFrame(`${THREAD} iframe.content-surface-frame`, `(() => {
    const column = document.getElementById("document");
    const padding = parseFloat(getComputedStyle(column).paddingLeft) + parseFloat(getComputedStyle(column).paddingRight);
    return { column: column.getBoundingClientRect().width - padding, frame: document.documentElement.clientWidth - padding };
  })()`);
  if (measure.column < Math.min(640, measure.frame * 0.9)) {
    throw new StepFailure(`The project discussion's transcript is ${String(Math.round(measure.column))} px wide in a ${String(Math.round(measure.frame))} px frame; the fluid discussion width should give it at least ${String(Math.round(Math.min(640, measure.frame * 0.9)))} px.`);
  }
  await window.screenshot("04-project-thread");

  // Back to the project's page: the discussion is listed there, from the project's inbox.
  await window.clickByName(`Back to ${FIXTURE_PROJECT_NAME}`, { role: "button" });
  await window.waitForSelector(`main.home[aria-label=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`);
  await window.waitForText(FIRST_COMMENT);
  const title = await pageTitle(window);
  if (title !== FIXTURE_PROJECT_NAME) throw new StepFailure(`The project page is titled ${JSON.stringify(title)}.`);
  if ((await startText(window)) !== "") throw new StepFailure("The project's start composer still holds the posted text.");
  await window.screenshot("05-project-page");
  await appearance(window, "Light");
  await window.screenshot("06-project-page-light");

  // A row of the list opens the discussion where it lives: its thread on this page.
  await window.click(`.home-row:has(.home-row-title[title=${JSON.stringify(FIRST_COMMENT)}]) .home-row-main`);
  await window.waitForSelector(THREAD);
  await window.clickByName(`Back to ${FIXTURE_PROJECT_NAME}`, { role: "button" });
  await window.waitForSelector(`main.home[aria-label=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`);

  // Home keeps the composer's project; an unsent draft survives a restart.
  await window.click(HOME_ROW);
  await window.waitForSelector("main.home[aria-label=Home]");
  await window.waitUntil("Home's composer to keep the project after leaving the project page", async () =>
    (await window.evaluate(`document.querySelector(${JSON.stringify(PROJECT_BUTTON)})?.textContent`)) === FIXTURE_PROJECT_NAME,
  );
  await window.click(`${START} textarea`);
  await window.type(UNSENT);
  await window.screenshot("07-home-draft-light");
  await window.click(PROJECT_BUTTON);
  await window.waitForName("Add project…", { role: "menuitem" });
  await window.screenshot("08-project-menu-light");
  await window.press("Escape");
  await appearance(window, "Dark");
  // Let the composer's autosave (1 s after typing pauses) reach the core before quitting.
  await new Promise((resolve) => setTimeout(resolve, 2_000));

  await app.restart();
  ({ window } = app);
  await window.waitForSelector("main.home", { timeout: 20_000 });
  // Selecting the project in the sidebar shows its page with the project chosen and the draft back.
  await window.click(`${PROJECT_ROW} > .tree-row-project`);
  await window.waitForSelector(`main.home[aria-label=${JSON.stringify(FIXTURE_PROJECT_NAME)}]`);
  await window.waitUntil("the unsent draft to come back", async () => (await startText(window))?.includes(UNSENT) === true, {
    timeout: 20_000,
  });
  await window.screenshot("09-project-page-after-restart");

  // A discussion listed on a page chosen in the sidebar opens there too; while it loads, its
  // transcript keeps its room, so the composer stays at the bottom instead of jumping to the top.
  await window.click(`.home-row:has(.home-row-title[title=${JSON.stringify(FIRST_COMMENT)}]) .home-row-main`);
  await window.waitForSelector(THREAD);
  if (await window.evaluate(`document.querySelector(${JSON.stringify(`${THREAD} .discussion-transcript-area[data-empty]`)}) !== null`)) {
    throw new StepFailure("The opening discussion's transcript collapsed, so its composer sits at the top.");
  }
  await window.waitUntil(`the thread to show ${JSON.stringify(FIRST_COMMENT)}`, () =>
    window.evaluateInFrame(`${THREAD} iframe.content-surface-frame`, `document.body?.innerText.includes(${JSON.stringify(FIRST_COMMENT)}) === true`),
    { timeout: 20_000 },
  );
  await window.screenshot("10-project-thread-after-restart");
}

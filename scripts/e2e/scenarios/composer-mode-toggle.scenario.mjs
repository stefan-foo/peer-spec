// The composer's mode on the real window: in a reply to your agent the indicator under the field
// reads Agent, Shift+Tab in the field switches it to Ask and back without moving the focus, its
// tooltip names the shortcut, and a click on it switches too. Needs fake-codex.exe.
import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, setRecipient } from "./fixture-project.mjs";

export const name = "composer-mode-toggle";
export const description = "Shift+Tab in the reply composer switches the mode indicator between Agent and Ask, as a click on it does";

const QUESTION = "Summarize the reading fixture";
const MODE = `${PANEL_THREAD} .composer-mode`;

const indicator = (window) =>
  window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(MODE)});
    return button === null ? null : { mode: button.dataset.mode, text: button.textContent, title: button.title,
      focused: document.activeElement === document.querySelector(${JSON.stringify(FIELD)}) };
  })()`);

async function expectMode(window, mode) {
  await window.waitUntil(`the mode indicator to show ${mode}`, async () => (await indicator(window))?.mode === mode);
  const shown = await indicator(window);
  const other = mode === "agent" ? "Ask" : "Agent";
  if (!shown.title.includes(`Switch to ${other}`) || !shown.title.includes("Shift+Tab"))
    throw new StepFailure(`The indicator's tooltip does not name the switch and its shortcut: ${JSON.stringify(shown)}.`);
  return shown;
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await installFakeProvider(app, "A short summary.");
  const specification = await fixtureSpecification(window);
  await ask(window, specification.id, QUESTION, undefined, { answerOnly: false });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await openDiscussionRow(window, QUESTION);
  await transcriptShows(window, "A short summary.");
  await window.waitForSelector(FIELD);
  await setRecipient(window, PANEL_THREAD, "own_agent");

  await window.click(FIELD);
  await window.type("Then shorten it");
  const start = await expectMode(window, "agent");
  if (start.text !== "Agent") throw new StepFailure(`The indicator reads ${JSON.stringify(start.text)}, not Agent.`);
  await window.screenshot("01-agent-mode");

  await window.press("Tab", { shift: true });
  const asking = await expectMode(window, "ask");
  if (!asking.focused) throw new StepFailure("Shift+Tab moved the focus out of the field.");
  if ((await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value`)) !== "Then shorten it")
    throw new StepFailure("Shift+Tab changed the text.");
  await window.setAppearance("Light");
  await window.screenshot("02-ask-mode");
  await window.setAppearance("Dark");
  await window.screenshot("03-ask-mode-dark");
  await window.setAppearance("Light");

  await window.click(FIELD);
  await window.press("Tab", { shift: true });
  await expectMode(window, "agent");
  await window.click(MODE);
  await expectMode(window, "ask");
  await window.click(MODE);
  await expectMode(window, "agent");
}

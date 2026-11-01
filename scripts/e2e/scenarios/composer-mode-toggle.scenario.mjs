// The composer's answer-only mode on the real window: in a reply to your agent the To chip names
// only the agent and nothing sits under the field, Shift+Tab in the field turns Send into a
// question mark (answer only) and back without moving the focus; the text gains a leading "/ask "
// and loses it again, and the To menu's Answer only item switches too. Needs fake-codex.exe.
import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";
import { ask, installFakeProvider } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, setRecipient, TO_CHIP } from "./fixture-project.mjs";

export const name = "composer-mode-toggle";
export const description =
  "Shift+Tab in the reply composer switches the To chip between your agent and answer only, as the To menu's Answer only item does; nothing sits under the field";

const QUESTION = "Summarize the reading fixture";
const DRAFT = "Then shorten it";
const CHIP = `${PANEL_THREAD} ${TO_CHIP}`;
const ANSWER_ONLY_ITEM = '[role="menu"][aria-label="Send to"] [role="menuitemcheckbox"]';

const state = (window) =>
  window.evaluate(`(() => {
    const chip = document.querySelector(${JSON.stringify(CHIP)});
    const field = document.querySelector(${JSON.stringify(FIELD)});
    const send = document.querySelector(${JSON.stringify(`${PANEL_THREAD} button[aria-label="Send"]`)});
    return chip === null ? null : { label: chip.getAttribute("aria-label"), text: chip.textContent.trim(),
      sendAsks: send?.getAttribute("data-answer-only") === "true",
      focused: document.activeElement === field, underField: document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer-mode-row, ${PANEL_THREAD} .composer-mode`)}) !== null };
  })()`);

async function expectAnswerOnly(window, answerOnly) {
  await window.waitUntil(`the To chip to ${answerOnly ? "say" : "stop saying"} answer only`, async () =>
    ((await state(window))?.label ?? "").endsWith("answer only") === answerOnly,
  );
  const shown = await state(window);
  if (shown.underField) throw new StepFailure("A mode indicator sits under the composer.");
  if (shown.text.includes("answer only")) throw new StepFailure(`The chip reads ${JSON.stringify(shown.text)}.`);
  if (shown.sendAsks !== answerOnly) throw new StepFailure(`Send ${answerOnly ? "is not" : "is"} the question mark.`);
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
  await window.type(DRAFT);
  await expectAnswerOnly(window, false);
  await window.screenshot("01-agent-mode");

  await window.press("Tab", { shift: true });
  const asking = await expectAnswerOnly(window, true);
  if (!asking.focused) throw new StepFailure("Shift+Tab moved the focus out of the field.");
  const fieldValue = () => window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value`);
  if ((await fieldValue()) !== `/ask ${DRAFT}`) throw new StepFailure(`Answer only shows ${JSON.stringify(await fieldValue())}, not "/ask " before the text.`);
  await window.setAppearance("Light");
  await window.screenshot("02-ask-mode");
  await window.setAppearance("Dark");
  await window.screenshot("03-ask-mode-dark");
  await window.setAppearance("Light");

  await window.click(FIELD);
  await window.press("Tab", { shift: true });
  await expectAnswerOnly(window, false);
  if ((await fieldValue()) !== DRAFT) throw new StepFailure(`Toggling back shows ${JSON.stringify(await fieldValue())}, not the original text.`);

  // The To menu's Answer only item switches too.
  await window.click(CHIP);
  await window.waitForSelector(ANSWER_ONLY_ITEM);
  await window.click(ANSWER_ONLY_ITEM);
  await expectAnswerOnly(window, true);
}

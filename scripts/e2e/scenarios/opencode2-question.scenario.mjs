// OpenCode 2.x's question tool on the real window: the fake OpenCode 2.x server opens a question
// form during the turn and the discussion shows the same question form as for Codex and Claude
// Code, with the question, its header and options. Answering sends the form's reply (checked in the
// requests the fake logged), the turn continues and its answer arrives. Needs fake-opencode.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeOpenCode2, OPENCODE2_CHOICE } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, transcriptShows } from "./conversation-steps.mjs";

export const name = "opencode2-question";
export const description =
  "a fake OpenCode 2.x question form appears in the discussion's question form (question, header, options; light and dark); choosing Backoff and Send answers replies to the form and the turn finishes with its answer";

const QUESTION = "Which of the two retry rules should stay?";
const FORM = `${PANEL_THREAD} .agent-question`;

export async function run(app) {
  await addFixtureProject(app);
  const requests = await installFakeOpenCode2(app, { turns: [[
    { text: "One question first." },
    { form: [{ key: "q0", title: "Retry rule", description: QUESTION, type: "string", custom: true, options: [
      { value: "Fixed delay", label: "Fixed delay", description: "Wait the same time before every attempt" },
      { value: "Backoff", label: "Backoff", description: "Double the wait after each failure" },
    ] }] },
  ]] });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, "Which retry rule is better?", OPENCODE2_CHOICE);
  await openDiscussionRow(window, "Which retry rule is better?");

  await window.waitForSelector(FORM, { timeout: 60_000 });
  const form = await window.evaluate(`document.querySelector(${JSON.stringify(FORM)}).innerText`);
  for (const text of [QUESTION, "Fixed delay", "Backoff", "Double the wait after each failure"]) {
    if (!form.includes(text)) throw new StepFailure(`The question form lacks ${JSON.stringify(text)}: ${JSON.stringify(form)}.`);
  }
  await window.screenshot("01-question-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-question-dark");
  await window.setAppearance("Light");

  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} .agent-question-option`)})].find((option) => option.textContent.includes("Backoff")).click()`);
  await window.waitUntil("Send answers to be enabled", async () => window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} button`)})].find((button) => button.textContent.includes("Send answers"))?.disabled === false`));
  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${FORM} button`)})].find((button) => button.textContent.includes("Send answers")).click()`);

  await transcriptShows(window, 'Answered: {"q0":"Backoff"}');
  const reply = requests().find((request) => request.path.includes("/form/") && request.path.endsWith("/reply"));
  if (reply?.body?.answer?.q0 !== "Backoff") {
    throw new StepFailure(`The fake OpenCode received the form reply ${JSON.stringify(reply)}; expected q0 = Backoff.`);
  }
  await window.waitUntil("the question form to go", async () => window.evaluate(`document.querySelector(${JSON.stringify(FORM)}) === null`), { timeout: 30_000 });
}

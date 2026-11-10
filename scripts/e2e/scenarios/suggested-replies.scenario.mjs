// SPEC-026 D15 (SCN-431) on the real window: the fake agent offers "Yes, make this change"
// through the metadata tool. The empty composer shows it as its placeholder; the transcript
// contains the ordinary answer. Tab takes the suggestion into the draft without sending;
// Enter sends it and the next answer offers a new placeholder. Light, dark and 420 px
// screenshots. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";
import { FIELD, TRANSCRIPT, fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";

export const name = "suggested-replies";
export const description =
  "an answer's typed metadata tool becomes the empty composer's placeholder; Tab accepts it without sending, Enter sends it and the next answer offers a new placeholder; light, dark and 420 px";

const QUESTION = "Should the retry rules change?";
const REPLY = "Yes, make this change";
const ANSWER = "The timeout rule is too long for the last attempt. Shall I tighten it?";

/** The discussion's messages as the core holds them: author kind and body, in order. */
async function messages(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const { messages: held } = await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 });
  return held.map((message) => ({ human: message.author === "LocalHuman", body: message.body, replies: message.suggested_replies }));
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, ANSWER, { workspaceSteps: [{ mcp_call: { server: "peerspec", tool: "set_reply_metadata", arguments: { suggested_replies: [REPLY] } } }] });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);

  await window.waitUntil("the suggested reply placeholder", () => window.evaluate(`document.querySelector(${JSON.stringify(FIELD)})?.placeholder === ${JSON.stringify(REPLY)}`), { timeout: 60_000 });
  const shown = await window.evaluateInFrame(TRANSCRIPT, `({ text: document.body.innerText, replies: document.querySelectorAll(".discussion-suggested-replies").length })`);
  if (shown.replies !== 0 || !shown.text.includes("Shall I tighten it?") || /peer-spec|reply:|<!--/.test(shown.text)) {
    throw new StepFailure(`The answer shows reply controls or app metadata, or lost its body: ${JSON.stringify(shown)}.`);
  }
  const held = await messages(window, specification.id);
  if (held.length !== 2 || held[1].human || held[1].replies.join("|") !== REPLY || held[1].body !== ANSWER) {
    throw new StepFailure(`The core holds ${JSON.stringify(held)}; expected the question and one unchanged answer with the separate suggested reply.`);
  }
  await window.setAppearance("Light");
  await window.screenshot("01-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-dark");
  await window.setAppearance("Light");
  await window.emulateViewport(420);
  const narrow = await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    const rect = field.getBoundingClientRect();
    return { right: rect.right, width: window.innerWidth, placeholder: field.placeholder, value: field.value };
  })()`);
  if (narrow.right > narrow.width || narrow.placeholder !== REPLY || narrow.value !== "") {
    throw new StepFailure(`The empty suggestion field is incorrect at 420 px: ${JSON.stringify(narrow)}.`);
  }
  await window.screenshot("03-narrow");
  await window.emulateViewport(1200);

  // Tab accepts the suggestion without posting; Enter sends the resulting editable draft.
  await window.click(FIELD);
  await window.press("Tab");
  const accepted = await window.evaluate(`document.querySelector(${JSON.stringify(FIELD)}).value`);
  if (accepted !== REPLY || (await messages(window, specification.id)).length !== 2) {
    throw new StepFailure(`Tab did not accept the suggestion without sending: ${JSON.stringify(accepted)}.`);
  }
  await window.screenshot("04-accepted-draft");
  await window.press("Enter");
  const after = await window.waitUntil("the reply and the second answer", async () => {
    const now = await messages(window, specification.id);
    return now.length === 4 ? now : null;
  }, { timeout: 30_000 }).catch(async (error) => {
    await window.screenshot("99-no-reply");
    console.log(JSON.stringify(await messages(window, specification.id)), await window.evaluate("document.querySelector('#shell-panel').innerText"));
    throw error;
  });
  if (!after[2].human || after[2].body !== REPLY || after[3].human) {
    throw new StepFailure(`The conversation reads ${JSON.stringify(after)}; expected the reply from the person and a new answer.`);
  }
  await window.waitUntil("a new suggestion in the empty composer", () => window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(FIELD)});
    return field.value === "" && field.placeholder === ${JSON.stringify(REPLY)};
  })()`), { timeout: 30_000 });
  await window.screenshot("05-after-send");
}

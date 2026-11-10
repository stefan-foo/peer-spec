// SPEC-026 D16 (SCN-432) on the real window: a discussion titled from its first message is
// retitled by the title in the first reply's typed metadata tool; after the person renames it, the title
// of a later reply is ignored. Needs fake-codex.exe.

import { StepFailure } from "../window.mjs";
import { ask, installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";
import { TRANSCRIPT, fixtureSpecification, openDiscussionRow, sendMessage, transcriptShows } from "./conversation-steps.mjs";

export const name = "discussion-title";
export const description =
  "a new discussion is retitled by the first reply's metadata title; a person's rename is never replaced by a later reply's title";

const QUESTION = "can you check the retry rules? they seem too long for the last attempt";
const TITLE = "Retry rules review";
const ANSWER = "The last attempt waits too long.";
const RENAMED = "My own name";

/** The specification's discussions as the core lists them: id, title and agent message count. */
async function discussions(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "OldestCreated", cursor: null });
  if (page.items.length !== 1) throw new StepFailure(`The specification has ${String(page.items.length)} discussions; expected 1.`);
  const [item] = page.items;
  const { messages } = await invoke(window, "message_page", { conversation_id: item.id, after: 0 });
  return { id: item.id, title: item.title, agent: messages.filter((message) => message.author !== "LocalHuman").length };
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  await installFakeProvider(app, ANSWER, { workspaceSteps: [{ mcp_call: { server: "peerspec", tool: "set_reply_metadata", arguments: { title: TITLE } } }] });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await ask(window, specification.id, QUESTION);
  await openDiscussionRow(window, QUESTION);

  // The first reply retitles the discussion; its row and header follow. The title is read before the
  // messages, so a reply is the one to wait for and the title must already be the reply's.
  const first = await window.waitUntil("the first reply to retitle the discussion", async () => {
    const now = await discussions(window, specification.id);
    return now.agent === 1 && now.title === TITLE ? now : null;
  }, { timeout: 60_000 }).catch(async (error) => {
    throw new StepFailure(`${error.message} The discussion reads ${JSON.stringify(await discussions(window, specification.id))}.`);
  });
  await transcriptShows(window, "The last attempt waits too long.");
  const metadataInAnswer = await window.evaluateInFrame(TRANSCRIPT, `/peer-spec|title:|<!--/.test(document.body.innerText)`);
  if (metadataInAnswer) throw new StepFailure("The transcript shows app metadata in the answer.");
  await window.waitUntil("the panel to show the new title", async () => window.evaluate(`document.querySelector('#shell-panel')?.innerText.includes(${JSON.stringify(TITLE)}) ?? false`), { timeout: 30_000 });
  await window.screenshot("01-retitled");

  // The person renames it; a later reply's title is ignored.
  await invoke(window, "rename_conversation", { conversation_id: first.id, expected_title: TITLE, title: RENAMED });
  await sendMessage(window, "and the first attempt?");
  // The title is read before the messages: a title read after the reply is posted is the final one.
  await window.waitUntil("the second reply", async () => (await discussions(window, specification.id)).agent === 2, { timeout: 60_000 });
  const second = await discussions(window, specification.id);
  if (second.title !== RENAMED) throw new StepFailure(`The renamed discussion is titled ${JSON.stringify(second.title)} after the second reply; expected ${JSON.stringify(RENAMED)}.`);
  await window.screenshot("02-renamed-kept");
}

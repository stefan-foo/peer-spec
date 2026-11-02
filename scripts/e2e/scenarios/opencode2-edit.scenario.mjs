// OpenCode 2.x over its HTTP server on the real window: a Request edit turn of the fake OpenCode
// 2.x server asks to edit requirements.md (allowed: it is in the turn's workspace) and to edit a
// file outside it (refused), answers, and the edit becomes the discussion's change card while the
// document itself is unchanged. Needs fake-opencode.exe.

import { StepFailure } from "../window.mjs";
import { fixtureSpecification, openRequestThread, requestEdit } from "./agent-edit.mjs";
import { installFakeOpenCode2, invoke } from "./fake-provider.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel } from "./fixture-project.mjs";
import { transcriptShows } from "./conversation-steps.mjs";

export const name = "opencode2-edit";
export const description =
  "a fake OpenCode 2.x Request edit turn edits requirements.md (allowed) and a file outside the workspace (refused), answers, and the edit becomes the discussion's change card with the document unchanged";

const ANSWER = "Suggested a change to the requirements.";

export async function run(app) {
  await addFixtureProject(app);
  const specification = await fixtureSpecification(app.window);
  const before = await invoke(app.window, "read_document", { specification_id: specification.id, relative_path: "requirements.md" });
  const edit = (path, text) => ({ tool: { name: "edit", input: { filePath: path } }, permission: { action: "edit", resources: [path] }, write: { path, text } });
  const requests = await installFakeOpenCode2(app, { turns: [[
    edit("../../outside.md", "Must not be written."),
    edit("requirements.md", `${before.source}\n## OpenCode 2 fixture\n\nSuggested over the HTTP server.\n`),
    { text: ANSWER },
    { usage: { cost: 0, tokens: { input: 1200, output: 80, reasoning: 0, cache: { read: 0, write: 0 } } } },
  ]] });
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);

  await requestEdit(window, specification.id, "Suggest a requirements change.", "OpenCode 2 edit");
  await openRequestThread(window, "OpenCode 2 edit");
  await transcriptShows(window, ANSWER);
  // A one-file card counts its file in the title and lists it as a row.
  const title = () => window.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .change-card .change-card-title`)})?.textContent ?? null`);
  try {
    await window.waitUntil("the change card", async () => (await title()) === "1 file changed", { timeout: 30_000 });
  } catch {
    throw new StepFailure(`The change card's title reads ${JSON.stringify(await title())}; expected "1 file changed".`);
  }
  const after = await invoke(window, "read_document", { specification_id: specification.id, relative_path: "requirements.md" });
  if (after.source !== before.source) throw new StepFailure("The canonical requirements changed before review.");
  const replies = requests().filter((request) => request.path.endsWith("/reply")).map((request) => request.body.decision);
  if (JSON.stringify(replies) !== JSON.stringify(["reject", "once"])) {
    throw new StepFailure(`The fake OpenCode received the permission replies ${JSON.stringify(replies)}; expected reject, then once.`);
  }
  for (const appearance of ["Light", "Dark"]) {
    await window.setAppearance(appearance);
    await window.screenshot(`01-change-card-${appearance.toLowerCase()}`);
  }
  await window.setAppearance("Light");
}

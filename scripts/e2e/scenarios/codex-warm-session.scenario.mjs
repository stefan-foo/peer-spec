// The scripted desktop regression for Codex session ownership. It drives the real composer,
// keeps two messages on one discussion, restarts the app, then resumes the stored thread.
import { readFileSync } from "node:fs";
import { checkCodexSessions } from "./codex-startup-traces.mjs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { invoke, installFakeProvider } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  pinDiscussionsPanel,
  showDiscussionsPanel,
} from "./fixture-project.mjs";
import {
  fixtureSpecification,
  openDiscussionRow,
  sendMessage,
  startDiscussion,
  transcriptShows,
  TRANSCRIPT,
} from "./conversation-steps.mjs";

export const name = "codex-warm-session";
export const description = "Two composer messages reuse one Codex process, then a restart resumes the stored thread";

const FIRST = "Warm session first request";
const SECOND = "Warm session follow-up";
const THIRD = "Warm session after restart";
const ANSWERS = new Map([
  [FIRST, "Warm first answer"],
  [SECOND, "Warm follow-up answer"],
  [THIRD, "Warm resumed answer"],
]);

function requestMethods(path) {
  return readFileSync(path, "utf8").split("\n").filter(Boolean).map(line => JSON.parse(line)).filter(request => request.method);
}

async function waitForAnswer(window, answer) {
  await transcriptShows(window, answer);
  await window.waitUntil("the Codex run to settle", async () => {
    const running = await window.evaluateInFrame(TRANSCRIPT, `document.querySelector(".discussion-work.is-running") !== null`);
    return !running;
  }, { timeout: 60_000 });
}

export async function run(app) {
  let { window } = app;
  await addFixtureProject(app);
  const specification = await fixtureSpecification(window);
  const requests = join(app.runDirectory, "codex-warm-requests.jsonl");
  await installFakeProvider(app, "Unused default answer", {
    requests,
    answers: [...ANSWERS].map(([contains, finalText]) => ({ contains, finalText })),
  });
  await invoke(window, "save_session_switch", { switch: "debug_diagnostics", enabled: true });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await startDiscussion(window);
  await sendMessage(window, FIRST);
  await waitForAnswer(window, ANSWERS.get(FIRST));
  await sendMessage(window, SECOND);
  await waitForAnswer(window, ANSWERS.get(SECOND));

  const conversation = await invoke(window, "discussion_summaries", {
    specification_id: specification.id,
    scope: null,
    filter: "All",
    sort: "OldestCreated",
    cursor: null,
  });
  if (conversation.items.length !== 1) throw new StepFailure(`Expected one warm-session discussion, found ${conversation.items.length}.`);

  await app.restart();
  ({ window } = app);
  await window.waitForSelector("main.home", { timeout: 30_000 });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await openDiscussionRow(window, FIRST);
  await sendMessage(window, THIRD);
  await waitForAnswer(window, ANSWERS.get(THIRD));

  const methods = requestMethods(requests).map(request => request.method);
  if (methods.filter(method => method === "thread/start").length !== 1 || methods.filter(method => method === "thread/resume").length !== 1 || methods.filter(method => method === "turn/start").length !== 3) {
    throw new StepFailure(`Unexpected fake-Codex lifecycle: ${methods.join(", ")}.`);
  }
  checkCodexSessions(join(app.runDirectory, "data"), true);
  await window.screenshot("codex-warm-session");
}

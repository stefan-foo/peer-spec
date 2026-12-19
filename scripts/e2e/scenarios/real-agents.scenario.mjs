// Real agents (opt-in; runs only when named): each installed provider answers messages that begin
// with a slash command, in a project chat and a specification discussion, and a follow-up queued
// behind a running turn is delivered after it. Each message asks the agent to join two halves of a
// code word, so a reply that holds the whole word proves the person's text reached the model.
// Paid model calls: run deliberately with `node scripts/e2e/run.mjs real-agents`.
// PEER_SPEC_E2E_REAL_PROVIDERS (default "opencode,claude,codex") picks the providers;
// PEER_SPEC_REAL_OPENCODE / PEER_SPEC_REAL_CLAUDE / PEER_SPEC_REAL_CODEX override the executables and
// PEER_SPEC_REAL_CODEX_MODEL names Codex's model.

import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { ask, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, openFixtureDocument, showPanelList } from "./fixture-project.mjs";
import { fixtureSpecification, openDiscussionRow, queueFollowUp, TRANSCRIPT } from "./conversation-steps.mjs";

export const name = "real-agents";
export const explicitOnly = true;
export const description =
  "real providers answer /design in a project chat and /ask in a specification discussion with the person's words, and a follow-up queued behind a running turn is delivered after it";

const PROVIDERS = {
  opencode: {
    executable: process.env.PEER_SPEC_REAL_OPENCODE
      ?? join(process.env.APPDATA ?? "", "npm", "node_modules", "opencode-ai", "bin", "opencode.exe"),
    choice: { model: { provider: "opencode", model_id: "anthropic/claude-haiku-5-5" }, reasoning_effort: null, integrations: null },
  },
  claude: {
    executable: process.env.PEER_SPEC_REAL_CLAUDE ?? join(homedir(), ".local", "bin", "claude.exe"),
    choice: { model: { provider: "claude", model_id: "haiku" }, reasoning_effort: null, integrations: null },
  },
  // Codex lists its models at discovery; a small one keeps the paid calls cheap.
  codex: {
    executable: process.env.PEER_SPEC_REAL_CODEX ?? join(process.env.APPDATA ?? "", "npm", "node_modules", "@openai", "codex",
      "node_modules", "@openai", "codex-win32-x64", "vendor", "x86_64-pc-windows-msvc", "bin", "codex.exe"),
    choice: { model: { provider: "codex", model_id: process.env.PEER_SPEC_REAL_CODEX_MODEL ?? null }, reasoning_effort: null, integrations: null },
  },
};

const ANSWER_TIMEOUT = 240_000;

const codeWordRequest = (command, first, second) =>
  `${command} Reply with only the code word you get by joining "${first}" and "${second}", nothing else. Do not create, change or read any files.`;

/** Submits `body` as a message to the person's own agent in the draft's discussion; returns the turn. */
async function submit(window, draft, body, choice) {
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "own_agent" }, answer_only: false, choice, refinement_id: null } });
}

/** Whether `body` holds `word`; a model may space or wrap its letters ("Z E B…"). */
const holds = (body, word) => body.replace(/\s+/g, "").includes(word);

async function discussionTitle(window, conversationId) {
  return (await invoke(window, "conversation_snapshot", { conversation_id: conversationId })).conversation.title;
}

/** The visible transcript must contain the agent's replies and have settled before taking evidence. */
async function captureReplies(window, frame, words, screenshot) {
  await window.waitForSelector(frame);
  await window.waitUntil("the visible agent replies and settled work status", () => window.evaluateInFrame(frame, `(() => {
    const replies = [...document.querySelectorAll(".discussion-message.is-agent .discussion-message-body")];
    const words = ${JSON.stringify(words)};
    const answers = words.map(word => replies.find(node => node.innerText.replace(/\\s+/g, "").includes(word)));
    if (answers.some(answer => !answer) || document.querySelector(".discussion-work.is-running")) return false;
    answers.at(-1).scrollIntoView({ block: "nearest" });
    return true;
  })()`), { timeout: 30_000 });
  await window.waitUntil("the transcript and composer to finish loading", () => window.evaluate(`
    !document.querySelector(".content-surface-loading") &&
    ![...document.querySelectorAll(".composer-chip-name")].some(chip => chip.innerText === "Loading models…")
  `), { timeout: 90_000 });
  await window.screenshot(screenshot);
}

export async function captureProjectReply(window, discussionId, word, screenshot) {
  const title = await discussionTitle(window, discussionId);
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] > .tree-row-project`);
  await window.click(`.home-row-main:has(.home-row-title[title=${JSON.stringify(title)}])`);
  await captureReplies(window, "section.home-project-thread iframe.content-surface-frame", [word], screenshot);
}

export async function captureSpecificationReplies(window, discussionId, words, screenshot) {
  await showPanelList(window);
  await openDiscussionRow(window, await discussionTitle(window, discussionId));
  await captureReplies(window, TRANSCRIPT, words, screenshot);
}

/**
 * Waits until a message of the conversation holds `word`. An automatic retry runs as a newer run of
 * the same conversation, so a failed first run is no failure yet; on timeout the run's state is named.
 */
async function waitForWord(window, conversationId, runId, word, label) {
  const holdsWord = async () => {
    const page = await invoke(window, "message_page", { conversation_id: conversationId, after: 0 });
    return page.messages.some((message) => holds(message.body, word));
  };
  try {
    await window.waitUntil(`${label}: a reply holding ${word}`, holdsWord, { timeout: ANSWER_TIMEOUT });
  } catch (error) {
    const run = await invoke(window, "agent_run", { run_id: runId });
    throw new StepFailure(`${error.message} The first run is ${run.status}: ${run.error ?? "no error"}.`);
  }
}

export async function run(app) {
  const providers = (process.env.PEER_SPEC_E2E_REAL_PROVIDERS ?? "opencode,claude,codex").split(",").map((value) => value.trim()).filter(Boolean);
  await addFixtureProject(app);
  for (const provider of providers) {
    const setup = PROVIDERS[provider];
    if (setup === undefined) throw new StepFailure(`Unknown provider ${provider}`);
    if (!existsSync(setup.executable)) throw new StepFailure(`${provider} is not installed at ${setup.executable}`);
    await invoke(app.window, "save_provider_program", { provider, program: { enabled: true, executable_path: setup.executable } });
  }
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  const project = (await invoke(window, "catalog_view", {
    sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete",
  })).projects[0];

  for (const provider of providers) {
    const tag = provider.toUpperCase().slice(0, 3);
    // Use the model's own default reasoning effort, as the providers advertise them. Real discovery
    // takes longer than one evaluation may, so start it without awaiting it and wait for its result.
    await window.evaluate(`void window.__TAURI_INTERNALS__.invoke("discover_agent", ${JSON.stringify({ operation_id: randomUUID() })}).catch(() => {}); true`);
    const wanted = PROVIDERS[provider].choice;
    // Without a named model (Codex), the provider's smallest-sounding model ("mini"), else its first.
    const listed = (setup) => {
      const offered = setup?.models.filter((candidate) => candidate.provider === wanted.model.provider) ?? [];
      if (wanted.model.model_id !== null) return offered.find((candidate) => candidate.id === wanted.model.model_id);
      return offered.find((candidate) => candidate.id.includes("mini")) ?? offered[0];
    };
    const model = await window.waitUntil(`${provider} to list ${wanted.model.model_id ?? "a model"}`,
      async () => listed(await invoke(window, "latest_agent_setup")), { timeout: 180_000 });
    const choice = { ...wanted, model: { ...wanted.model, model_id: model.id }, reasoning_effort: model.default_reasoning_effort };
    // A turn needs a Settings default; make this provider's model the default for its part.
    await invoke(window, "configure_agent", { defaults: { model: choice.model, reasoning_effort: choice.reasoning_effort } });

    // 1. The user's failing case: a project chat message that begins with /design.
    const projectDraft = await invoke(window, "start_chat_draft", { owner: { Project: { project_id: project.id } }, draft_id: randomUUID() });
    const design = await submit(window, projectDraft, codeWordRequest("/design", `ZEB${tag}`, "RA42"), choice);
    await waitForWord(window, design.conversation_id, design.submission_id, `ZEB${tag}RA42`, `${provider} /design`);
    await captureProjectReply(window, design.conversation_id, `ZEB${tag}RA42`, `${provider}-01-design-answered`);

    // 2. /ask in a specification discussion.
    const asked = await ask(window, specification.id, codeWordRequest("/ask", `OKA${tag}`, "PI7"), choice);
    await waitForWord(window, asked.conversation_id, asked.submission_id, `OKA${tag}PI7`, `${provider} /ask`);
    await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
    await captureSpecificationReplies(window, asked.conversation_id, [`OKA${tag}PI7`], `${provider}-specification-ask-answered`);

    // 3. A follow-up queued while the first turn still starts or runs is delivered after it.
    const first = await ask(window, specification.id, codeWordRequest("", `LYN${tag}`, "X3").trim(), choice, { answerOnly: false });
    await queueFollowUp(window, first.conversation_id, codeWordRequest("", `GNU${tag}`, "U9").trim(), "Agent");
    await waitForWord(window, first.conversation_id, first.submission_id, `LYN${tag}X3`, `${provider} first turn`);
    await window.waitUntil(`${provider}: the queued follow-up's reply`, async () => {
      const page = await invoke(window, "message_page", { conversation_id: first.conversation_id, after: 0 });
      return page.messages.some((message) => holds(message.body, `GNU${tag}U9`));
    }, { timeout: ANSWER_TIMEOUT });
    await captureSpecificationReplies(window, first.conversation_id,
      [`LYN${tag}X3`, `GNU${tag}U9`], `${provider}-02-follow-up-answered`);
  }
}

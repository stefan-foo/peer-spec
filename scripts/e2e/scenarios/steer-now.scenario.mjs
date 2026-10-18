// SPEC-016 T14 on the real window at 1200×800: follow-ups queued during a running turn, Steer now
// on one row (shown as Sending, posted only once the agent takes it, the other row waiting), and a
// Claude Code session without message delivery, whose Steer now is disabled with the core's reason.
// Captures each state in light and dark.
import { randomUUID } from "node:crypto";
import { copyFileSync, existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "steer-now";
export const description =
  "queue follow-ups during a turn, Steer now one of them (Sending, then posted), and a Claude Code session with Steer now disabled";

const STEER = "button[aria-label^='Steer now with follow-up']";
const CLAUDE_MODEL = { provider: "claude", model_id: "claude-haiku-5-5" };

/** Starts an Ask in a new discussion of the specification; the discussion is titled `body`. */
async function ask(window, specificationId, body, choice) {
  let draft = await invoke(window, "start_chat_draft", {
    owner: { Specification: { specification_id: specificationId } },
    draft_id: randomUUID(),
  });
  draft = await invoke(window, "save_draft", {
    draft_id: draft.id,
    expected_revision: draft.revision,
    title: body,
    body,
  });
  await invoke(window, "save_composer_preferences", {
    draft_id: draft.id,
    preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } },
  });
  const id = randomUUID();
  return invoke(window, "submit_and_act", {
    request: {
      draft_id: draft.id,
      draft_revision: draft.revision,
      submission_id: id,
      content_digest: id,
      to: { kind: "own_agent" }, answer_only: true,
      choice: { ...choice, integrations: null },
      refinement_id: null,
    },
  });
}

/** Keeps `text` as a follow-up of the discussion's running turn. */
async function queue(window, conversationId, text, mode) {
  let draft = await invoke(window, "start_reply_draft", {
    conversation_id: conversationId,
    draft_id: randomUUID(),
  });
  draft = await invoke(window, "save_draft", {
    draft_id: draft.id,
    expected_revision: draft.revision,
    title: draft.title,
    body: text,
  });
  const id = randomUUID();
  const receipt = await invoke(window, "queue_follow_up", {
    request: {
      draft_id: draft.id,
      draft_revision: draft.revision,
      submission_id: id,
      content_digest: id,
      answer_only: mode === "Ask",
      choice: null,
      steer: false,
    },
  });
  if (!("Queued" in receipt))
    throw new StepFailure(
      `"${text}" was not kept as a follow-up: ${JSON.stringify(receipt)}`,
    );
  return receipt.Queued.follow_up_id;
}

/** Opens the discussion titled `title` in the discussions panel. */
async function openDiscussion(window, title) {
  await showPanelList(window);
  await window.click(
    `[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_SPECIFICATION)}] > .tree-row-specification`,
  );
  const panel = ".titlebar-panel-toggle button";
  const expanded = await window.evaluate(
    `document.querySelector(${JSON.stringify(panel)})?.getAttribute('aria-pressed')`,
  );
  if (expanded !== "true") await window.click(panel);
  await window.waitForText(title);
  await window.waitUntil(`the discussion "${title}" to open`, () =>
    window.evaluate(`(() => {
      const row = [...document.querySelectorAll('[role=option]')].find((row) => row.textContent.includes(${JSON.stringify(title)}));
      if (!row) return false;
      row.click();
      return document.querySelector('.discussion-thread') !== null;
    })()`),
  );
}

const theme = (window) =>
  window.evaluate("document.documentElement.dataset.theme ?? 'light'");

async function setTheme(window, appearance) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  await window.waitUntil(
    `the window theme to be ${appearance}`,
    async () => (await theme(window)) === appearance.toLowerCase(),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () =>
    window.evaluate(`document.querySelector(".settings-view") === null`),
  );
}

/** Captures `name` in light and in dark, ending in light. */
async function shots(window, name) {
  for (const appearance of ["Light", "Dark"]) {
    if ((await theme(window)) !== appearance.toLowerCase())
      await setTheme(window, appearance);
    await window.screenshot(`${name}-${appearance.toLowerCase()}`);
  }
  await setTheme(window, "Light");
}

const rows = (window) =>
  window.evaluate(
    `[...document.querySelectorAll('.discussion-thread .pending-request')].map((row) => row.innerText)`,
  );

export async function run(app) {
  const { window } = app;
  await window.send("Emulation.setDeviceMetricsOverride", {
    width: 1200,
    height: 800,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", {
    sort: {
      projects: "LastUpdate",
      specifications: "LastUpdate",
      manual_project_order: [],
    },
    query: "",
    visibility: "Complete",
  });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined)
    throw new StepFailure("No fixture specification");

  // Codex: the turn is held until the release file exists.
  const releaseFile = join(app.runDirectory, "release-steered-turn");
  await installFakeProvider(
    app,
    JSON.stringify({
      answer: "Answer with the steered message",
      proposal: null,
    }),
    {
      workSteps: true,
      releaseFile,
    },
  );
  const turn = await ask(
    window,
    specification.id,
    "Explain the reading fixture",
    {
      model: { provider: "codex", model_id: "fixture" },
      reasoning_effort: "high",
    },
  );
  const conversationId = turn.conversation_id;
  await openDiscussion(window, "Explain the reading fixture");
  // The reported command follows Codex's acknowledgement of the turn, which Steer now needs.
  await window.waitUntil(
    "the turn to report its command",
    async () =>
      (
        (await invoke(window, "run_work_steps", {
          run_id: turn.submission_id,
        })) ?? []
      ).length > 0,
    { timeout: 30_000 },
  );
  const steered = await queue(
    window,
    conversationId,
    "Also look at the design document",
    "Ask",
  );
  await queue(
    window,
    conversationId,
    "Then propose a shorter scope section",
    "Agent",
  );
  await window.waitUntil("two follow-ups with Steer now enabled", () =>
    window.evaluate(`(() => {
      const buttons = [...document.querySelectorAll(${JSON.stringify(STEER)})];
      return buttons.length === 2 && buttons.every((button) => !button.disabled);
    })()`),
  );
  await shots(window, "01-steer-now-enabled");

  // Steer now on the first row: it is sending until the agent takes it; nothing is posted yet.
  await window.click(
    `button[aria-label^='Steer now with follow-up “Also look']`,
  );
  await window.waitUntil(
    "the first row to show Sending",
    async () => (await rows(window))[0]?.includes("Sending") ?? false,
  );
  const listed = await rows(window);
  if (!listed[1]?.includes("Queued · Agent"))
    throw new StepFailure(`The other row changed: ${JSON.stringify(listed)}`);
  const before = await invoke(window, "message_page", {
    conversation_id: conversationId,
    after: 0,
  });
  if (before.messages.some((message) => message.id === steered))
    throw new StepFailure(
      "The steered follow-up was posted before the agent took it.",
    );
  await shots(window, "02-sending");

  // Released: the agent takes the message, which is posted with the row's id; the row leaves the list.
  writeFileSync(releaseFile, "release");
  await window.waitUntil(
    "the steered message to be posted",
    async () => {
      const page = await invoke(window, "message_page", {
        conversation_id: conversationId,
        after: 0,
      });
      return page.messages.some(
        (message) =>
          message.id === steered &&
          message.body === "Also look at the design document",
      );
    },
    { timeout: 60_000 },
  );
  await window.waitUntil("the steered row to leave the list", async () =>
    (await rows(window)).every((row) => !row.includes("Also look")),
  );
  await window.waitUntil(
    "the thread to show the steered message and the answer",
    () =>
      window.evaluateInFrame(
        ".discussion-thread iframe.content-surface-frame",
        "document.body.innerText.includes('Also look at the design document') && document.body.innerText.includes('Answer with the steered message')",
      ),
    { timeout: 30_000 },
  );
  await window.screenshot("03-steered-message-posted");

  // Claude Code without message lifecycle events: Steer now is disabled with the core's reason.
  const fake = join(
    process.env.LOCALAPPDATA,
    "peerspec-target",
    "debug",
    "fake-claude.exe",
  );
  if (!existsSync(fake))
    throw new StepFailure("Build the repository's fake-claude binary first.");
  const claude = join(app.runDirectory, "claude.exe");
  copyFileSync(fake, claude);
  writeFileSync(
    join(app.runDirectory, "claude.json"),
    JSON.stringify({ wait_for_interrupt: true }),
  );
  await invoke(window, "save_provider_program", {
    provider: "claude",
    program: { enabled: true, executable_path: claude },
  });
  const claudeTurn = await ask(
    window,
    specification.id,
    "Summarize the fixture with Claude",
    {
      model: CLAUDE_MODEL,
      reasoning_effort: "medium",
    },
  );
  await openDiscussion(window, "Summarize the fixture with Claude");
  await window.waitUntil(
    "the Claude Code session to start",
    async () =>
      (await invoke(window, "agent_run", { run_id: claudeTurn.submission_id }))
        .effective_model !== null,
    { timeout: 30_000 },
  );
  await queue(
    window,
    claudeTurn.conversation_id,
    "Mention the open questions too",
    "Ask",
  );
  await window.waitUntil("Steer now disabled with the reason", () =>
    window.evaluate(`(() => {
      const button = document.querySelector(${JSON.stringify(STEER)});
      return button?.disabled === true && (button.title ?? "").includes("can't take messages during a turn");
    })()`),
  );
  await shots(window, "04-steer-now-disabled-claude");
  await invoke(window, "stop_agent", { run_id: claudeTurn.submission_id });
  await window.waitUntil("the Claude Code turn to stop", async () =>
    ["Stopped", "Failed", "Completed"].includes(
      (await invoke(window, "agent_run", { run_id: claudeTurn.submission_id }))
        .status,
    ),
  );
}

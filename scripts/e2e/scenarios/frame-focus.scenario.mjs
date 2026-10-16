// Behavior that depends on focus inside the sandboxed content frames, which a key press or click in
// them never reports to the application page by itself: Ctrl+Tab and Ctrl+Shift+Tab pressed in the
// reader frame switch the document; an answered discussion opened in the Discussions panel is
// acknowledged as read while its transcript is shown; and the usage popover closes when the person
// clicks into the transcript frame.

import { randomUUID } from "node:crypto";
import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  openFixtureDocument,
  PANEL,
  PANEL_THREAD,
  pinDiscussionsPanel,
  READER_FRAME,
  selectedFileTab,
  showDiscussionsPanel,
} from "./fixture-project.mjs";

export const name = "frame-focus";
export const description =
  "Ctrl+Tab with focus in the reader frame switches the document; an answered discussion opened in the panel becomes read; a click in the transcript frame closes the usage popover";

const QUESTION = "Question to read";
const POPOVER = ".usage-popover";

/** Starts one Ask in the specification through the core, as the composer would. */
async function ask(window, specificationId, body) {
  let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision,
    submission_id: id, content_digest: id, to: { kind: "own_agent" }, answer_only: true,
    choice: { model: { provider: "Codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null },
    refinement_id: null } });
}

/** Clicks the middle of a frame with the real mouse, which puts the keyboard focus inside it. */
async function clickIntoFrame(window, frameSelector) {
  const point = await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(frameSelector)});
    const scroller = frame.closest(".content-surface-scroller") ?? frame;
    const rect = scroller.getBoundingClientRect(), frameRect = frame.getBoundingClientRect();
    const bottom = Math.min(rect.bottom, frameRect.bottom);
    return { x: Math.round(frameRect.left + 60), y: Math.round(Math.max(frameRect.top, rect.top) + Math.min(40, (bottom - Math.max(frameRect.top, rect.top)) / 2)) };
  })()`);
  await window.clickAt(point.x, point.y);
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects[0]?.specifications[0];
  if (specification === undefined) throw new StepFailure("No fixture specification");
  // A long answer, so the transcript scrolls and its end is in view only once scrolled there.
  const ANSWER = ["The answer to read", ...Array.from({ length: 40 }, (_, line) => `Paragraph ${String(line + 1)} of a long answer.`)].join("\n\n");
  // The usage popover reads the account limits; the fake answers them, so nothing is left running.
  const soon = Math.floor(Date.now() / 1000);
  await installFakeProvider(app, JSON.stringify({ answer: ANSWER, proposal: null }), {
    usage: { footprint: 1_000, window: 272_000, fiveHourPercent: 1, fiveHourResetsAt: soon + 3600, weeklyPercent: 1, weeklyResetsAt: soon + 86_400 },
  });

  // Ctrl+Tab and Ctrl+Shift+Tab with the keyboard focus in the reader frame.
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await clickIntoFrame(window, READER_FRAME);
  const frameFocused = await window.evaluate(`document.activeElement === document.querySelector(${JSON.stringify(READER_FRAME)})`);
  if (!frameFocused) throw new StepFailure("A click in the document did not move the focus into the reader frame.");
  await window.press("Tab", { ctrl: true });
  await window.waitUntil("Ctrl+Tab in the reader to show the next document", async () => (await selectedFileTab(window)) === "Design");
  await window.waitUntil("the reader to show the design", () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("h1") !== null && !document.querySelector("h1").textContent.includes("E2E-001 Reading fixture")`));
  await clickIntoFrame(window, READER_FRAME);
  await window.press("Tab", { ctrl: true, shift: true });
  await window.waitUntil("Ctrl+Shift+Tab in the reader to show the previous document", async () => (await selectedFileTab(window)) === "Requirements");

  // An answered discussion is unread until its transcript is seen.
  const turn = await ask(window, specification.id, QUESTION);
  await window.waitUntil("the answer to arrive", async () => {
    const page = await invoke(window, "message_page", { conversation_id: turn.conversation_id, after: 0 });
    return page.messages.some((message) => message.body === ANSWER && message.author !== "LocalHuman");
  }, { timeout: 60_000 });
  const readState = async () => {
    const { conversation } = await invoke(window, "conversation_snapshot", { conversation_id: turn.conversation_id });
    return { read: conversation.read_message_version, newest: conversation.message_version };
  };
  const before = await readState();
  if (before.read >= before.newest) throw new StepFailure(`The answered discussion is already read: ${JSON.stringify(before)}.`);

  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const opened = await window.evaluate(`(() => {
    const row = [...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes(${JSON.stringify(QUESTION)}));
    if (!row) return false;
    row.click(); return true;
  })()`);
  if (!opened) throw new StepFailure("The answered discussion has no row in the panel.");
  const THREAD_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
  await window.waitForSelector(THREAD_FRAME);
  try {
    await window.waitUntil("the shown discussion to be acknowledged as read", async () => {
      const state = await readState();
      return state.read >= state.newest;
    }, { timeout: 8_000 });
  } catch (error) {
    const facts = await window.evaluate(`(() => {
      const end = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .content-surface-trailing-space`)});
      const scroller = end?.closest(".content-surface-scroller");
      const rect = (element) => element === null || element === undefined ? null : (({ top, bottom, height }) => ({ top, bottom, height }))(element.getBoundingClientRect());
      return { hasFocus: document.hasFocus(), visibility: document.visibilityState, active: document.activeElement?.tagName,
        end: rect(end), scroller: rect(scroller), scrollTop: scroller?.scrollTop, scrollHeight: scroller?.scrollHeight, clientHeight: scroller?.clientHeight };
    })()`);
    await window.screenshot("02-unread-after-opening");
    throw new StepFailure(`${error.message}; read state ${JSON.stringify(await readState())}; page ${JSON.stringify(facts)}`);
  }
  await window.screenshot("01-discussion-read");

  // The usage popover closes on a click in the transcript frame, which the page never receives.
  const PIE = `${PANEL_THREAD} .composer button.usage-meter-button`;
  await window.waitForSelector(PIE);
  await window.click(PIE);
  await window.waitForSelector(POPOVER);
  await window.waitUntil("the account limits to load", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POPOVER)})?.innerText.includes("Weekly") === true`), { timeout: 30_000 });
  await clickIntoFrame(window, THREAD_FRAME);
  await window.waitUntil("a click in the transcript to close the usage popover", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) === null`));
}

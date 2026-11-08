// Steps and the two-app session shared by the people-and-agents scenarios (`people-*.scenario.mjs`,
// SPEC-018 T12, REQ-122.5): a host ("Alex") shares the fixture specification and a guest ("Anna",
// its own app and data directory) joins it as a Commenter; the Discussions panel helpers, scripted Ask
// turns, and the layout checks against the approved mockup `desktop/design/people-and-agents/index.html`
// (16 px between messages, 20 px around agent answers, nothing clipped at 1200 and 1000 px). Needs the
// host's listener allowed on its local network address and the fake-codex binary (see README.md).

import { randomUUID } from "node:crypto";
import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY, launchApp } from "../app.mjs";
import { knownConsoleError } from "../known-console-errors.mjs";
import { AppWindow, StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { admitRequest, enableCollaboration, requestJoin, startSharing } from "./collaboration-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_LIST,
  PANEL_THREAD,
  pinDiscussionsPanel,
  setRecipient,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const THREAD_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
/** The thread of the popped-out discussion window (another page of the app, so its own window object). */
export const POPOUT_THREAD = "main.discussion-window .discussion-thread";
export const POPOUT_FRAME = `${POPOUT_THREAD} iframe.content-surface-frame`;
export const MESSAGE = "article.discussion-message[id^='message-']";
export const ACTIVITY = `${PANEL_THREAD} .discussion-peer-activity`;
export const REQUESTS = `${PANEL_THREAD} .discussion-agent-requests`;
/** The owner's decision card under a request to their agent (SPEC-020 D6); `data-kind` is decide. */
export const REQUEST_CARD = `${PANEL_THREAD} .agent-request-card`;
export const COMPOSER = `${PANEL_THREAD} .composer`;

/**
 * Waits for a request card of `kind` in `scope` (default: the panel's thread) and returns its text and
 * visible buttons ({ text, buttons: [{ text, disabled }], box }).
 */
export function requestCard(window, kind, scope = REQUEST_CARD, timeout = 30_000) {
  return window.waitUntil(`a ${kind} request card`, () =>
    window.evaluate(`(() => {
      const card = document.querySelector(${JSON.stringify(`${scope}[data-kind="${kind}"]`)});
      if (card === null) return null;
      const rect = card.getBoundingClientRect();
      return {
        text: card.innerText.trim(),
        buttons: [...card.querySelectorAll("button")].map((button) => ({ text: button.textContent.trim() || button.getAttribute("aria-label"), disabled: button.disabled })),
        box: { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom },
      };
    })()`),
  { timeout });
}

export const SHARED_QUESTION = "Why does the reader keep its reading position?";
export const SHARED_MARK = "reader keep its reading position";
export const HOST_ANSWER = "Alex's agent answers from the fixture.";

/** Fails the part when `condition` does not hold. */
export function must(condition, message) {
  if (!condition) throw new StepFailure(message);
}

export const resize = (window, width) =>
  window.send("Emulation.setDeviceMetricsOverride", { width, height: 800, deviceScaleFactor: 1, mobile: false });

/** Chooses the Light or Dark appearance in Settings > General (the focus may be inside a frame). */
export const setAppearance = (window, appearance) => window.setAppearance(appearance);

export const theme = (window) => window.evaluate("document.documentElement.dataset.theme ?? 'light'");

/** Captures `name` in light and in dark, ending in light. */
export async function shots(window, name) {
  for (const appearance of ["Light", "Dark"]) {
    if ((await theme(window)) !== appearance.toLowerCase()) await setAppearance(window, appearance);
    await window.screenshot(`${name}-${appearance.toLowerCase()}`);
  }
  await setAppearance(window, "Light");
}

// ---------------------------------------------------------------------------------------------
// Discussions panel helpers

/** Shows the Discussions panel pinned, at its list. */
export async function showDiscussions(window) {
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await showPanelList(window);
}

/** Opens the discussion whose row mentions `marker`, waiting for it to arrive (a guest's list follows the host). */
export async function openDiscussion(window, marker, timeout = 30_000) {
  await showDiscussionsPanel(window);
  await showPanelList(window);
  await window.waitUntil(`a discussion row mentioning ${JSON.stringify(marker)}`, () =>
    window.evaluate(`(() => {
      const row = [...document.querySelectorAll(${JSON.stringify(`${PANEL_LIST} [role=option]`)})].find((entry) => entry.textContent.includes(${JSON.stringify(marker)}));
      if (row === undefined) return false;
      row.click();
      return true;
    })()`),
  { timeout });
  await window.waitForSelector(`${PANEL_THREAD} .composer`, { timeout: 20_000 });
}

/** The panel list's rows as text, with whether each carries the lock and its status badge (its full wording). */
export const listRows = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_LIST} [role=option]`)})].map((row) => ({
    text: row.textContent,
    lock: row.querySelector(".discussion-lock") !== null,
    status: row.querySelector(".discussion-row-status")?.getAttribute("title") ?? null,
  }))`);

export const transcriptText = (window) => window.evaluateInFrame(THREAD_FRAME, "document.body.innerText");

/**
 * Waits for another person's agent cooking in the transcript (the line where its answer will appear) and
 * returns { text, afterMessages, box } (`text` as shown, `afterMessages` whether it follows every message);
 * null text once none shows when `present` is false.
 */
export function peerCookingLine(window, present = true, timeout = 60_000) {
  return window.waitUntil(present ? "another person's agent cooking in the transcript" : "the cooking line to leave", async () => {
    const line = await window.evaluateInFrame(THREAD_FRAME, `(() => {
      const work = document.querySelector("[id^='work-peer-']");
      if (work === null) return null;
      const article = work.closest("article");
      const messages = [...document.querySelectorAll("article.discussion-message[id^='message-']")];
      const rect = work.getBoundingClientRect();
      return {
        text: work.querySelector(".discussion-work-status").textContent,
        afterMessages: messages.every((message) => message.compareDocumentPosition(article) & Node.DOCUMENT_POSITION_FOLLOWING),
        box: { left: rect.left, right: rect.right },
      };
    })()`);
    if (!present) return line === null ? { text: null } : null;
    // The renderer fills the clock on its first tick.
    return line !== null && /\d:\d{2}$/.test(line.text) ? line : null;
  }, { timeout });
}

/**
 * Waits for the quiet status line inside a request's bubble (SPEC-020 D6) that reads `text`, scrolls its
 * message into view and returns { text, messageText }; everyone but the deciding owner reads where a
 * request stands there instead of on a card.
 */
export function requestStatus(window, text, timeout = 30_000) {
  return window.waitUntil(`the request status ${JSON.stringify(text)}`, () =>
    window.evaluateInFrame(THREAD_FRAME, `(() => {
      const line = [...document.querySelectorAll(".discussion-request-status")].find((element) => element.textContent === ${JSON.stringify(text)});
      if (line === undefined) return null;
      const message = line.closest("article");
      message.scrollIntoView({ block: "center" });
      return { text: line.textContent, messageText: message.innerText };
    })()`),
  { timeout });
}

/** Waits until the shown thread's transcript holds `text`. */
export const transcriptShows = (window, text, timeout = 30_000) =>
  window.waitUntil(`the thread to show ${JSON.stringify(text)}`, async () => (await transcriptText(window)).includes(text), { timeout });

/** Counts the occurrences of `text` in the shown transcript. */
export const transcriptCount = async (window, text) => (await transcriptText(window)).split(text).length - 1;

/** Types `text` into the composer inside `scope` to Chat (the To chip) and sends it. */
export async function postComment(window, scope, text) {
  await setRecipient(window, scope, "chat");
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Empties the thread's composer. */
export async function clearComposer(window) {
  await window.click(`${COMPOSER} textarea`);
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  await window.waitUntil("the composer to be empty", () => window.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} textarea`)}).value === ""`));
}

/** What the thread's composer shows: the To chip's name and the reference chips. */
export const composerFacts = (window) =>
  window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(COMPOSER)});
    return {
      to: root.querySelector(".composer-to-chip .composer-chip-name")?.textContent ?? null,
      references: [...root.querySelectorAll("mark.composer-reference")].map((mark) => mark.textContent),
      text: root.querySelector("textarea")?.value ?? "",
    };
  })()`);

/**
 * Waits until the To chip names `name`: it reads "Another person's agent" until the discussion's
 * introduced agents have been read, a moment after the choice. Returns the composer's facts.
 */
export async function waitForRecipientName(window, name) {
  let facts = await composerFacts(window);
  const settled = await window
    .waitUntil(`the To chip to name ${name}`, async () => ((facts = await composerFacts(window)).to === name ? true : null), { timeout: 10_000 })
    .catch(() => false);
  must(settled, `The composer reads ${JSON.stringify(facts)}; expected To ${JSON.stringify(name)}.`);
  return facts;
}

/** The rows of the completion list that is open. */
export const popupOptions = (window) =>
  window.evaluate(`[...document.querySelectorAll(".skill-popup [role=option]")].map((row) => ({
    name: row.querySelector(".skill-popup-name")?.textContent ?? "",
    note: row.querySelector(".skill-popup-origin")?.textContent ?? "",
    disabled: row.getAttribute("aria-disabled") === "true",
  }))`);

/** Clicks the completion row named `rowName` with the real mouse. */
export async function choosePopupOption(window, rowName) {
  const point = await window.waitUntil(`the list row ${rowName}`, () =>
    window.evaluate(`(() => {
      const rows = [...document.querySelectorAll(".skill-popup [role=option]")];
      const row = rows.find((entry) => entry.querySelector(".skill-popup-name")?.textContent === ${JSON.stringify(rowName)})
        ?? rows.find((entry) => entry.innerText.includes(${JSON.stringify(rowName)}));
      if (row === undefined) return null;
      const rect = row.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`),
  );
  await window.clickAt(point.x, point.y);
}

/** Clicks the button whose text is `text` inside `scope` with the real mouse. */
export async function clickButton(window, scope, text) {
  const read = () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${scope} button`)})].find((entry) => entry.textContent.trim() === ${JSON.stringify(text)} && !entry.disabled);
      if (button === undefined) return null;
      button.scrollIntoView({ block: "nearest" });
      const rect = button.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
  // The button is clicked where it stays: a card in the transcript is laid out again once measured.
  const point = await window.waitUntil(`the ${text} button in ${scope}`, async () => {
    const first = await read();
    if (first === null) return null;
    await new Promise((done) => setTimeout(done, 250));
    const second = await read();
    return second !== null && Math.abs(second.x - first.x) < 1 && Math.abs(second.y - first.y) < 1 ? second : null;
  });
  await window.clickAt(point.x, point.y);
}

/** Clicks the first `selector` of the transcript frame with the real mouse (the frame's content scrolled to it). */
export async function clickInTranscript(window, selector) {
  await window.evaluateInFrame(THREAD_FRAME, `document.querySelector(${JSON.stringify(selector)})?.scrollIntoView({ block: "center" })`);
  const point = await window.waitUntil(`a clickable ${selector}`, async () => {
    const inFrame = await window.evaluateInFrame(THREAD_FRAME, `(() => {
      const rect = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect();
      return rect === undefined ? null : { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`);
    if (inFrame === null) return null;
    const origin = await window.evaluate(`(() => {
      const rect = document.querySelector(${JSON.stringify(THREAD_FRAME)}).getBoundingClientRect();
      return { x: rect.left, y: rect.top };
    })()`);
    return { x: origin.x + inFrame.x, y: origin.y + inFrame.y };
  });
  await window.clickAt(point.x, point.y);
}

/** The shown thread's change card (a host control beside the transcript, else inside its frame), or null. */
export async function changeCard(window) {
  const read = `(() => {
    const element = document.querySelector(".change-card");
    if (element === null) return null;
    return {
      header: element.querySelector(".change-card-header")?.innerText ?? "",
      title: element.querySelector(".change-card-title")?.textContent ?? "",
      count: element.querySelector(".change-card-header .change-card-count")?.textContent ?? null,
      files: [...element.querySelectorAll(".change-card-file-row .changed-file-name")].map((name) => name.dataset.path),
      buttons: [...element.querySelectorAll("button")].map((button) => button.getAttribute("aria-label") ?? button.textContent.trim()),
      actions: [...element.querySelectorAll(".proposal-decisions button")].map((button) => button.getAttribute("aria-label") ?? button.textContent.trim()),
      buttonTops: [...new Set([...element.querySelectorAll(".proposal-decisions button")].map((button) => Math.round(button.getBoundingClientRect().top)))].length,
      clipped: [...element.querySelectorAll("button")].filter((button) => {
        const box = button.getBoundingClientRect();
        const card = element.getBoundingClientRect();
        return box.left < card.left - 1 || box.right > card.right + 1;
      }).length,
      actionRows: element.querySelectorAll(".proposal-decisions").length,
      headerHeight: element.querySelector(".change-card-header")?.getBoundingClientRect().height ?? null,
    };
  })()`;
  return (await window.evaluate(read)) ?? (await window.evaluateInFrame(THREAD_FRAME, read).catch(() => null));
}

/**
 * The guest asks the host's agent `text` in the open shared discussion (`@` > "Alex's agent") and
 * the host approves it from the request card under the question.
 */
export async function approvedRequest({ host, guest }, text) {
  await clearComposer(guest);
  await guest.type("@");
  await guest.waitUntil("the @ list", async () => ((await popupOptions(guest)).length > 0 ? true : null));
  await choosePopupOption(guest, "Alex's agent");
  await guest.type(` ${text}`);
  await waitForRecipientName(guest, "Alex's agent");
  await guest.press("Enter");
  await requestStatus(guest, "Waiting for Alex to approve");
  await requestCard(host, "decide");
  await clickButton(host, `${REQUEST_CARD}[data-kind="decide"]`, "Approve");
  await requestStatus(guest, "Alex approved");
}

/** Waits until `window`'s transcript holds the host agent's answer `count` times. */
export const waitForAnswers = (window, count) =>
  window.waitUntil(`${String(count)} answers of the host's agent`, async () => (await transcriptCount(window, HOST_ANSWER)) >= count, { timeout: 90_000 });

// ---------------------------------------------------------------------------------------------
// Agent turns through the core (as steer-now does), so a scripted Ask needs no model chooser

/** Starts an Ask in a new discussion of the specification (visible to everyone); the discussion is titled `body`. */
export async function ask(window, specificationId, body) {
  let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, to: { kind: "own_agent" } } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision, submission_id: id, content_digest: id,
    to: { kind: "own_agent" }, answer_only: true, choice: { model: { provider: "codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null },
    refinement_id: null } });
}

// ---------------------------------------------------------------------------------------------
// Layout measurements

/**
 * The geometry of the thread's new rows (the peer activity lines, the owner's Approve / Decline and Steer
 * rows) against the transcript and the composer, read in the page.
 */
export const layoutFacts = (window, threadSelector = PANEL_THREAD) =>
  window.evaluate(`(() => {
    const box = (element) => { const r = element.getBoundingClientRect(); return { left: r.left, top: r.top, right: r.right, bottom: r.bottom }; };
    const thread = document.querySelector(${JSON.stringify(threadSelector)});
    const area = thread.querySelector(".discussion-transcript-area");
    const composer = thread.querySelector(".composer");
    const controls = composer.querySelector(".composer-controls");
    const rows = [".discussion-peer-activity", ".discussion-agent-requests"].flatMap((selector) => {
      const element = thread.querySelector(selector);
      if (element === null) return [];
      const outer = box(element);
      const inner = [...element.querySelectorAll("button, li, p")].filter((child) => child.checkVisibility()).map((child) => ({
        text: child.textContent.trim().slice(0, 40), box: box(child), cut: child.tagName === "BUTTON" && child.scrollWidth > child.clientWidth + 1,
      }));
      return [{ selector, box: outer, scrollsHorizontally: element.scrollWidth > element.clientWidth + 1, scrollsVertically: element.scrollHeight > element.clientHeight + 1, inner }];
    });
    const control = [...controls.children].filter((child) => child.checkVisibility()).map((child) => ({ text: child.textContent.trim().slice(0, 30), box: box(child) }));
    return { viewport: { width: innerWidth, height: innerHeight }, thread: box(thread), area: box(area), composer: box(composer),
      controls: { box: box(controls), scrollsHorizontally: controls.scrollWidth > controls.clientWidth + 1, children: control }, rows };
  })()`);

/** Fails when a new row overlaps the transcript or the composer, or anything of them is clipped by the thread or the window. */
export function assertLayout(facts, where) {
  const tolerance = 0.5;
  const problems = [];
  const sorted = [...facts.rows].sort((first, second) => first.box.top - second.box.top);
  for (const [index, row] of sorted.entries()) {
    if (row.box.top < facts.area.bottom - tolerance) problems.push(`${row.selector} (top ${row.box.top}) starts inside the transcript (bottom ${facts.area.bottom})`);
    if (row.box.bottom > facts.composer.top + tolerance) problems.push(`${row.selector} (bottom ${row.box.bottom}) overlaps the composer (top ${facts.composer.top})`);
    const next = sorted[index + 1];
    if (next !== undefined && next.box.top < row.box.bottom - tolerance) problems.push(`${row.selector} overlaps ${next.selector}`);
    if (row.scrollsHorizontally || row.scrollsVertically) problems.push(`${row.selector} clips its content (scrolls: ${JSON.stringify({ x: row.scrollsHorizontally, y: row.scrollsVertically })})`);
    for (const child of row.inner) {
      if (child.box.right > facts.thread.right + tolerance || child.box.left < facts.thread.left - tolerance) problems.push(`"${child.text}" is outside the thread (${JSON.stringify(child.box)})`);
      if (child.box.right > row.box.right + tolerance) problems.push(`"${child.text}" leaves its row (right ${child.box.right} > ${row.box.right})`);
      if (child.cut) problems.push(`the button "${child.text}" cuts its label`);
    }
  }
  if (facts.composer.bottom > facts.viewport.height + tolerance) problems.push(`the composer ends below the window (${facts.composer.bottom} > ${facts.viewport.height})`);
  if (facts.thread.right > facts.viewport.width + tolerance) problems.push(`the thread is wider than the window (${facts.thread.right} > ${facts.viewport.width})`);
  if (facts.controls.scrollsHorizontally) problems.push("the composer's control row clips its controls");
  for (const child of facts.controls.children) {
    if (child.box.right > facts.controls.box.right + tolerance) problems.push(`the composer control "${child.text}" leaves its row`);
  }
  if (problems.length > 0) throw new StepFailure(`Layout ${where}: ${problems.join("; ")}.`);
}

/** Checks `window`'s thread layout at 1200, 1000 and 800 px, ending at 1200. */
export async function assertLayoutAtWidths(window, what, screenshot = null) {
  try {
    for (const width of [1200, 1000, 800]) {
      await resize(window, width);
      // The panel and thread lay out again before they are measured.
      await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 250))))");
      const facts = await layoutFacts(window);
      console.log(`    layout ${what} at ${String(width)} px: thread ${String(Math.round(facts.thread.right - facts.thread.left))} px wide, rows ${facts.rows.map((row) => `${row.selector} ${String(Math.round(row.box.top))}-${String(Math.round(row.box.bottom))}`).join(", ")}, composer top ${String(Math.round(facts.composer.top))}`);
      if (screenshot !== null) await window.screenshot(`${screenshot}-${String(width)}`);
      assertLayout(facts, `${what} at ${String(width)} px`);
    }
  } finally {
    await resize(window, 1200);
  }
}

/** The gaps between the shown transcript's messages and the 16 px / 20 px each should have. */
export const transcriptGaps = (window, frame) =>
  window.evaluateInFrame(frame, `(() => {
    const messages = [...document.querySelectorAll(${JSON.stringify(MESSAGE)})];
    return messages.slice(1).map((entry, at) => {
      const previous = messages[at];
      const aroundAgent = entry.classList.contains("is-agent") || previous.classList.contains("is-agent");
      return { gap: entry.getBoundingClientRect().top - previous.getBoundingClientRect().bottom, expected: aroundAgent ? 20 : 16 };
    });
  })()`);

export async function assertGaps(window, who, frame = THREAD_FRAME) {
  const gaps = await transcriptGaps(window, frame);
  must(gaps.length >= 3, `${who}'s transcript holds only ${String(gaps.length + 1)} messages.`);
  console.log(`    gaps in ${who}'s transcript (px, expected): ${gaps.map((entry) => `${String(Math.round(entry.gap * 10) / 10)}/${String(entry.expected)}`).join(", ")}`);
  // A request card (SPEC-020 D6) sits under its question, so the gap after a request is the card's: one wider gap per card.
  const cards = await window.evaluate(`document.querySelectorAll(".agent-request-card").length`);
  const wrong = gaps.filter((entry) => Math.abs(entry.gap - entry.expected) > 0.5);
  const wider = wrong.filter((entry) => entry.gap > entry.expected);
  must(wrong.length - Math.min(wider.length, cards) === 0, `${who}'s message gaps differ from the design: ${JSON.stringify(wrong)}.`);
}

/** The page target of the popped-out discussion window ("Open in window"), or null while there is none. */
export async function discussionWindowTarget(connection) {
  const { targetInfos } = await connection.send("Target.getTargets");
  for (const target of targetInfos.filter((candidate) => candidate.type === "page")) {
    const { sessionId } = await connection.send("Target.attachToTarget", { targetId: target.targetId, flatten: true });
    try {
      const { result } = await connection.send(
        "Runtime.evaluate",
        { expression: `document.querySelector("main.discussion-window") !== null`, returnByValue: true },
        sessionId,
      );
      if (result.value === true) return target.targetId;
    } finally {
      await connection.send("Target.detachFromTarget", { sessionId });
    }
  }
  return null;
}

// ---------------------------------------------------------------------------------------------
// The two-app session

/**
 * Runs `body(session)` with the host's fixture specification shared and a guest app that asked to join
 * (and, with `admit`, was admitted as a Commenter with both Discussions panels pinned). The host's
 * scripted Codex holds each turn while its release file does not exist (`session.release`).
 * `session.part(title, fn)` records one part's pass or failure and lets the next run; the scenario
 * fails at the end naming every failed part, setup or teardown error, and unexpected console error of
 * the guest or the popped-out window.
 */
export async function withPeopleSession(app, scenario, body, { admit = true } = {}) {
  const host = app.window;
  const results = [];
  const note = (text) => {
    console.log(`    note: ${text}`);
  };
  const part = async (title, run) => {
    try {
      await run();
      results.push({ title, error: null });
      console.log(`    ok: ${title}`);
    } catch (error) {
      results.push({ title, error });
      console.log(`    FAILED: ${title}: ${error.message}`);
    }
  };

  await resize(host, 1200);
  await addFixtureProject(app);
  await openFixtureDocument(host, "requirements.md", "E2E-001 Reading fixture");
  await setAppearance(host, "Light");
  await enableCollaboration(host, "Alex");
  const specification = await fixtureSpecification(host);
  // Turns of the scripted Codex wait for this file while it does not exist: absent holds, present releases.
  const releaseFile = join(app.runDirectory, "release-host-agent");
  rmSync(releaseFile, { force: true });
  await installFakeProvider(app, HOST_ANSWER, { workSteps: true, releaseFile });
  const link = await startSharing(host, FIXTURE_SPECIFICATION);

  const guestApp = await launchApp(`${scenario}-guest`, join(REPOSITORY, ".build", "e2e", scenario, "guest"));
  const failures = [];
  let popout = null;
  try {
    const guest = guestApp.window;
    await resize(guest, 1200);
    await guest.waitForText("No projects", { timeout: 20_000 });
    await enableCollaboration(guest, "Anna");
    await setAppearance(guest, "Light");
    await requestJoin(guest, link);
    if (admit) {
      await admitRequest(host, guest, "Anna", "commenter");
      await guest.clickByName("Requirements", { role: "tab" });
      await guest.waitForSelector('.document-bar button[aria-label="View"]', { timeout: 20_000 });
      await showDiscussions(host);
      await showDiscussions(guest);
    }
    const needPopout = () => {
      if (popout === null) throw new StepFailure("The popped-out discussion window is not open (see the part that opens it).");
      return popout;
    };
    const session = {
      app,
      /** The guest's app (its run directory, for a fake provider of its own). */
      guestApp,
      host,
      guest,
      specification,
      part,
      note,
      needPopout,
      /** Lets the held turns of the host's agent finish (`true`) or holds the next ones (`false`). */
      release(released) {
        if (released) writeFileSync(releaseFile, "release");
        else rmSync(releaseFile, { force: true });
      },
      /** Opens the host's shown thread in its own window with the thread menu's "Open in window". */
      async openPopout() {
        await host.click(`${PANEL_THREAD} button[aria-label="Discussion actions"]`);
        await host.clickByName("Open in window", { role: "menuitem" });
        const targetId = await host.waitUntil("the discussion window to open", () => discussionWindowTarget(app.connection), { timeout: 30_000 });
        popout = await AppWindow.attach(app.connection, targetId, join(REPOSITORY, ".build", "e2e", scenario, "popout"));
        await popout.waitForSelector(`${POPOUT_THREAD} .composer textarea`, { timeout: 30_000 });
        await popout.waitForSelector(POPOUT_FRAME, { timeout: 30_000 });
        return popout;
      },
      /** Checks the popped-out thread's rows against its transcript and composer at the window's own size. */
      async popoutLayout(what, screenshot) {
        const window = needPopout();
        const facts = await layoutFacts(window, POPOUT_THREAD);
        console.log(`    layout ${what} in the popped-out window (${String(facts.viewport.width)} x ${String(facts.viewport.height)} px): rows ${facts.rows.map((row) => `${row.selector} ${String(Math.round(row.box.top))}-${String(Math.round(row.box.bottom))}`).join(", ")}, composer top ${String(Math.round(facts.composer.top))}`);
        if (screenshot !== null) await window.screenshot(screenshot);
        assertLayout(facts, `${what} in the popped-out window`);
      },
      /** Captures the popped-out window in light and in dark (the host's appearance setting drives both), ending in light. */
      async popoutShots(screenshot) {
        const window = needPopout();
        for (const appearance of ["Light", "Dark"]) {
          if ((await theme(host)) !== appearance.toLowerCase()) await setAppearance(host, appearance);
          await window.waitUntil(`the popped-out window to be ${appearance}`, async () => (await theme(window)) === appearance.toLowerCase(), { timeout: 10_000 });
          await window.screenshot(`${screenshot}-${appearance.toLowerCase()}`);
        }
        await setAppearance(host, "Light");
        await window.waitUntil("the popped-out window to be Light", async () => (await theme(window)) === "light", { timeout: 10_000 });
      },
    };
    await body(session);
  } catch (error) {
    failures.push(error);
  }

  if (popout !== null) {
    // Ctrl+W closes a discussion window; the app would otherwise quit with it open.
    try {
      await popout.press("w", { ctrl: true });
    } catch (error) {
      note(`The popped-out window did not take Ctrl+W: ${error.message}`);
    }
    const popoutErrors = popout.consoleErrors.filter((candidate) => knownConsoleError(candidate) === undefined);
    if (popoutErrors.length > 0) failures.push(new StepFailure(`Popped-out window console errors:\n  ${popoutErrors.join("\n  ")}`));
  }
  const unexpected = guestApp.consoleErrors.filter((candidate) => knownConsoleError(candidate) === undefined);
  try {
    await guestApp.quit();
  } catch (error) {
    failures.push(error);
  }

  console.log(`    parts: ${String(results.filter((entry) => entry.error === null).length)} passed, ${String(results.filter((entry) => entry.error !== null).length)} failed of ${String(results.length)}`);
  const failedParts = results.filter((entry) => entry.error !== null);
  if (failures.length === 0 && unexpected.length === 0 && failedParts.length === 0) {
    guestApp.removeRunDirectory();
    return;
  }
  if (unexpected.length > 0) failures.push(new StepFailure(`Guest console errors:\n  ${unexpected.join("\n  ")}`));
  console.log(`    guest run directory kept: ${guestApp.runDirectory}`);
  const summary = [
    ...failedParts.map((entry) => `part "${entry.title}": ${entry.error.stack ?? String(entry.error)}`),
    ...failures.map((error) => `setup or teardown: ${error.stack ?? String(error)}`),
  ];
  throw new StepFailure(`${String(summary.length)} failure(s):\n${summary.join("\n")}`);
}

/**
 * Starts the shared discussion SHARED_QUESTION with an Ask of the host's agent and opens it on both
 * sides. Without `held` the turn answers and the next turns hold again; with `held` it stays cooking.
 */
export async function openSharedDiscussion(session, { held = false } = {}) {
  const { host, guest } = session;
  session.release(!held);
  await ask(host, session.specification.id, SHARED_QUESTION);
  await openDiscussion(host, SHARED_MARK);
  await openDiscussion(guest, SHARED_MARK, 60_000);
  if (!held) {
    await waitForAnswers(host, 1);
    await waitForAnswers(guest, 1);
    session.release(false);
  }
}

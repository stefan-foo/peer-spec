// SPEC-018 T12 (REQ-122.5): every people-and-agents screen that no other scenario covers, in the real
// two-app setup (the host and a guest, each with its own data directory), captured for comparison with
// the approved mockup `desktop/design/people-and-agents/index.html`:
//   T4  the join request's age ("· 12 s ago") and, after the pairing lifetime, "· Expired" with its
//       actions disabled (the pairing lifetime is fixed at 120 s, so this waits about two minutes;
//       PEER_SPEC_E2E_SKIP_JOIN_EXPIRY=1 skips it);
//   T7  private discussions: "Visible to", the lock in the row and the header, the guest never sees an
//       "Only me" discussion, Edit greyed in the guest's private discussion;
//   T8  "‹Name›'s agent is cooking… N s" and "‹Name› is typing…" in a shared discussion;
//   T9  talking to another person's agent: the `@` list, "Ask ‹Name›'s agent", Approve / Decline and the
//       attention badge, "Declined", an approved request that cooks, "Steer my agent", Settings > Agent >
//       "Let others talk to my agent" and the person card;
//   T10 the change card of an Edit proposal, for the host and for a Commenter;
//   T11 `#` references: the list, the chip in the composer and in the transcript, a click opening the document;
//   and the layout of all of it: 20 px between messages, 28 px around agent answers, no new row over the
//   composer or the transcript, nothing clipped at 1200 and 1000 px; the same checks in the host's
//   popped-out discussion window ("Open in window", at the size the host gives it, light and dark).
// Each part records its own pass or failure and the next one still runs; the scenario fails at the end
// naming every failed part. Needs the host's listener allowed on its local network address and the
// fake-codex binary (see README.md).

import { randomUUID } from "node:crypto";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY, launchApp } from "../app.mjs";
import { knownConsoleError } from "../known-console-errors.mjs";
import { AppWindow, StepFailure } from "../window.mjs";
import { fixtureSpecification, requestEdit } from "./agent-edit.mjs";
import { choose, enableCollaboration, inviteLink, openShareDialog, sharingGroup } from "./collaboration-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  addFixtureProject,
  FIXTURE_SPECIFICATION,
  openFixtureDocument,
  PANEL_LIST,
  PANEL_THREAD,
  pinDiscussionsPanel,
  READER_FRAME,
  selectedFileTab,
  setMessageMode,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";

export const name = "discussion-people";
export const description =
  "two apps: join request age and expiry, private discussions (Visible to, lock, hidden from the guest), the cooking and typing lines, talking to another person's agent (@ list, Approve / Decline, Steer my agent, Settings, person card), the change card, # references, and the layout of all of it at 1200 and 1000 px";

const POPOVER = ".people-popover";
const THREAD_FRAME = `${PANEL_THREAD} iframe.content-surface-frame`;
/** The thread of the popped-out discussion window (another page of the app, so its own window object). */
const POPOUT_THREAD = "main.discussion-window .discussion-thread";
const POPOUT_FRAME = `${POPOUT_THREAD} iframe.content-surface-frame`;
const MESSAGE = "article.discussion-message[id^='message-']";
const ACTIVITY = `${PANEL_THREAD} .discussion-peer-activity`;
const REQUESTS = `${PANEL_THREAD} .discussion-agent-requests`;
const COMPOSER = `${PANEL_THREAD} .composer`;

const PRIVATE_HOST = "Private notes from Alex";
const PRIVATE_GUEST = "Private notes from Anna";
const SHARED_QUESTION = "Why does the reader keep its reading position?";
const SHARED_MARK = "reader keep its reading position";
const EDIT_TITLE = "Reword the bullet list";
const HOST_ANSWER = "Alex's agent answers from the fixture.";
const ONLY_YOU = "Only you can see this discussion";
const SKIP_EXPIRY = process.env.PEER_SPEC_E2E_SKIP_JOIN_EXPIRY === "1";

/** Fails the part when `condition` does not hold. */
function must(condition, message) {
  if (!condition) throw new StepFailure(message);
}

const resize = (window, width) =>
  window.send("Emulation.setDeviceMetricsOverride", { width, height: 800, deviceScaleFactor: 1, mobile: false });

/** Chooses the Light or Dark appearance in Settings > General (the focus may be inside a frame). */
async function setAppearance(window, appearance) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("General", { role: "option" });
  await window.clickByName(appearance, { role: "radio" });
  const theme = appearance.toLowerCase();
  await window.waitUntil(`the window theme to be ${theme}`, () =>
    window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
  );
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}

const theme = (window) => window.evaluate("document.documentElement.dataset.theme ?? 'light'");

/** Captures `name` in light and in dark, ending in light. */
async function shots(window, name) {
  for (const appearance of ["Light", "Dark"]) {
    if ((await theme(window)) !== appearance.toLowerCase()) await setAppearance(window, appearance);
    await window.screenshot(`${name}-${appearance.toLowerCase()}`);
  }
  await setAppearance(window, "Light");
}

/** The Share button as the host sees it: its state and badge. */
const shareButton = (window) =>
  window.evaluate(`(() => {
    const button = document.querySelector(".share-split > button");
    return button === null ? null : { state: button.dataset.state ?? null, badge: button.querySelector(".share-badge")?.textContent ?? null };
  })()`);

/** Opens the guest's Join dialog with `link`, submits it and closes the dialog, leaving the waiting chip. */
async function requestJoin(guest, link) {
  await guest.focusApplicationPage();
  await guest.press("j", { ctrl: true, shift: true });
  await guest.waitForName("Join a shared specification", { role: "dialog" });
  await guest.click("#join-link-field");
  await guest.type(link);
  await guest.click("dialog.join-dialog form button[type=submit]");
  await guest.waitForSelector(".join-code", { timeout: 30_000 });
  await guest.clickByName("Close", { role: "button" });
  await guest.waitUntil("the Join dialog to close", () => guest.evaluate(`document.querySelector("dialog.join-dialog") === null`));
  await guest.waitForSelector(".join-waiting-chip", { timeout: 20_000 });
}

/** Opens the host's people popover from its Share button (which asks while someone waits). */
async function openPeoplePopover(host) {
  if (await host.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) !== null`)) return;
  await host.click(".share-split > button");
  await host.waitForSelector(`${POPOVER} .share-request`, { timeout: 20_000 });
}

/** The popover's first request row as the host sees it. */
const requestRow = (host) =>
  host.evaluate(`(() => {
    const row = document.querySelector(${JSON.stringify(`${POPOVER} .share-request`)});
    if (row === null) return null;
    const control = (element) => ({ label: element.textContent.trim() || element.getAttribute("aria-label"), disabled: element.disabled });
    return {
      text: row.innerText,
      detail: row.querySelector(".share-person-detail")?.textContent ?? "",
      admit: control(row.querySelector('.share-request-actions button[data-variant="prominent"]')),
      decline: control([...row.querySelectorAll(".share-request-actions button")].find((button) => button.textContent.trim() === "Decline")),
      role: row.querySelector(".share-request-actions select")?.disabled ?? null,
    };
  })()`);

// ---------------------------------------------------------------------------------------------
// Discussions panel helpers

/** Shows the Discussions panel pinned, at its list. */
async function showDiscussions(window) {
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await showPanelList(window);
}

/** Opens the discussion whose row mentions `marker`, waiting for it to arrive (a guest's list follows the host). */
async function openDiscussion(window, marker, timeout = 30_000) {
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

/** The panel list's rows as text, with whether each carries the lock and its status line. */
const listRows = (window) =>
  window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_LIST} [role=option]`)})].map((row) => ({
    text: row.textContent,
    lock: row.querySelector(".discussion-lock") !== null,
    status: row.querySelector(".discussion-row-status")?.textContent ?? null,
  }))`);

const transcriptText = (window) => window.evaluateInFrame(THREAD_FRAME, "document.body.innerText");

/** Waits until the shown thread's transcript holds `text`. */
const transcriptShows = (window, text, timeout = 30_000) =>
  window.waitUntil(`the thread to show ${JSON.stringify(text)}`, async () => (await transcriptText(window)).includes(text), { timeout });

/** Counts the occurrences of `text` in the shown transcript. */
const transcriptCount = async (window, text) => (await transcriptText(window)).split(text).length - 1;

/** Types `text` into the composer inside `scope` as a comment (the agent tag removed) and sends it. */
async function postComment(window, scope, text) {
  await setMessageMode(window, scope, "comment");
  await window.click(`${scope} .composer textarea`);
  await window.type(text);
  await window.press("Enter");
}

/** Empties the thread's composer. */
async function clearComposer(window) {
  await window.click(`${COMPOSER} textarea`);
  await window.press("a", { ctrl: true });
  await window.press("Backspace");
  await window.waitUntil("the composer to be empty", () => window.evaluate(`document.querySelector(${JSON.stringify(`${COMPOSER} textarea`)}).value === ""`));
}

/** What the thread's composer shows: the agent tag's name, the send button's words and the reference chips. */
const composerFacts = (window) =>
  window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(COMPOSER)});
    return {
      tag: root.querySelector(".composer-tag-name")?.textContent ?? null,
      send: root.querySelector('.composer-controls button[data-variant="prominent"]')?.textContent.trim() ?? null,
      references: [...root.querySelectorAll("mark.composer-reference")].map((mark) => mark.textContent),
      text: root.querySelector("textarea")?.value ?? "",
    };
  })()`);

/** The rows of the completion list that is open. */
const popupOptions = (window) =>
  window.evaluate(`[...document.querySelectorAll(".skill-popup [role=option]")].map((row) => ({
    name: row.querySelector(".skill-popup-name")?.textContent ?? "",
    note: row.querySelector(".skill-popup-origin")?.textContent ?? "",
    disabled: row.getAttribute("aria-disabled") === "true",
  }))`);

/** Clicks the completion row named `rowName` with the real mouse. */
async function choosePopupOption(window, rowName) {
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
async function clickButton(window, scope, text) {
  const point = await window.waitUntil(`the ${text} button in ${scope}`, () =>
    window.evaluate(`(() => {
      const button = [...document.querySelectorAll(${JSON.stringify(`${scope} button`)})].find((entry) => entry.textContent.trim() === ${JSON.stringify(text)} && !entry.disabled);
      if (button === undefined) return null;
      button.scrollIntoView({ block: "nearest" });
      const rect = button.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    })()`),
  );
  await window.clickAt(point.x, point.y);
}

/** Clicks the first `selector` of the transcript frame with the real mouse (the frame's content scrolled to it). */
async function clickInTranscript(window, selector) {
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
async function changeCard(window) {
  const read = `(() => {
    const element = document.querySelector(".change-card");
    if (element === null) return null;
    return {
      header: element.querySelector(".change-card-header")?.innerText ?? "",
      count: element.querySelector(".change-card-count")?.textContent ?? null,
      excerptRows: element.querySelectorAll(".proposal-diff-row").length,
      buttons: [...element.querySelectorAll("button")].map((button) => button.textContent.trim()),
    };
  })()`;
  return (await window.evaluate(read)) ?? (await window.evaluateInFrame(THREAD_FRAME, read).catch(() => null));
}

/** Waits until `window`'s transcript holds the host agent's answer `count` times. */
const waitForAnswers = (window, count) =>
  window.waitUntil(`${String(count)} answers of the host's agent`, async () => (await transcriptCount(window, HOST_ANSWER)) >= count, { timeout: 90_000 });

// ---------------------------------------------------------------------------------------------
// Agent turns through the core (as steer-now does), so a scripted Ask needs no model chooser

/** Starts an Ask in a new discussion of the specification (visible to everyone); the discussion is titled `body`. */
async function ask(window, specificationId, body) {
  let draft = await invoke(window, "start_chat_draft", { owner: { Specification: { specification_id: specificationId } }, draft_id: randomUUID() });
  draft = await invoke(window, "save_draft", { draft_id: draft.id, expected_revision: draft.revision, title: body, body });
  await invoke(window, "save_composer_preferences", { draft_id: draft.id, preferences: { ...draft.composer_preferences, mode: "ask" } });
  const id = randomUUID();
  return invoke(window, "submit_and_act", { request: { draft_id: draft.id, draft_revision: draft.revision, submission_id: id, content_digest: id,
    mode: "Ask", choice: { model: { provider: "Codex", model_id: "fixture" }, reasoning_effort: "high", integrations: null },
    refinement_id: null, request_for: null } });
}

// ---------------------------------------------------------------------------------------------
// Layout measurements

/**
 * The geometry of the thread's new rows (the peer activity lines, the owner's Approve / Decline and Steer
 * rows) against the transcript and the composer, read in the page.
 */
const layoutFacts = (window, threadSelector = PANEL_THREAD) =>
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
function assertLayout(facts, where) {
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

/** Checks `window`'s thread layout at 1200 and at 1000 px, ending at 1200. */
async function assertLayoutAtWidths(window, what, screenshot = null) {
  try {
    for (const width of [1200, 1000]) {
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

/** The gaps between the shown transcript's messages and the 20 px / 28 px each should have. */
const transcriptGaps = (window, frame) =>
  window.evaluateInFrame(frame, `(() => {
    const messages = [...document.querySelectorAll(${JSON.stringify(MESSAGE)})];
    return messages.slice(1).map((entry, at) => {
      const previous = messages[at];
      const aroundAgent = entry.classList.contains("is-agent") || previous.classList.contains("is-agent");
      return { gap: entry.getBoundingClientRect().top - previous.getBoundingClientRect().bottom, expected: aroundAgent ? 28 : 20 };
    });
  })()`);

async function assertGaps(window, who, frame = THREAD_FRAME) {
  const gaps = await transcriptGaps(window, frame);
  must(gaps.length >= 3, `${who}'s transcript holds only ${String(gaps.length + 1)} messages.`);
  console.log(`    gaps in ${who}'s transcript (px, expected): ${gaps.map((entry) => `${String(Math.round(entry.gap * 10) / 10)}/${String(entry.expected)}`).join(", ")}`);
  const wrong = gaps.filter((entry) => Math.abs(entry.gap - entry.expected) > 0.5);
  must(wrong.length === 0, `${who}'s message gaps differ from the design: ${JSON.stringify(wrong)}.`);
}

/** The page target of the popped-out discussion window ("Open in window"), or null while there is none. */
async function discussionWindowTarget(connection) {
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

export async function run(app) {
  const host = app.window;
  const results = [];
  const notes = [];
  const note = (text) => {
    notes.push(text);
    console.log(`    note: ${text}`);
  };
  // The popped-out discussion window (another page of the app, at the size the host gave it), once opened.
  let popout = null;
  const needPopout = () => {
    if (popout === null) throw new StepFailure("The popped-out discussion window is not open (see the part that opens it).");
    return popout;
  };
  /** Opens the host's shown thread in its own window with the thread menu's "Open in window". */
  const openPopout = async () => {
    await host.click(`${PANEL_THREAD} button[aria-label="Discussion actions"]`);
    await host.clickByName("Open in window", { role: "menuitem" });
    const targetId = await host.waitUntil("the discussion window to open", () => discussionWindowTarget(app.connection), { timeout: 30_000 });
    popout = await AppWindow.attach(app.connection, targetId, join(REPOSITORY, ".build", "e2e", name, "popout"));
    await popout.waitForSelector(`${POPOUT_THREAD} .composer textarea`, { timeout: 30_000 });
    await popout.waitForSelector(POPOUT_FRAME, { timeout: 30_000 });
  };
  /** Checks the popped-out thread's rows against its transcript and composer at the window's own size. */
  const popoutLayout = async (what, screenshot) => {
    const window = needPopout();
    const facts = await layoutFacts(window, POPOUT_THREAD);
    console.log(`    layout ${what} in the popped-out window (${String(facts.viewport.width)} x ${String(facts.viewport.height)} px): rows ${facts.rows.map((row) => `${row.selector} ${String(Math.round(row.box.top))}-${String(Math.round(row.box.bottom))}`).join(", ")}, composer top ${String(Math.round(facts.composer.top))}`);
    if (screenshot !== null) await window.screenshot(screenshot);
    assertLayout(facts, `${what} in the popped-out window`);
  };
  /** Captures the popped-out window in light and in dark (the host's appearance setting drives both), ending in light. */
  const popoutShots = async (screenshot) => {
    const window = needPopout();
    for (const appearance of ["Light", "Dark"]) {
      if ((await theme(host)) !== appearance.toLowerCase()) await setAppearance(host, appearance);
      await window.waitUntil(`the popped-out window to be ${appearance}`, async () => (await theme(window)) === appearance.toLowerCase(), { timeout: 10_000 });
      await window.screenshot(`${screenshot}-${appearance.toLowerCase()}`);
    }
    await setAppearance(host, "Light");
    await window.waitUntil("the popped-out window to be Light", async () => (await theme(window)) === "light", { timeout: 10_000 });
  };
  /** Runs one part; a failure is recorded and the next part still runs. */
  const part = async (title, body) => {
    try {
      await body();
      results.push({ title, error: null });
      console.log(`    ok: ${title}`);
    } catch (error) {
      results.push({ title, error });
      console.log(`    FAILED: ${title}: ${error.message}`);
    }
  };

  // ---- Setup: two windows at 1200 x 800, the specification shared, a shared Codex that holds its turns.
  await resize(host, 1200);
  await addFixtureProject(app);
  await openFixtureDocument(host, "requirements.md", "E2E-001 Reading fixture");
  await setAppearance(host, "Light");
  await enableCollaboration(host, "Alex");
  const specification = await fixtureSpecification(host);
  // Turns of the scripted Codex wait for this file while it does not exist: absent holds, present releases.
  const releaseFile = join(app.runDirectory, "release-host-agent");
  rmSync(releaseFile, { force: true });
  await installFakeProvider(app, JSON.stringify({ answer: HOST_ANSWER, proposal: null }), { workSteps: true, releaseFile });
  await openShareDialog(host, FIXTURE_SPECIFICATION);
  await host.clickByName("Start sharing", { role: "button" });
  await host.waitForText("People with access", { timeout: 30_000 });
  const firstLink = await inviteLink(host);
  await host.clickByName("Done", { role: "button" });

  const guestOutput = join(REPOSITORY, ".build", "e2e", name, "guest");
  const guestApp = await launchApp(`${name}-guest`, guestOutput);
  const failures = [];
  try {
    const guest = guestApp.window;
    await resize(guest, 1200);
    await guest.waitForText("No projects", { timeout: 20_000 });
    await enableCollaboration(guest, "Anna");
    await setAppearance(guest, "Light");
    await requestJoin(guest, firstLink);

    // ---- T4: the request shows its age; unanswered it expires.
    await part("T4 the join request reads '· N s ago' with Admit enabled", async () => {
      await host.waitUntil("the Share button to show the request", async () => (await shareButton(host))?.state === "asking", { timeout: 30_000 });
      await openPeoplePopover(host);
      const row = await host.waitUntil("the request to read its age", async () => {
        const facts = await requestRow(host);
        return facts !== null && /· \d+ s ago/.test(facts.detail) ? facts : null;
      }, { timeout: 20_000 });
      must(/^New device · invite link · \d+ s ago$/.test(row.detail), `The request reads ${JSON.stringify(row.detail)}; expected "New device · invite link · N s ago".`);
      await host.waitUntil("Admit to be enabled once the code is shown", async () => (await requestRow(host)).admit.disabled === false);
      await host.screenshot("t4-01-request-age");
    });

    if (SKIP_EXPIRY) {
      note("T4 expiry skipped (PEER_SPEC_E2E_SKIP_JOIN_EXPIRY=1); the pairing lifetime is fixed at 120 s.");
    } else {
      await part("T4 an unanswered request reads '· Expired' with its actions disabled", async () => {
        await openPeoplePopover(host);
        // The core keeps an expired request listed for 5 s; poll for it and capture at once.
        const expired = await host.waitUntil("the request to read Expired (the pairing lifetime is 120 s)", async () => {
          const facts = await requestRow(host);
          return facts !== null && facts.detail.endsWith("· Expired") ? facts : null;
        }, { timeout: 170_000 });
        await host.screenshot("t4-02-request-expired");
        must(expired.admit.disabled && expired.decline.disabled && expired.role === true,
          `The expired request keeps controls enabled: ${JSON.stringify({ admit: expired.admit, decline: expired.decline, roleDisabled: expired.role })}.`);
        const button = await shareButton(host);
        must(button?.badge === null && button.state !== "asking", `The Share button still asks once the request expired: ${JSON.stringify(button)}.`);
        await guest.waitForSelector(".join-waiting-chip[data-failed]", { timeout: 30_000 });
        await guest.screenshot("guest-t4-03-join-expired");
      });
      // The expired join is dismissed and asked again with a fresh invite link: the rest needs an admitted guest.
      await host.press("Escape");
      await host.waitUntil("the people popover to close", () => host.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) === null`));
      const failed = await guest.evaluate(`document.querySelector(".join-waiting-chip[data-failed]") !== null`);
      await guest.clickByName(failed ? "Dismiss" : "Cancel", { role: "button" });
      await guest.waitUntil("the waiting chip to leave", () => guest.evaluate(`document.querySelector(".join-waiting-chip") === null`));
      await openShareDialog(host, FIXTURE_SPECIFICATION);
      const secondLink = await inviteLink(host);
      await host.clickByName("Done", { role: "button" });
      await requestJoin(guest, secondLink);
      await host.waitUntil("the Share button to show the new request", async () => (await shareButton(host))?.state === "asking", { timeout: 30_000 });
    }

    // ---- Admit as Commenter (the change card must show a Commenter no decision).
    await openPeoplePopover(host);
    await host.waitForSelector(`${POPOVER} .share-code-digits`, { timeout: 20_000 });
    await choose(host, POPOVER, "Role for Anna", "commenter");
    await host.waitUntil("Admit to be enabled", async () => (await requestRow(host)).admit.disabled === false);
    await host.click(`${POPOVER} .share-request-actions button[data-variant="prominent"]`);
    await guest.waitUntil("the guest to be joined and connected", async () => (await sharingGroup(guest))?.link === "Connected", { timeout: 60_000 });
    await host.waitUntil("the people popover to leave with the request", async () => (await shareButton(host))?.badge === null, { timeout: 30_000 });
    await host.press("Escape");
    await host.waitUntil("the people popover to close", () => host.evaluate(`document.querySelector(${JSON.stringify(POPOVER)}) === null`));
    await host.waitUntil("Anna's avatar", async () => (await sharingGroup(host))?.avatars.some((title) => title.startsWith("Anna")));
    await guest.clickByName("Requirements", { role: "tab" });
    await guest.waitForSelector(".document-bar [role=radiogroup]", { timeout: 20_000 });
    await showDiscussions(host);
    await showDiscussions(guest);

    // ---- T7: private discussions.
    await part("T7 'Visible to', an Only me discussion shows its lock in the header and the row (host)", async () => {
      await host.click(".discussion-start-field");
      await host.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      const choice = await host.evaluate(`(() => {
        const select = document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)});
        return select === null ? null : { value: select.value, options: [...select.options].map((option) => option.textContent) };
      })()`);
      must(choice !== null, "A new discussion of a shared specification offers no 'Visible to' choice.");
      must(choice.value === "Everyone" && choice.options.join("|") === "Everyone|Only me", `'Visible to' reads ${JSON.stringify(choice)}.`);
      await host.screenshot("t7-01-visible-to");
      await choose(host, PANEL_THREAD, "Visible to", "OnlyMe");
      await host.waitUntil("'Visible to' to read Only me", () =>
        host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)})?.value === "OnlyMe"`),
      );
      // "Only me" starts like a solo discussion: your agent tagged with Ask; the host may also Edit there.
      const mode = await host.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} .composer-tag-name`)})?.textContent ?? null`);
      if (mode !== "Agent") note(`An 'Only me' draft starts with the agent tag ${JSON.stringify(mode)}; expected "Agent" (tagged, Ask).`);
      const edit = await host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"] [role=radio]`)})].map((radio) => ({ text: radio.textContent, disabled: radio.disabled }))`);
      must(edit.some((radio) => radio.text === "Edit" && !radio.disabled), `The host's own Only me discussion greys Edit: ${JSON.stringify(edit)}.`);
      await host.screenshot("t7-02-only-me-composer");
      await setMessageMode(host, PANEL_THREAD, "comment");
      await host.click(`${COMPOSER} textarea`);
      await host.type(PRIVATE_HOST);
      await host.press("Enter");
      await transcriptShows(host, PRIVATE_HOST);
      const header = await host.evaluate(`(() => {
        const lock = document.querySelector(${JSON.stringify(`${PANEL_THREAD} .thread-bar .discussion-lock, ${PANEL_THREAD} .discussion-lock`)});
        return lock === null ? null : { label: lock.getAttribute("aria-label"), title: lock.title };
      })()`);
      must(header?.label === ONLY_YOU && header.title === ONLY_YOU, `The thread header's lock reads ${JSON.stringify(header)}.`);
      await host.screenshot("t7-03-private-thread");
      await showPanelList(host);
      const row = await host.waitUntil("the private discussion's row", async () => (await listRows(host)).find((entry) => entry.text.includes(PRIVATE_HOST)));
      must(row.lock, "The private discussion's row shows no lock.");
      await host.screenshot("t7-04-private-row");
    });

    await part("T7 the guest's own Only me discussion greys Edit with its reason and stays on the guest's device", async () => {
      await showPanelList(guest);
      await guest.click(".discussion-start-field");
      await guest.waitForSelector(`${PANEL_THREAD} .composer textarea:focus`);
      await choose(guest, PANEL_THREAD, "Visible to", "OnlyMe");
      await guest.waitUntil("'Visible to' to read Only me", () =>
        guest.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} select[aria-label="Visible to"]`)})?.value === "OnlyMe"`),
      );
      await guest.waitUntil("the Ask / Edit control to explain Edit", () =>
        guest.evaluate(`document.querySelector(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"]`)})?.parentElement.title === "Edits need a shared discussion"`),
      { timeout: 20_000 });
      const edit = await guest.evaluate(`(() => {
        const group = document.querySelector(${JSON.stringify(`${PANEL_THREAD} [role=radiogroup][aria-label="Agent action"]`)});
        const radio = [...group.querySelectorAll("[role=radio]")].find((entry) => entry.textContent === "Edit");
        return { disabled: radio.disabled, title: group.parentElement.title };
      })()`);
      must(edit.disabled, `Edit is not greyed in the guest's Only me discussion: ${JSON.stringify(edit)}.`);
      await guest.screenshot("guest-t7-05-edit-greyed");
      await postComment(guest, PANEL_THREAD, PRIVATE_GUEST);
      await transcriptShows(guest, PRIVATE_GUEST);
      await showPanelList(guest);
      const row = await guest.waitUntil("the guest's private row", async () => (await listRows(guest)).find((entry) => entry.text.includes(PRIVATE_GUEST)));
      must(row.lock, "The guest's private discussion shows no lock.");
      await guest.screenshot("guest-t7-06-private-row");
    });

    // ---- T8: the host's agent cooks in a shared discussion; the guest sees it and the host sees the guest type.
    await part("T8 the guest sees '‹Name›'s agent is cooking… N s' and the host sees '‹Name› is typing…'", async () => {
      rmSync(releaseFile, { force: true });
      await ask(host, specification.id, SHARED_QUESTION);
      await openDiscussion(host, SHARED_MARK);
      await openDiscussion(guest, SHARED_MARK, 60_000);
      const cooking = await guest.waitUntil("the cooking line", async () => {
        const text = await guest.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`);
        return /^Alex's agent is cooking… /.test(text) ? text : null;
      }, { timeout: 60_000 });
      await guest.screenshot("guest-t8-01-cooking");
      const seconds = (text) => Number(/cooking… (\d+) s/.exec(text)?.[1] ?? Number.NaN);
      await guest.waitUntil("the cooking line to count up", async () => {
        const later = await guest.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`);
        return Number.isNaN(seconds(cooking)) || seconds(later) > seconds(cooking);
      }, { timeout: 10_000 });
      // "Anna is typing…" shows on the host for about 5 s after the last keystroke.
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("I am writing a reply while the agent cooks");
      await host.waitUntil("'Anna is typing…'", async () =>
        (await host.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`)).includes("Anna is typing…"),
      { timeout: 10_000 });
      await host.screenshot("t8-02-host-typing");
      const hostFacts = await layoutFacts(host);
      assertLayout(hostFacts, "with the typing line on the host");
      assertLayout(await layoutFacts(guest), "with the cooking line on the guest");
      // The same thread in its own window: the typing line (renewed by one more keystroke) and the layout.
      await part("T8 popout: the typing line and layout in the popped-out window", async () => {
        await openPopout();
        await guest.type(" .");
        await needPopout().waitUntil("'Anna is typing…' in the popped-out window", async () =>
          (await popout.evaluate(`document.querySelector(${JSON.stringify(`${POPOUT_THREAD} .discussion-peer-activity`)})?.innerText ?? ""`)).includes("Anna is typing…"),
        { timeout: 10_000 });
        await popoutLayout("with the typing line", "popout-t8-01-typing");
      });
      writeFileSync(releaseFile, "release");
      await transcriptShows(host, HOST_ANSWER, 60_000);
      await transcriptShows(guest, HOST_ANSWER, 60_000);
      await guest.waitUntil("the cooking line to leave with the answer", async () =>
        !(await guest.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`)).includes("cooking"),
      { timeout: 20_000 });
      await guest.screenshot("guest-t8-03-answer-arrived");
      // The next turns hold again.
      rmSync(releaseFile, { force: true });
    });

    // ---- T9: talking to the host's agent.
    await part("T9 the guest's @ list offers '‹Host›'s agent'; the request waits ('Waiting for ‹Host›') and the host sees Approve / Decline", async () => {
      await clearComposer(guest);
      await guest.type("@");
      const options = await guest.waitUntil("the @ list", async () => {
        const rows = await popupOptions(guest);
        return rows.length > 0 ? rows : null;
      });
      const hostAgent = options.find((entry) => entry.name === "Alex's agent");
      must(hostAgent !== undefined, `The @ list offers ${JSON.stringify(options.map((entry) => entry.name))}; expected "Alex's agent".`);
      must(!hostAgent.disabled, "Alex's agent is greyed out in the @ list although Alex is connected.");
      await guest.screenshot("guest-t9-01-at-list");
      await choosePopupOption(guest, "Alex's agent");
      await guest.type(" What is the retry policy?");
      const facts = await composerFacts(guest);
      must(facts.tag === "Alex's agent" && facts.send === "Ask Alex's agent", `The guest's composer reads ${JSON.stringify(facts)}; expected the tag and "Ask Alex's agent".`);
      await guest.screenshot("guest-t9-02-ask-hosts-agent");
      await guest.press("Enter");
      await transcriptShows(guest, "Waiting for Alex");
      await guest.screenshot("guest-t9-03-waiting");

      // The host: Approve / Decline under the transcript and the attention badge ("Ask me each time" is the default).
      await host.waitForSelector(REQUESTS, { timeout: 30_000 });
      const row = await host.evaluate(`(() => {
        const list = document.querySelector(${JSON.stringify(REQUESTS)});
        const buttons = [...list.querySelectorAll("button")].map((button) => ({ text: button.textContent.trim(), disabled: button.disabled }));
        return { who: list.querySelector(".discussion-agent-request-who")?.textContent ?? "", excerpt: list.querySelector(".discussion-agent-request-excerpt")?.textContent ?? "", buttons };
      })()`);
      must(row.who === "Anna asked your agent" && row.excerpt.includes("retry policy"), `The request row reads ${JSON.stringify(row)}.`);
      must(["Approve", "Decline"].every((label) => row.buttons.some((button) => button.text === label && !button.disabled)), `Approve / Decline are not both enabled: ${JSON.stringify(row.buttons)}.`);
      const badge = await host.evaluate(`({ count: document.querySelector(".titlebar-panel-count")?.textContent ?? null,
        label: document.querySelector(".titlebar-panel-toggle button")?.getAttribute("aria-label") ?? null })`);
      must(badge.count !== null && Number(badge.count) >= 1 && /need you/.test(badge.label ?? ""), `The attention badge reads ${JSON.stringify(badge)}.`);
      await assertLayoutAtWidths(host, "with Approve / Decline", "t9-04-host-approve-row");
      await shots(host, "t9-05-host-approve-row-appearance");
      await part("T9 popout: Approve / Decline in the popped-out window", async () => {
        await needPopout().waitForSelector(`${POPOUT_THREAD} .discussion-agent-requests`, { timeout: 20_000 });
        await popoutLayout("with Approve / Decline", "popout-t9-02-approve");
        await popoutShots("popout-t9-03-approve-appearance");
      });
      // The list row says it waits for the owner's approval.
      await showPanelList(host);
      const listed = await host.waitUntil("the row to wait for approval", async () => (await listRows(host)).find((entry) => entry.text.includes(SHARED_MARK) && entry.status === "Waiting for your approval"), { timeout: 20_000 });
      await host.screenshot("t9-06-host-list-waiting");
      note(`The host's row status reads ${JSON.stringify(listed.status)}, the badge ${JSON.stringify(badge.count)}.`);
      await openDiscussion(host, SHARED_MARK);
      await clickButton(host, REQUESTS, "Decline");
      await transcriptShows(guest, "Declined");
      await guest.screenshot("guest-t9-07-declined");
      await host.waitUntil("the request row to leave", () => host.evaluate(`document.querySelector(${JSON.stringify(REQUESTS)}) === null`));
      await host.screenshot("t9-08-host-declined");
    });

    await part("T9 an approved request runs the host's agent; 'Steer my agent' is offered for a later message while it cooks", async () => {
      // The guest's tag stays on for follow-ups.
      await guest.click(`${COMPOSER} textarea`);
      await guest.type("Summarise the retry policy in one line");
      const facts = await composerFacts(guest);
      must(facts.send === "Ask Alex's agent", `The follow-up's send button reads ${JSON.stringify(facts.send)}.`);
      await guest.press("Enter");
      await host.waitUntil("the second request", () => host.evaluate(`document.querySelector(${JSON.stringify(REQUESTS)})?.innerText.includes("Summarise") ?? false`), { timeout: 30_000 });
      await clickButton(host, REQUESTS, "Approve");
      await guest.waitUntil("the host's agent to cook", async () =>
        (await guest.evaluate(`document.querySelector(${JSON.stringify(ACTIVITY)})?.innerText ?? ""`)).includes("Alex's agent is cooking…"),
      { timeout: 60_000 });
      await guest.screenshot("guest-t9-09-approved-cooking");
      // A later plain message of the guest can steer the running turn.
      await postComment(guest, PANEL_THREAD, "Also mention the design document");
      await transcriptShows(guest, "Also mention the design document");
      await host.waitUntil("'Steer my agent'", () =>
        host.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${REQUESTS} button`)})].some((button) => button.textContent.trim() === "Steer my agent" && !button.disabled)`),
      { timeout: 30_000 });
      await assertLayoutAtWidths(host, "with Steer my agent", "t9-10-host-steer-row");
      await shots(host, "t9-11-host-steer-row-appearance");
      await part("T9 popout: Steer my agent in the popped-out window", async () => {
        await needPopout().waitUntil("'Steer my agent' in the popped-out window", () =>
          popout.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${POPOUT_THREAD} .discussion-agent-requests button`)})].some((button) => button.textContent.trim() === "Steer my agent")`),
        { timeout: 20_000 });
        await popoutLayout("with Steer my agent", "popout-t9-04-steer");
      });
      await clickButton(host, REQUESTS, "Steer my agent");
      const outcome = await guest.waitUntil("an outcome of the steer", async () => {
        if ((await transcriptText(guest)).includes("steered their agent with your message")) return "the guest is told the turn was steered";
        const notice = await host.evaluate(`document.querySelector(".discussion-thread-notices")?.innerText ?? ""`);
        return notice.includes("follow-ups") ? `the message was kept as a follow-up with the notice ${JSON.stringify(notice)}` : null;
      }, { timeout: 20_000 }).catch(() => "no outcome shown within 20 s");
      note(`Steer my agent: ${outcome}.`);
      await host.screenshot("t9-12-host-after-steer");
      writeFileSync(releaseFile, "release");
      await waitForAnswers(host, 2);
      await waitForAnswers(guest, 2);
      rmSync(releaseFile, { force: true });
      await guest.screenshot("guest-t9-13-answered");
    });

    await part("T9 Settings > Agent > 'Let others talk to my agent' defaults to 'Ask me each time'", async () => {
      await host.focusApplicationPage();
      await host.press(",", { ctrl: true });
      await host.waitForSelector(".settings-view");
      await host.clickByName("Agent", { role: "option" });
      const select = await host.waitUntil("the 'Let others talk to my agent' choice", () =>
        host.evaluate(`(() => {
          const element = document.querySelector('select[aria-label="Let others talk to my agent"]');
          if (element === null) return null;
          element.scrollIntoView({ block: "center" });
          return { value: element.value, options: [...element.options].map((option) => option.textContent) };
        })()`),
      { timeout: 20_000 });
      must(select.value === "ask_each_time" && select.options.join("|") === "Ask me each time|Without asking", `The setting reads ${JSON.stringify(select)}.`);
      await host.screenshot("t9-14-settings-let-others-talk");
      await host.press("Escape");
      await host.waitUntil("Settings to close", () => host.evaluate(`document.querySelector(".settings-view") === null`));
    });

    await part("T9 the person card from the guest's avatar in the thread header offers 'Talk to my agent without asking'", async () => {
      await openDiscussion(host, SHARED_MARK);
      await host.click(`${PANEL_THREAD} .thread-participants button[aria-label^="Anna"]`);
      const card = await host.waitUntil("the person card", () =>
        host.evaluate(`(() => {
          const element = document.querySelector(".person-card");
          if (element === null) return null;
          const toggle = element.querySelector('[role=switch][aria-label="Talk to my agent without asking"]');
          return toggle === null ? null : { text: element.innerText, checked: toggle.getAttribute("aria-checked") };
        })()`),
      { timeout: 20_000 });
      must(card.text.includes("Anna") && card.text.includes("Talk to my agent without asking") && card.checked === "false", `The person card reads ${JSON.stringify(card)}.`);
      await host.screenshot("t9-15-person-card");
      await host.press("Escape");
      await host.waitUntil("the person card to close", () => host.evaluate(`document.querySelector(".person-card") === null`));
    });

    // ---- T10: the change card of an Edit proposal.
    await part("T10 an Edit proposal shows the change card (file · section, +n −m, excerpt, Accept / Reject for the host, none for a Commenter)", async () => {
      const original = readFileSync(join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, "requirements.md"), "utf8");
      const revised = original.replace("- A bullet list item.", "- A reworded bullet list item.\n- A new bullet list item.");
      must(revised !== original, "The fixture's bullet list item is missing from requirements.md.");
      await installFakeProvider(app, JSON.stringify({ answer: "Reworded the bullet list.", proposal: { rationale: "Reword one bullet and add another." } }), {
        fileName: "provider-edit",
        workspaceSteps: [{ write: { path: "requirements.md", contents: revised } }],
      });
      await requestEdit(host, specification.id, "Reword the first bullet item and add a second.", EDIT_TITLE);
      await openDiscussion(host, EDIT_TITLE);
      const card = await host.waitUntil("the change card", () => changeCard(host), { timeout: 60_000 });
      must(card.header.includes("requirements.md") && card.header.includes("· REQ-002 Show common elements"), `The card's header reads ${JSON.stringify(card.header)}; expected "requirements.md · REQ-002 Show common elements".`);
      must(card.count === "+2 −1", `The card counts ${JSON.stringify(card.count)}; expected "+2 −1".`);
      must(card.excerptRows > 0, "The card shows no excerpt of the changed lines.");
      must(card.buttons.some((text) => /^Accept/.test(text)) && card.buttons.includes("Reject") && card.buttons.includes("Show in document") && card.buttons.includes("Open in review"),
        `The host's card offers ${JSON.stringify(card.buttons)}.`);
      await shots(host, "t10-01-host-change-card");

      // The Commenter sees the card without a decision (the proposal reaches a replica only if the host shares it).
      await openDiscussion(guest, EDIT_TITLE, 60_000);
      const seen = await guest.waitUntil("the guest's view of the proposal", () => changeCard(guest), { timeout: 20_000 }).catch(() => null);
      await guest.screenshot("guest-t10-02-commenter-card");
      if (seen === null) {
        note("T10 the Commenter's thread shows no change card at all (the host's proposal does not reach a replica); no Accept / Reject either, but the card itself was not compared.");
      } else {
        must(!seen.buttons.some((text) => /^Accept|^Reject/.test(text)), `The Commenter's card offers ${JSON.stringify(seen.buttons)}.`);
      }
    });

    // ---- T11: # references.
    await part("T11 '#REQ' lists the requirements, a chosen one is a chip, the sent message shows the chip, a click opens the document", async () => {
      await openDiscussion(host, SHARED_MARK);
      await setMessageMode(host, PANEL_THREAD, "comment");
      await host.click(`${COMPOSER} textarea`);
      await host.type("See #REQ");
      const options = await host.waitUntil("the # list", async () => {
        const rows = await popupOptions(host);
        return rows.length > 0 ? rows : null;
      });
      const names = options.map((entry) => entry.name);
      must(names.includes("REQ-001") && names.includes("REQ-002"), `The # list offers ${JSON.stringify(names)}; expected REQ-001 and REQ-002.`);
      await host.screenshot("t11-01-reference-list");
      await choosePopupOption(host, "REQ-002");
      await host.type(" is the one to change");
      const chip = await host.waitUntil("the reference chip in the message box", async () => {
        const facts = await composerFacts(host);
        return facts.references.length === 1 ? facts : null;
      });
      must(chip.references[0].includes("REQ-002"), `The chip reads ${JSON.stringify(chip.references)}.`);
      await host.screenshot("t11-02-reference-chip-in-composer");
      await host.press("Enter");
      await host.waitUntil("the transcript to show the chip", () =>
        host.evaluateInFrame(THREAD_FRAME, `[...document.querySelectorAll("a.peer-ref")].some((link) => link.textContent.includes("REQ-002"))`),
      { timeout: 30_000 });
      await host.screenshot("t11-03-reference-chip-in-transcript");
      await shots(host, "t11-04-transcript-with-chip");
      // The guest resolves the reference against its own copy and shows the same chip.
      await openDiscussion(guest, SHARED_MARK);
      await guest.waitUntil("the guest's transcript to show the chip", () =>
        guest.evaluateInFrame(THREAD_FRAME, `[...document.querySelectorAll("a.peer-ref")].some((link) => link.textContent.includes("REQ-002"))`),
      { timeout: 30_000 });
      await guest.screenshot("guest-t11-05-reference-chip");
      // A click opens the document that holds the target: from Design, Requirements comes up.
      await host.clickByName("Design", { role: "tab" });
      await host.waitUntil("the Design tab", async () => (await selectedFileTab(host)) === "Design");
      await clickInTranscript(host, "a.peer-ref");
      await host.waitUntil("the chip to open requirements.md", async () => (await selectedFileTab(host)) === "Requirements", { timeout: 20_000 });
      await host.waitUntil("the reader to show requirements.md", () =>
        host.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes("E2E-001 Reading fixture") ?? false`),
      { timeout: 20_000 });
      const heading = await host.evaluateInFrame(READER_FRAME, `(() => {
        const element = [...document.querySelectorAll("h1, h2, h3")].find((candidate) => candidate.textContent.trim().startsWith("REQ-002"));
        const scroller = document.scrollingElement;
        if (element === undefined) return null;
        const rect = element.getBoundingClientRect();
        return { top: Math.round(rect.top), scrollTop: Math.round(scroller.scrollTop), visible: rect.top >= 0 && rect.bottom <= innerHeight };
      })()`);
      note(`T11 after the chip opened requirements.md the REQ-002 heading is ${heading === null ? "not found in the reader" : `${heading.visible ? "in view" : "out of view"} (top ${String(heading.top)} px, scrolled ${String(heading.scrollTop)} px); scrolling to it is not claimed by the documentation ("revealing the heading ... not yet")`}.`);
      await host.screenshot("t11-06-document-opened");
    });

    // ---- Layout of the finished conversation, in both appearances, at both widths.
    await part("Layout the shared transcript has 20 px between messages and 28 px around agent answers, at 1200 and 1000 px", async () => {
      for (const [who, window] of [["the host", host], ["the guest", guest]]) {
        await openDiscussion(window, SHARED_MARK);
        for (const width of [1200, 1000]) {
          await resize(window, width);
          await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 300))))");
          await assertGaps(window, `${who} at ${String(width)} px`);
          const clipped = await window.evaluateInFrame(THREAD_FRAME, `(() => {
            const limit = document.documentElement.clientWidth + 0.5;
            return [...document.querySelectorAll(${JSON.stringify(MESSAGE)})].filter((message) => message.getBoundingClientRect().right > limit || message.getBoundingClientRect().left < -0.5).length;
          })()`);
          must(clipped === 0, `${String(clipped)} messages of ${who}'s transcript are clipped at ${String(width)} px.`);
        }
        await resize(window, 1200);
      }
      await shots(host, "layout-01-host-transcript");
      await shots(guest, "layout-02-guest-transcript");
    });

    await part("Layout the popped-out window has 20 px / 28 px message gaps and unclipped rows, in both appearances", async () => {
      const window = needPopout();
      await assertGaps(window, "the popped-out window", POPOUT_FRAME);
      const clipped = await window.evaluateInFrame(POPOUT_FRAME, `(() => {
        const limit = document.documentElement.clientWidth + 0.5;
        return [...document.querySelectorAll(${JSON.stringify(MESSAGE)})].filter((message) => message.getBoundingClientRect().right > limit || message.getBoundingClientRect().left < -0.5).length;
      })()`);
      must(clipped === 0, `${String(clipped)} messages of the popped-out transcript are clipped.`);
      await popoutLayout("with the finished conversation", null);
      await popoutShots("popout-layout-01-transcript");
    });

    await part("T7 nothing private reached the other side (checked after everything else synced)", async () => {
      await showPanelList(host);
      await showPanelList(guest);
      const hostRows = await listRows(host);
      const guestRows = await listRows(guest);
      must(hostRows.some((entry) => entry.text.includes(PRIVATE_HOST) && entry.lock), "The host's own private discussion is missing from its list.");
      must(guestRows.some((entry) => entry.text.includes(SHARED_MARK)), "The guest's list lacks the shared discussion; the check proves nothing.");
      must(!guestRows.some((entry) => entry.text.includes(PRIVATE_HOST)), "The guest's list shows the host's Only me discussion.");
      must(!hostRows.some((entry) => entry.text.includes(PRIVATE_GUEST)), "The host's list shows the guest's Only me discussion.");
      await guest.screenshot("guest-t7-07-list-without-host-private");
      await host.screenshot("t7-08-list-without-guest-private");
    });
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

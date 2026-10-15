// Steps on the fixture project (`scripts/e2e/fixtures/reading-project`) that several scenarios share.

import { StepFailure } from "../window.mjs";

/** The name the scenarios give the fixture project in the sidebar. */
export const FIXTURE_PROJECT_NAME = "Reading fixture";
/** The fixture specification's title, from the first heading of its requirements. */
export const FIXTURE_SPECIFICATION = "E2E-001-reading-fixture";

/**
 * Adds the launched app's fixture project through the Add project dialog: the name, the folder
 * typed as an absolute path (the native folder dialog cannot be driven), Trust, then Add.
 */
export async function addFixtureProject(app) {
  const { window } = app;
  // The empty state appears once the catalog is read; a click before that can be lost.
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.clickByName("Add project…", { role: "button" });
  await window.waitForName("Add project", { role: "dialog" });
  await window.click(".add-project-dialog input[type=text]:not([placeholder])");
  await window.type(FIXTURE_PROJECT_NAME);
  await window.click('.add-project-dialog input[placeholder="Choose a folder"]');
  await window.type(app.projectDirectory);
  await window.clickByName("Trust", { role: "radio" });
  await window.clickByName("Add", { role: "button" });
  await window.waitForName(FIXTURE_PROJECT_NAME, { role: "treeitem", timeout: 30_000 });
  // The footer reads `Git…` until the first repository read lands (about 1–2 s), then the branch.
  await window.waitForName(`Git branches and worktrees for ${FIXTURE_PROJECT_NAME}, main`, { role: "button", timeout: 20_000 });
}

/** The document bar's tabs: the conventional documents' quick tabs, then the Documents pop-up ("More" while a quick tab is shown). */
export const FIXTURE_FILE_TABS = ["Requirements", "Design", "Tasks", "More"];

/** The label of the document tabs' selected tab, or null while none is selected. */
export function selectedFileTab(window) {
  return window.evaluate(`document.querySelector('.file-strip [role="tab"][aria-selected="true"]')?.textContent ?? null`);
}

/**
 * What the title bar and the document bar hold, read in the page: the breadcrumb's text, whether
 * the specification switcher and the document bar are drawn, and the labels of the title bar's buttons.
 */
export function titleBarContents(window) {
  return window.evaluate(`(() => {
    const bar = document.querySelector(".titlebar-content");
    return {
      location: bar.querySelector(".titlebar-crumb")?.textContent ?? null,
      switcher: bar.querySelector(".titlebar-crumb-specification") !== null,
      documentBar: document.querySelector(".document-bar") !== null,
      buttons: [...bar.querySelectorAll("button")].map((button) => button.getAttribute("aria-label")),
    };
  })()`);
}

/** Fails unless the title bar names Home and there is no switcher or document bar, as on Home. */
export function assertHomeTitleBar(contents) {
  if (contents.location !== "Home") {
    throw new StepFailure(`The title bar's breadcrumb reads ${JSON.stringify(contents.location)}; expected "Home".`);
  }
  const tools = ["switcher", "documentBar"].filter((tool) => contents[tool]);
  if (tools.length > 0) {
    throw new StepFailure(`Home's title bar draws specification tools: ${tools.join(", ")} (buttons: ${contents.buttons.join(", ")}).`);
  }
}

/** The reader's content surface: the sandboxed frame of the shared renderer. */
export const READER_FRAME = "iframe.content-surface-frame";

/**
 * Opens `document` (a conventional file name such as requirements.md, shown as a quick tab named
 * "Requirements") of the fixture specification and waits until the reader's content surface shows
 * `heading`, its first heading. The navigator lists no documents (SPEC-015 REQ-087.3): the
 * specification is selected in the tree and the document chosen in the title bar's file strip.
 */
export async function openFixtureDocument(window, document, heading) {
  await window.clickByName(FIXTURE_SPECIFICATION, { role: "treeitem" });
  const tab = document.replace(/.md$/, "").replace(/^./, (letter) => letter.toUpperCase());
  await window.waitUntil(`the ${tab} tab`, async () => (await selectedFileTab(window)) !== null, { timeout: 20_000 });
  if ((await selectedFileTab(window)) !== tab) await window.clickByName(tab, { role: "tab" });
  await window.waitUntil(
    `the reader to show ${JSON.stringify(heading)}`,
    () => window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes(${JSON.stringify(heading)}) ?? false`),
    { timeout: 20_000 },
  );
}

/** The floating composer that pointing at a target opens (SPEC-015 REQ-090.4). */
export const POINTED_COMPOSER = ".comment-composer";

/**
 * Comment anywhere (SPEC-015 REQ-090): with focus in the reader frame, presses `key` (c, a or e)
 * to enter that pointer mode, moves the real mouse over `word` (its first whole occurrence in the
 * first paragraph), waits for the target box to box it, and clicks it. Returns once the floating
 * composer is open.
 */
export async function pointAtWord(window, key, word) {
  const modes = { c: "comment", a: "ask", e: "edit" };
  // A click on the first heading puts keyboard focus in the frame without choosing anything.
  const heading = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { x: rect.left + 80, y: rect.top + 40 };
  })()`);
  await window.clickAt(heading.x, heading.y);
  await window.press(key);
  await window.waitUntil(`the reader to enter ${modes[key]} pointer mode`, () =>
    window.evaluateInFrame(READER_FRAME, `document.documentElement.dataset.pointerMode === ${JSON.stringify(modes[key])}`),
  );
  const box = await window.evaluateInFrame(READER_FRAME, `(() => {
    const paragraph = document.querySelector("#document p");
    const walker = document.createTreeWalker(paragraph, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const match = [...node.data.matchAll(/[A-Za-z]+/g)].find((candidate) => candidate[0] === ${JSON.stringify(word)});
      if (match === undefined) continue;
      const range = document.createRange();
      range.setStart(node, match.index);
      range.setEnd(node, match.index + ${JSON.stringify(word)}.length);
      const rect = range.getBoundingClientRect();
      return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
    }
    return null;
  })()`);
  if (box === null) throw new StepFailure(`The first paragraph has no word ${JSON.stringify(word)}.`);
  const frame = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { x: rect.left, y: rect.top };
  })()`);
  await window.hoverAt(frame.x + box.x, frame.y + box.y);
  await window.waitUntil(`the target box to box ${JSON.stringify(word)}`, () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector(".pointer-target-box.pointer-target-visible")?.dataset.kind === "text"`),
  );
  await window.clickAt(frame.x + box.x, frame.y + box.y);
  await window.waitForSelector(`${POINTED_COMPOSER} .composer textarea`);
}

/** The Discussions panel (SPEC-015 DD-01) and its toggle in the title bar. */
export const PANEL = "#shell-panel";
export const PANEL_TOGGLE = ".titlebar-content .titlebar-panel-toggle button";
/** The panel's list, laid out (hidden) under an open thread. */
export const PANEL_LIST = `${PANEL} .discussions-panel-list`;
/** The thread the panel drilled into. */
export const PANEL_THREAD = `${PANEL} .discussions-panel-thread`;

/** How the panel is drawn: `column`, `overlay` or `hidden`. */
export function panelState(window) {
  return window.evaluate(`document.querySelector(${JSON.stringify(PANEL)})?.dataset.state ?? null`);
}

/** Shows the Discussions panel (its saved state may already show it) and waits until it is drawn (an open thread hides its header). */
export async function showDiscussionsPanel(window) {
  if ((await panelState(window)) === "hidden") await window.click(PANEL_TOGGLE);
  await window.waitUntil("the Discussions panel to be shown", async () => (await panelState(window)) !== "hidden");
  await window.waitForSelector(`${PANEL} .discussions-panel`);
}

/**
 * Pins the shown Discussions panel beside the document (a new data directory starts with it
 * floating) and waits until it is a column.
 */
export async function pinDiscussionsPanel(window) {
  if ((await panelState(window)) === "overlay") await window.clickByName("Pin panel", { role: "button" });
  await window.waitUntil("the Discussions panel to be pinned", async () => (await panelState(window)) === "column");
}

/** Returns the panel to its list when it shows a thread. */
export async function showPanelList(window) {
  const inThread = await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) !== null`);
  if (inThread) await window.clickByName("Back to list", { role: "button" });
  await window.waitUntil("the panel's list", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) === null`),
  );
}

/** The labels of the composer's Ask / Edit control, by the mode the core knows (Edit is the agent mode). */
const ACTION_LABELS = { ask: "Ask", agent: "Edit" };

/** The words of the composer's Send button (SPEC-018 REQ-114.7a): by the tag, and for a new discussion. */
export const SEND_LABELS = ["Send", "Start", "Ask agent", "Edit with agent", "Start with agent"];

const actionRadios = (scope) => `${scope} [role="radiogroup"][aria-label="Agent action"] [role="radio"]`;

/**
 * The mode (comment, ask or agent) the composer inside `scope` holds, read from its agent tag: no chip
 * is `comment`; the chip with the Ask / Edit segment chosen is `ask` / `agent`. Null when the scope has
 * no agent tag bar (neither the chip nor the "@ Agent" button).
 */
export function messageMode(window, scope) {
  return window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(scope)});
    if (root === null) return null;
    const tagged = root.querySelector(".composer-tag") !== null;
    const untagged = [...root.querySelectorAll("button")].some((button) => button.textContent.trim() === "@ Agent");
    if (!tagged && !untagged) return null;
    if (!tagged) return "comment";
    const checked = root.querySelector('[role="radiogroup"][aria-label="Agent action"] [role="radio"][aria-checked="true"]');
    return checked?.textContent === "Edit" ? "agent" : "ask";
  })()`);
}

/**
 * Puts the composer inside `scope` into `mode` through its agent tag controls: comment removes the tag
 * (the chip's ✕); ask and agent tag your agent ("@ Agent") and choose the Ask or Edit segment.
 */
export async function setMessageMode(window, scope, mode) {
  if (mode !== "comment" && !(mode in ACTION_LABELS)) throw new StepFailure(`Unknown message mode ${mode}.`);
  const current = await messageMode(window, scope);
  if (current === null) throw new StepFailure(`No agent tag controls in ${scope}.`);
  if (current === mode) return;
  if (mode === "comment") {
    await window.click(`${scope} button[aria-label="Remove agent tag"]`);
  } else {
    if (current === "comment") {
      const tagged = await window.evaluate(`(() => {
        const button = [...document.querySelector(${JSON.stringify(scope)}).querySelectorAll("button")]
          .find((entry) => entry.textContent.trim() === "@ Agent");
        if (button === undefined) return false;
        button.click();
        return true;
      })()`);
      if (!tagged) throw new StepFailure(`No "@ Agent" button in ${scope}.`);
      await window.waitUntil(`the agent tag in ${scope}`, async () => (await messageMode(window, scope)) !== "comment");
    }
    const done = await window.evaluate(`(() => {
      const radio = [...document.querySelectorAll(${JSON.stringify(actionRadios(scope))})]
        .find((entry) => entry.textContent === ${JSON.stringify(ACTION_LABELS[mode])});
      if (radio === undefined) return false;
      radio.click();
      return true;
    })()`);
    if (!done) throw new StepFailure(`No ${ACTION_LABELS[mode]} segment of the Agent action control in ${scope}.`);
  }
  await window.waitUntil(`the composer in ${scope} to be in ${mode}`, async () => (await messageMode(window, scope)) === mode);
}

/** The composer's Send button inside `scope` as the user sees it ({ label, disabled }); null when it has none. */
export function sendButton(window, scope) {
  return window.evaluate(`(() => {
    const labels = ${JSON.stringify(SEND_LABELS)};
    const root = document.querySelector(${JSON.stringify(scope)});
    const button = [...(root?.querySelectorAll('button[data-variant="prominent"]') ?? [])]
      .find((entry) => labels.includes(entry.textContent.trim()));
    return button === undefined ? null : { label: button.textContent.trim(), disabled: button.disabled };
  })()`);
}

/** Clicks the composer's enabled Send button inside `scope`. */
export async function clickSend(window, scope) {
  await window.waitUntil(`Send to be available in ${scope}`, async () => (await sendButton(window, scope))?.disabled === false);
  await window.evaluate(`(() => {
    const labels = ${JSON.stringify(SEND_LABELS)};
    [...document.querySelector(${JSON.stringify(scope)}).querySelectorAll('button[data-variant="prominent"]')]
      .find((entry) => labels.includes(entry.textContent.trim())).click();
  })()`);
}

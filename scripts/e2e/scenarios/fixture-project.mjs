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
 * Comment anywhere (SPEC-015 REQ-090, SPEC-020 D3): with focus in the reader frame, presses `key`
 * (c for Chat, a for Your agent) to enter that pointer mode, moves the real mouse over `word` (its first whole occurrence in the
 * first paragraph), waits for the target box to box it, and clicks it. Returns once the floating
 * composer is open.
 */
export async function pointAtWord(window, key, word) {
  const modes = { c: "chat", a: "own_agent" };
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
 * Waits until the shown Discussions panel is a column beside the document. The panel has no pin:
 * it sits beside the document whenever the window is wide enough (SPEC-035 N7), which the default
 * 1200 px window is.
 */
export async function pinDiscussionsPanel(window) {
  await window.waitUntil("the Discussions panel to be beside the document", async () => (await panelState(window)) === "column");
}

/** The document bar's View menu button: where Read and Source are chosen (SPEC-035 N3). */
export const VIEW_BUTTON = '.document-bar button[aria-label="View"]';

/** Opens the View menu, runs `read` on its entries (label and checked state) in the page, and closes it. */
async function inViewMenu(window, read) {
  await window.click(VIEW_BUTTON);
  await window.waitForSelector(".ps-menu");
  const result = await window.evaluate(read);
  return result;
}

/** Chooses Read or Source in the View menu. */
export async function setReadingMode(window, mode) {
  await inViewMenu(
    window,
    `[...document.querySelectorAll(".ps-menu-item")].find((item) => item.querySelector(".ps-menu-label")?.textContent === ${JSON.stringify(mode)})?.click()`,
  );
  await window.waitUntil("the View menu to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
}

/** The reading mode the View menu checks: "Read", "Source" or `null`. */
export async function readingMode(window) {
  const checked = await inViewMenu(
    window,
    `[...document.querySelectorAll(".ps-menu-item")].find((item) => item.getAttribute("aria-checked") === "true")?.querySelector(".ps-menu-label")?.textContent ?? null`,
  );
  await window.press("Escape");
  await window.waitUntil("the View menu to close", () => window.evaluate(`document.querySelector(".ps-menu") === null`));
  return checked;
}

/** Opens the Details disclosure of the selected provider on Settings > Providers (program, models, cost, limits, options, protection). */
export async function openProviderDetails(window) {
  const details = ".settings-view .provider-details details.provider-more";
  await window.waitForSelector(`${details} > summary`);
  if (!(await window.evaluate(`document.querySelector(${JSON.stringify(details)}).open`))) await window.click(`${details} > summary`);
  await window.waitUntil("the provider's Details to open", () => window.evaluate(`document.querySelector(${JSON.stringify(details)}).open`));
}

/** Returns the panel to its list when it shows a thread. */
export async function showPanelList(window) {
  const inThread = await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) !== null`);
  if (inThread) {
    // An expanded thread has the list beside it, so no Back: Escape returns to the list there.
    const hasBack = await window.evaluate(
      `document.querySelector(${JSON.stringify(PANEL_THREAD)} + ' button[aria-label="Back to list"]') !== null`,
    );
    if (hasBack) await window.clickByName("Back to list", { role: "button" });
    else await window.press("Escape");
  }
  await window.waitUntil("the panel's list", () =>
    window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) === null`),
  );
}

/** What the To chip calls Chat: "Note" while only you read the discussion (SPEC-020 D1). */
const CHAT_NAMES = ["Chat", "Note"];
/** The composer's To chip (SPEC-020 D1) and the menu it opens. */
export const TO_CHIP = ".composer-to-chip";
const TO_MENU = '[role="menu"][aria-label="Send to"]';

/**
 * Who the composer inside `scope` sends to, read from its To chip: `chat` (Chat or Note),
 * `own_agent` (Your agent) or `person_agent` (another person's agent). Null when the scope has no
 * To chip (a start composer has none).
 */
export function recipient(window, scope) {
  return window.evaluate(`(() => {
    const name = document.querySelector(${JSON.stringify(scope)})?.querySelector(${JSON.stringify(`${TO_CHIP} .composer-chip-name`)})?.textContent.trim();
    if (name === undefined) return null;
    if (${JSON.stringify(CHAT_NAMES)}.includes(name)) return "chat";
    return name === "Your agent" ? "own_agent" : "person_agent";
  })()`);
}

/**
 * Puts the composer inside `scope` on `to` (`chat` or `own_agent`) through its To chip menu. Does
 * nothing when it is already there.
 */
export async function setRecipient(window, scope, to) {
  if (to !== "chat" && to !== "own_agent") throw new StepFailure(`Unknown recipient ${to}.`);
  // A dialog opened on a new place shows its composer once the draft's session is read.
  const current = await window
    .waitUntil(`the To chip in ${scope}`, () => recipient(window, scope), { timeout: 5_000 })
    .catch(() => {
      throw new StepFailure(`No To chip in ${scope}.`);
    });
  if (current === to) return;
  await window.click(`${scope} ${TO_CHIP}`);
  await window.waitForSelector(TO_MENU);
  const names = to === "chat" ? CHAT_NAMES : ["Your agent"];
  const item = await window.evaluate(`(() => {
    const entry = [...document.querySelectorAll(${JSON.stringify(`${TO_MENU} [role="menuitemradio"]`)})]
      .find((candidate) => ${JSON.stringify(names)}.includes(candidate.textContent.trim()));
    return entry?.textContent.trim() ?? null;
  })()`);
  if (item === null) throw new StepFailure(`The To menu of ${scope} offers none of ${names.join(", ")}.`);
  await window.clickByName(item, { role: "menuitemradio" });
  await window.waitUntil(`the composer in ${scope} to send to ${to}`, async () => (await recipient(window, scope)) === to);
}

/** The composer's Send icon button inside `scope` ({ label, disabled }); null when it has none. */
export function sendButton(window, scope) {
  return window.evaluate(`(() => {
    const root = document.querySelector(${JSON.stringify(scope)});
    const button = root?.querySelector('button[data-variant="prominent"][aria-label="Send"]');
    return button === null || button === undefined ? null : { label: button.getAttribute("aria-label"), disabled: button.disabled };
  })()`);
}

/** Clicks the composer's enabled Send button inside `scope`. */
export async function clickSend(window, scope) {
  await window.waitUntil(`Send to be available in ${scope}`, async () => (await sendButton(window, scope))?.disabled === false);
  await window.evaluate(`(() => {
    document.querySelector(${JSON.stringify(scope)}).querySelector('button[data-variant="prominent"][aria-label="Send"]').click();
  })()`);
}

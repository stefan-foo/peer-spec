// SPEC-024 T2.5 (SCN-476 without the picture, SCN-477, SCN-482 through a change on disk, SCN-547; REQ-181): a
// request from the selection dialog. With the To chip on Chat, one place and words post a discussion and
// start no turn (SCN-477); an empty field sent to your agent posts D32's Polish wording and starts a turn
// that carries the design request (SCN-547); three places (two kept, one open) and a tray send each become
// one discussion listed with "‹n› places" (SCN-476); a discussion stays attached when the design's element
// changes its id, and shows as unattached when the element is deleted (SCN-482). SCN-490 (a screen without an
// element) needs a screen selection, which a single design does not offer. The conversation never shows the
// notice that a message did not come from the document view while a design and a thread are open.

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { transcriptShows } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import {
  FIXTURE_SPECIFICATION,
  PANEL,
  PANEL_THREAD,
  addFixtureProject,
  clickSend,
  pinDiscussionsPanel,
  sendButton,
  setRecipient,
  showDiscussionsPanel,
  showPanelList,
} from "./fixture-project.mjs";
import { DIALOG, DIALOG_FIELD, SELECT, TRAY, chooseSelectionMenuEntry, dialogState, enterDesignMode, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-request";
export const description =
  "a design request from the selection dialog: Chat posts without a turn, an empty field polishes, three places and the tray send become one discussion with their places, and a discussion follows or loses its element";

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);
const discussionNumber = (window) => window.evaluate(`document.querySelector('.design-mark[data-kind="discussion"] .design-badge')?.textContent`);
const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

async function select(window, selector, quote) {
  await pickElement(window, selector, `the dialog on ${selector}`, async () => (await dialogState(window))?.quote.includes(quote) ?? false);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
}

/** Types `text` into the dialog's field (which has the focus after a pick). */
async function say(window, text) {
  await window.type(text);
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(text)})`));
}

/** The panel list's rows (titles with their place listing). */
const listRows = (window) => window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} .discussions-panel-list [role="option"], ${PANEL} .discussions-panel-list li`)})].map((row) => row.textContent)`);

/** The anchors of the specification's inline discussions: [{ id, attached }]. */
async function anchors(window, specificationId) {
  const found = await invoke(window, "discussion_anchors", { specification_id: specificationId });
  return found.map((entry) => {
    const current = "Read" in entry.anchor ? entry.anchor.Read.current : null;
    return { id: entry.summary.id, attached: current !== null && "Located" in current && "Attached" in current.Located };
  });
}

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(FIXTURE_SPECIFICATION));
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // SCN-477: Chat posts the words on that element and starts no turn.
  await select(window, "#pay", "Button “Pay”");
  await setRecipient(window, DIALOG, "chat");
  await say(window, "Make it primary");
  await window.press("Enter");
  await window.waitUntil("the dialog to close and the thread to open", async () => !(await dialogOpen(window)) && (await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) !== null`)), { timeout: 20_000 });
  await transcriptShows(window, "Make it primary");
  await window.waitUntil("the open discussion's place number", async () => (await discussionNumber(window)) === "1");
  await window.screenshot("01-chat");
  check(turnStarts(requests).length === 0, "A message to Chat started a turn.");
  // A thread and a design open together: the transcript channel does not reject the design frame's envelopes.
  check(!(await window.evaluate(`document.body.innerText.includes("did not come from the document view")`)), "The panel reports a message that did not come from the document view.");

  // SCN-547: an empty field sent to your agent polishes the selection and the turn carries the request.
  await showPanelList(window);
  await window.waitUntil("the discussion in the list", async () => (await listRows(window)).some((row) => row.includes("Make it primary")));
  check(await window.evaluate(`document.querySelector('.design-mark:is([data-kind="discussion"], [data-kind="marker"])') === null`), "The design marks a discussion that is only in the list.");
  await select(window, "#back", "Button “Back”");
  await setRecipient(window, DIALOG, "own_agent");
  // Enter on an empty field sends nothing until the core has answered for the new recipient and Send is enabled.
  await window.waitUntil("Send to be enabled for your agent", async () => (await sendButton(window, DIALOG))?.disabled === false);
  await window.press("Enter");
  await window.waitUntil("the Polish wording", async () => {
    await window.waitForSelector(PANEL_THREAD).catch(() => undefined);
    return window.evaluateInFrame(`${PANEL_THREAD} iframe.content-surface-frame`, `document.body.innerText.includes("Polish this: keep the content and behaviour")`).catch(() => false);
  }, { timeout: 30_000 });
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 30_000 });
  check(JSON.stringify(turnStarts(requests)[0]).includes("peerspec_design_request"), "The turn does not carry the design request.");
  check(!(await window.evaluate(`document.body.innerText.includes("did not come from the document view")`)), "The panel reports a message that did not come from the document view.");
  await window.screenshot("02-polish");

  // SCN-476: two kept places and the open one go together as three places.
  await showPanelList(window);
  await select(window, "#pay", "Button “Pay”");
  await say(window, "one");
  await chooseSelectionMenuEntry(window, "Another place");
  await select(window, "#total", "Paragraph");
  await say(window, "two");
  await chooseSelectionMenuEntry(window, "Another place");
  await select(window, "#back", "Button “Back”");
  await say(window, "three");
  await window.screenshot("03-three");
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)) && (await window.evaluate(`document.querySelector(${JSON.stringify(TRAY)}) === null`)), { timeout: 20_000 });
  await showPanelList(window);
  await window.waitUntil("a row listing 3 places", async () => (await listRows(window)).some((row) => row.includes("3 places")), { timeout: 20_000 });
  await window.screenshot("04-list");

  // The tray's own Send, with two places.
  await showPanelList(window);
  await select(window, "#pay", "Button “Pay”");
  await say(window, "a");
  await chooseSelectionMenuEntry(window, "Another place");
  await select(window, "#back", "Button “Back”");
  await say(window, "b");
  await chooseSelectionMenuEntry(window, "Another place");
  await window.waitUntil("the tray", () => window.evaluate(`document.querySelector(${JSON.stringify(TRAY)}) !== null`));
  await window.clickByName("Send to agent", { role: "button" });
  await window.waitUntil("a row listing 2 places", async () => {
    await showPanelList(window);
    return (await listRows(window)).some((row) => row.includes("2 places"));
  }, { timeout: 30_000 });

  // SCN-482: the discussion on #pay follows the element when its id changes, and is unattached once it is deleted.
  const file = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, SELECT);
  const original = readFileSync(file, "utf8");
  const attached = async () => (await anchors(window, specification.id)).filter((entry) => entry.attached).length;
  const before = await attached();
  check(before > 0, "No discussion is attached before the design changes.");
  writeFileSync(file, original.replace('<button id="pay" type="button">Pay</button>', '<button id="pay-now" class="primary" type="button">Pay</button>'));
  await window.waitUntil("the discussions to stay attached", async () => (await attached()) === before, { timeout: 15_000 });
  writeFileSync(file, original.replace('      <button id="pay" type="button">Pay</button>\n', ""));
  await window.waitUntil("a discussion to lose its element", async () => (await attached()) < before, { timeout: 15_000 });
  await window.screenshot("05-unattached");
}

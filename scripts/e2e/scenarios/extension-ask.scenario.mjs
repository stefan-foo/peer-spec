// An extension viewer asks the person's agent in the background and fills the window (viewer
// asks and full screen): the packaged hello-viewer sample sends a request about a selected card
// with PeerSpecViewer.ask; no composer or Discussions panel opens, the frame's chip reads Cooking,
// then Applied once the scripted fake Codex changed the file directly, and its Undo takes the change
// back; the next request continues the same discussion; the chip opens it in the panel. Full screen
// from the viewer's button hides the navigator, the document bar and the docked panel, which then
// floats over the viewer (Ctrl+Shift+D); Escape in the frame leaves it; F11 from the page enters it
// and Escape on the page leaves it. Needs fake-codex.exe.

import { randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY } from "../app.mjs";
import { StepFailure } from "../window.mjs";
import {
  answerPackageDialog,
  closeSettings,
  DIALOG,
  openExtensions,
  PAGE,
  runPackager,
  VIEWER_FRAME,
} from "./extension-steps.mjs";
import { fixtureSpecification } from "./conversation-steps.mjs";
import { chooseDocument } from "./documents-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";

export const name = "extension-ask";
export const description =
  "An extension viewer asks the agent in the background: the hello-viewer sample's Ask sends a request about a selected card without opening a composer or the Discussions panel; its chip reads Cooking, then Applied when the fake Codex changed the file directly, and Undo takes the change back; the next Ask continues the same discussion and the chip opens it in the panel; the viewer's Full screen button hides the navigator, document bar and docked panel (the panel floats over the viewer on Ctrl+Shift+D), Escape in the frame leaves it, F11 from the page enters it and Escape leaves it; light and dark screenshots (needs fake-codex.exe)";

const DOCUMENT_NAME = "sample.hello.json";
const ORIGINAL = '{\n  "greeting": "count",\n  "\\u0063ount": 3\n}\n';
const CHANGED = ORIGINAL.replace(": 3", ": 4");
const ROW = `${PAGE} .extension-row[data-extension-id="hello-viewer"]`;

function check(condition, message) {
  if (!condition) throw new StepFailure(message);
}

/** The box of `selector` inside the viewer frame, in window coordinates. */
async function frameBox(window, selector) {
  const inner = await window.evaluateInFrame(VIEWER_FRAME, `(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (element === null || element.hidden) return null;
    const rect = element.getBoundingClientRect();
    return { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  })()`);
  if (inner === null) throw new StepFailure(`No visible ${selector} in the viewer.`);
  const origin = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(VIEWER_FRAME)}).getBoundingClientRect();
    return { left: rect.left, top: rect.top };
  })()`);
  return { x: origin.left + inner.left + inner.width / 2, y: origin.top + inner.top + inner.height / 2 };
}

/** Clicks `selector` inside the viewer frame with the real mouse. */
async function clickInViewer(window, selector) {
  const { x, y } = await frameBox(window, selector);
  await window.clickAt(x, y);
}

/** What the viewer's toolbar shows. */
function viewerBar(window) {
  return window.evaluateInFrame(VIEWER_FRAME, `JSON.stringify({
    chip: document.querySelector("#agent-chip").hidden ? null : document.querySelector("#agent-chip").textContent,
    discussion: document.querySelector("#agent-chip").dataset.discussion ?? null,
    undo: !document.querySelector("#undo").hidden,
    status: document.querySelector("#ask-status").textContent,
    fullScreen: document.querySelector("#full-screen").hidden ? null : document.querySelector("#full-screen").textContent,
    count: [...document.querySelectorAll(".card")].find((card) => card.dataset.key === "count")?.querySelector("pre").textContent ?? null,
  })`).then((text) => JSON.parse(text));
}

async function waitForBar(window, description, ready) {
  let last = null;
  try {
    return await window.waitUntil(description, async () => {
      last = await viewerBar(window);
      return ready(last) ? last : false;
    }, { timeout: 30_000 });
  } catch (error) {
    throw new StepFailure(`${error.message} The viewer shows ${JSON.stringify(last)}.`);
  }
}

/** The shell's regions: the navigator's and panel's states and whether the document bar shows. */
function chrome(window) {
  return window.evaluate(`({
    navigator: document.querySelector("#shell-navigator").dataset.state,
    panel: document.querySelector("#shell-panel").dataset.state,
    documentBar: document.querySelector(".document-bar") !== null,
  })`);
}

/** Selects the card `key`, writes `text` and presses the button `button` (#ask or #ask-new). */
async function askAbout(window, key, text, button) {
  const selected = await window.evaluateInFrame(VIEWER_FRAME, `document.querySelector('.card[data-key="${key}"]').getAttribute("aria-pressed")`);
  if (selected !== "true") await clickInViewer(window, `.card[data-key="${key}"]`);
  await clickInViewer(window, "#ask-text");
  await window.type(text);
  await clickInViewer(window, button);
}

export async function run(app) {
  const { window } = app;
  const archive = join(app.runDirectory, "hello-viewer-1.0.0.zip");
  runPackager(
    [join(REPOSITORY, "sdk", "plugins", "package.mjs"), join(REPOSITORY, "examples", "plugins", "hello-viewer"), archive],
    "Packaging the sample",
  );
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  mkdirSync(folder, { recursive: true });
  const file = join(folder, DOCUMENT_NAME);
  writeFileSync(file, ORIGINAL);
  await addFixtureProject(app);
  const release = join(app.runDirectory, "release-turn");
  await installFakeProvider(app, "Raised the count.\n\nThe count is 4.", {
    releaseFile: release,
    workspaceSteps: [{ write: { path: DOCUMENT_NAME, contents: CHANGED } }],
  });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  await openExtensions(window);
  await answerPackageDialog(window, archive);
  await window.clickByName("Install from file…", { role: "button" });
  await window.waitForSelector(`${DIALOG} .extension-install-facts`);
  await window.clickByName("Install", { role: "button" });
  await window.waitUntil("the extension to be on", () => window.evaluate(`document.querySelector(${JSON.stringify(ROW)})?.hasAttribute("data-enabled") === true`));
  await closeSettings(window);

  await chooseDocument(window, DOCUMENT_NAME);
  await window.waitForSelector(VIEWER_FRAME, { timeout: 20_000 });
  const ready = await waitForBar(window, "the viewer's toolbar", (bar) => bar.count === "3" && bar.fullScreen === "Full screen");
  check(ready.chip === null, `The viewer shows a chip before any request: ${JSON.stringify(ready)}.`);
  const before = await chrome(window);

  // Ask: the request goes out in the background; nothing opens in the window.
  await askAbout(window, "count", "Raise the count to 4", "#ask");
  const cooking = await waitForBar(window, "the chip to read Cooking", (bar) => bar.chip === "Cooking");
  check(cooking.status === "Sent in a new discussion", `The first request reads ${JSON.stringify(cooking.status)}.`);
  const specification = await fixtureSpecification(window);
  const anchors = await invoke(window, "discussion_anchors", { specification_id: specification.id });
  const anchor = anchors.find((entry) => entry.summary.id === cooking.discussion)?.anchor.Read?.original;
  const countKey = String.raw`"\u0063ount"`;
  check(anchor?.selected_source === countKey && anchor.range.start === ORIGINAL.indexOf(countKey),
    "The discussion was not anchored to the selected count property's original spelling.");
  const after = await chrome(window);
  check(after.panel === before.panel, `Asking changed the Discussions panel from ${before.panel} to ${after.panel}.`);
  check(await window.evaluate(`document.querySelector(".comment-composer") === null`), "Asking opened a composer.");
  await window.setAppearance("Light");
  await window.screenshot("01-cooking-light");
  await window.setAppearance("Dark");
  await window.screenshot("02-cooking-dark");

  // The SDK queues a second request in this discussion while its first turn still runs.
  // Generated selection context is a readable chip, never part of the person's message.
  const queuedText = "Keep the greeting welcoming";
  const privateContext = "[sel=greeting view=plan] private viewer context";
  const selectionStart = ORIGINAL.indexOf('"greeting"');
  const queued = await window.evaluateInFrame(VIEWER_FRAME, `PeerSpecViewer.ask(
    { start_utf16: ${selectionStart}, end_utf16: ${selectionStart + '"greeting"'.length} },
    ${JSON.stringify(queuedText)},
    { conversation: "continue", context: { label: "Greeting card", instructions: ${JSON.stringify(privateContext)} } }
  )`);
  check(queued.discussion === cooking.discussion, "The busy viewer started a different discussion.");
  const waiting = await invoke(window, "list_follow_ups", { conversation_id: cooking.discussion });
  const followUp = waiting.follow_ups.find((item) => item.body === queuedText);
  check(followUp !== undefined, "The second viewer request was not queued with its clean text.");
  check(followUp.viewer_contexts?.[0]?.label === "Greeting card", "The queued request lost its readable context.");
  check(!JSON.stringify(followUp).includes(privateContext), "Private viewer instructions leaked into the UI DTO.");
  await clickInViewer(window, "#agent-chip");
  await window.waitUntil("the queued request and readable context chip", () => window.evaluate(`
    [...document.querySelectorAll(".pending-request")].some((row) =>
      row.textContent.includes(${JSON.stringify(queuedText)}) && row.textContent.includes("Greeting card"))
  `));
  check(!(await window.evaluate(`document.querySelector("#shell-panel").innerText`)).includes(privateContext),
    "The discussion displayed generated viewer context.");
  await window.screenshot("02-queued-context-dark");
  await window.setAppearance("Light");
  await window.screenshot("02-queued-context-light");
  await invoke(window, "remove_follow_up", { follow_up_id: followUp.id, expected_version: followUp.version });
  await window.waitUntil("the cancelled viewer request to leave the queue", async () =>
    (await invoke(window, "list_follow_ups", { conversation_id: cooking.discussion })).follow_ups.length === 0);
  await window.waitUntil("the cancelled request to leave the visible queue", () => window.evaluate(`
    [...document.querySelectorAll(".pending-request")].every((row) => !row.textContent.includes(${JSON.stringify(queuedText)}))
  `));

  // The turn changes the file directly: the viewer redraws it and the chip reads Applied with Undo.
  writeFileSync(release, "");
  const applied = await waitForBar(window, "the chip to read Applied", (bar) => bar.chip === "Applied" && bar.count === "4" && bar.undo);
  check(readFileSync(file, "utf8") === CHANGED, "The applied change is not in the file.");
  await window.screenshot("03-applied");

  // Undo from the viewer takes the change back.
  await clickInViewer(window, "#undo");
  await waitForBar(window, "the change to be undone", (bar) => bar.count === "3" && bar.chip === "Undone" && !bar.undo);
  check(readFileSync(file, "utf8") === ORIGINAL, "Undo did not restore the file.");

  // The next request continues the same discussion.
  await askAbout(window, "count", "Now make it 5", "#ask");
  const continued = await waitForBar(window, "the second request to be sent", (bar) => bar.status === "Sent to the discussion");
  check(continued.discussion === applied.discussion, `The second request went to ${String(continued.discussion)}, not ${String(applied.discussion)}.`);
  await waitForBar(window, "the second turn to end", (bar) => bar.chip !== "Cooking");

  // The chip opens the discussion: that is the person's choice.
  await clickInViewer(window, "#agent-chip");
  await window.waitUntil("the panel to show the discussion", async () => {
    const shown = await chrome(window);
    return shown.panel !== "hidden" && (await window.evaluate(`document.querySelector("#shell-panel").innerText.includes("Raise the count to 4")`));
  }, { timeout: 20_000 });
  await window.screenshot("04-discussion");

  // Full screen from the viewer's button: only the viewer shows; the panel floats over it on demand.
  await clickInViewer(window, "#full-screen");
  await waitForBar(window, "the viewer to hear full screen", (bar) => bar.fullScreen === "Exit full screen");
  const full = await chrome(window);
  check(full.navigator === "hidden" && full.panel === "hidden" && !full.documentBar, `Full screen shows ${JSON.stringify(full)}.`);
  await window.screenshot("05-full-screen");
  await window.focusApplicationPage();
  await window.press("d", { ctrl: true, shift: true });
  // Its slide-in ended: the floating panel lies inside the window.
  await window.waitUntil("the panel to float over the viewer", async () =>
    (await chrome(window)).panel === "overlay" &&
    (await window.evaluate(`document.querySelector("#shell-panel").getBoundingClientRect().right <= innerWidth`)));
  await window.screenshot("06-full-screen-panel");
  await window.press("d", { ctrl: true, shift: true });
  await window.waitUntil("the floating panel to close", async () => (await chrome(window)).panel === "hidden");

  // Escape in the frame leaves full screen; the panel that was open comes back beside the viewer.
  await clickInViewer(window, '.card[data-key="greeting"]');
  await window.press("Escape");
  await waitForBar(window, "full screen to end", (bar) => bar.fullScreen === "Full screen");
  const left = await chrome(window);
  check(left.documentBar && left.panel !== "hidden", `After full screen the window shows ${JSON.stringify(left)}.`);

  // F11 from the page enters full screen; Escape on the page leaves it.
  await window.focusApplicationPage();
  await window.press("F11");
  await waitForBar(window, "F11 to enter full screen", (bar) => bar.fullScreen === "Exit full screen");
  check(!(await chrome(window)).documentBar, "F11 left the document bar.");
  await window.press("Escape");
  await waitForBar(window, "Escape to leave full screen", (bar) => bar.fullScreen === "Full screen");
  check((await chrome(window)).documentBar, "Escape on the page did not bring the document bar back.");

  // Point-to-chat creates an unsent draft with the same readable context boundary.
  await window.evaluateInFrame(VIEWER_FRAME, `PeerSpecViewer.refine(
    { start_utf16: ${selectionStart}, end_utf16: ${selectionStart + '"greeting"'.length} },
    { context: { label: "Greeting card", instructions: ${JSON.stringify(privateContext)} } }
  )`);
  await window.waitForSelector(".discussion-unposted-empty");
  check(await window.evaluate(`document.querySelector(".discussion-passage-quote")?.textContent === "Greeting card"`),
    "The unsent viewer draft showed raw source instead of its selection label.");
  await window.waitUntil("the unsent draft's context chip", () => window.evaluate(`
    [...document.querySelectorAll(".composer .viewer-context-chip")].some((chip) => chip.textContent === "Greeting card")
  `));
  check(!(await window.evaluate(`document.querySelector("#shell-panel").innerText`)).includes(privateContext),
    "The unsent draft displayed private viewer instructions.");
  await window.screenshot("07-unsent-context-light");
  await window.setAppearance("Dark");
  await window.screenshot("08-unsent-context-dark");
  try {
    await window.emulateViewport(900, 760);
    check(await window.evaluate(`(() => {
      const chip = document.querySelector(".composer .viewer-context-chip");
      const composer = document.querySelector(".composer");
      if (!chip || !composer) return false;
      const shown = chip.getBoundingClientRect(), bounds = composer.getBoundingClientRect();
      return shown.width > 0 && shown.left >= bounds.left && shown.right <= bounds.right;
    })()`), "The context chip overflowed the narrow composer.");
    await window.screenshot("09-unsent-context-900-dark");
  } finally {
    await window.emulateViewport(null);
  }
}

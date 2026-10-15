// Links in a document: document links open the document (and reveal its heading), a heading link
// scrolls within the document, web links go to the host, a link to a file outside the specification
// is a link the core resolves, and every link has a menu (right click, Shift+F10).
//
// The host's effects are not launched: the page's Tauri invoke is wrapped so that the commands that
// would start another application (`open_external_link`, `open_document_externally`) are recorded
// and answered with null. What reaches them is the proof; no browser or editor starts.

import { appendFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { addFixtureProject, openFixtureDocument, READER_FRAME, selectedFileTab } from "./fixture-project.mjs";

export const name = "document-links";
export const description =
  "click a document link, a link with a heading fragment and a heading link; right-click and Shift+F10 menus (light and dark); an https link and an outside file link reach the host without launching anything";

const SCROLLER = "main.reader .content-surface-scroller";
const MENU = '[role="menu"]';
const WEB_LINK = "https://example.com/peer-spec";
const OUTSIDE_FILE = "../../README.md";

/** Appended to the run's copy of requirements.md; the fixture in the repository stays as it is. */
const LINKS_SECTION = `
## Links

- [Design code](design.md#code)
- [Back to the requirements](#requirements)
- [Peer Spec site](${WEB_LINK})
- [Project readme](${OUTSIDE_FILE})
`;

/** Chooses the Light or Dark appearance in Settings > General, then returns to the reader. */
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

/** The reader frame's element rectangle for `selector`, or null. */
const rectInFrame = (window, selector) =>
  window.evaluateInFrame(READER_FRAME, `(() => {
    const element = document.querySelector(${JSON.stringify(selector)});
    if (element === null) return null;
    const rect = element.getBoundingClientRect();
    return { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
  })()`);

/**
 * Scrolls the reader so that the first `selector` of the frame is in view and returns its centre
 * in window coordinates (and its rectangle's top-left, for a keyboard-opened menu).
 */
async function linkPoint(window, selector) {
  const first = await window.waitUntil(`${selector} in the reader`, () => rectInFrame(window, selector));
  await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(READER_FRAME)});
    const scroller = frame.closest(".content-surface-scroller");
    const bounds = scroller.getBoundingClientRect();
    const top = frame.getBoundingClientRect().top + ${String(first.top)};
    if (top < bounds.top + 24 || top + ${String(first.height)} > bounds.bottom - 24) {
      scroller.scrollTop += top - bounds.top - (bounds.height - ${String(first.height)}) / 2;
    }
  })()`);
  await window.evaluate("new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))");
  const rect = await rectInFrame(window, selector);
  const origin = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(READER_FRAME)}).getBoundingClientRect();
    return { left: rect.left, top: rect.top };
  })()`);
  return {
    x: origin.left + rect.left + rect.width / 2,
    y: origin.top + rect.top + rect.height / 2,
    left: origin.left + rect.left,
    bottom: origin.top + rect.top + rect.height,
  };
}

const clickLink = async (window, selector) => {
  const { x, y } = await linkPoint(window, selector);
  await window.clickAt(x, y);
};

const scrollTop = (window) => window.evaluate(`document.querySelector(${JSON.stringify(SCROLLER)}).scrollTop`);

/** The reader's current document, by its tab and its first heading. */
async function waitForDocument(window, tab, heading) {
  await window.waitUntil(`the ${tab} tab to be selected`, async () => (await selectedFileTab(window)) === tab);
  await window.waitUntil(`the reader to show ${JSON.stringify(heading)}`, () =>
    window.evaluateInFrame(READER_FRAME, `document.querySelector("h1")?.textContent.includes(${JSON.stringify(heading)}) ?? false`),
  );
}

/** How far below the top of the reader's viewport the frame's element `selector` lies, in pixels. */
const offsetFromTop = (window, selector) =>
  window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(READER_FRAME)});
    return frame.getBoundingClientRect().top - frame.closest(".content-surface-scroller").getBoundingClientRect().top;
  })()`).then(async (frameTop) => {
    const rect = await rectInFrame(window, selector);
    return rect === null ? null : frameTop + rect.top;
  });

/** The menu's entry labels, or null while no menu is open. */
const menuEntries = (window) =>
  window.evaluate(`(() => {
    const menu = document.querySelector(${JSON.stringify(MENU)});
    return menu === null ? null : [...menu.querySelectorAll("button")].map((entry) => entry.textContent.trim());
  })()`);

async function expectMenu(window, expected, what) {
  await window.waitUntil(`the menu of ${what}`, async () => (await menuEntries(window)) !== null);
  const entries = await menuEntries(window);
  if (JSON.stringify(entries) !== JSON.stringify(expected)) {
    throw new StepFailure(`The menu of ${what} offers ${JSON.stringify(entries)}; expected ${JSON.stringify(expected)}.`);
  }
}

async function closeMenu(window, what) {
  await window.press("Escape");
  await window.waitUntil(`the menu of ${what} to close`, async () => (await menuEntries(window)) === null);
}

/** Right-clicks the first `selector` of the frame. */
async function rightClickLink(window, selector) {
  const { x, y } = await linkPoint(window, selector);
  await window.rightClickAt(x, y);
}

/** Tauri's isolation frame: every invoke passes through it as plain text before it is encrypted. */
const ISOLATION_FRAME = "iframe#__tauri_isolation__";
const EXTERNAL_COMMANDS = ["open_external_link", "open_document_externally"];

/**
 * Keeps the commands that start another application from running and records what they were sent.
 * Tauri's invoke cannot be replaced (it is a read-only property), so the page's `fetch` answers
 * their IPC requests with null, and the isolation frame, which receives each invoke before it
 * encrypts it, records the command and its arguments.
 */
async function stubExternalCommands(window) {
  const commands = JSON.stringify(EXTERNAL_COMMANDS);
  const stubbed = await window.evaluate(`(() => {
    const original = window.fetch;
    const wrapper = function (input, init) {
      const url = String(input instanceof Request ? input.url : input);
      if (${commands}.some((command) => url === "http://ipc.localhost/" + command)) {
        return Promise.resolve(new Response("null", { status: 200, headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } }));
      }
      return original.apply(this, arguments);
    };
    window.fetch = wrapper;
    return window.fetch === wrapper;
  })()`);
  const recording = await window.evaluateInFrame(ISOLATION_FRAME, `(() => {
    window.__e2eInvocations = [];
    window.addEventListener("message", (event) => {
      const message = event.data;
      if (message !== null && typeof message === "object" && ${commands}.includes(message.cmd)) {
        window.__e2eInvocations.push({ command: message.cmd, args: message.payload });
      }
    });
    return true;
  })()`);
  if (!stubbed || !recording) {
    throw new StepFailure("The external commands cannot be stubbed and observed, so they would launch another application.");
  }
}

const invocations = (window) => window.evaluateInFrame(ISOLATION_FRAME, "window.__e2eInvocations");

export async function run(app) {
  const { window } = app;
  // Short enough that the fixture overflows, so a heading link has somewhere to scroll.
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 460, deviceScaleFactor: 1, mobile: false });
  appendFileSync(join(app.projectDirectory, ".specs", "E2E-001-reading-fixture", "requirements.md"), LINKS_SECTION);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await setAppearance(window, "Light");
  await stubExternalCommands(window);
  await window.screenshot("01-requirements");

  // 1. The table's Design link selects the Design tab and shows design.md.
  await clickLink(window, 'table a[data-ps-doc="design.md"]');
  await waitForDocument(window, "Design", "E2E-001 Design");
  await window.screenshot("02-design-from-table-link");

  // 2. A link with a heading fragment opens the document at that heading.
  await window.clickByName("Requirements", { role: "tab" });
  await waitForDocument(window, "Requirements", "E2E-001 Reading fixture");
  await clickLink(window, 'a[data-ps-doc="design.md"][data-ps-doc-fragment="md-code"]');
  await waitForDocument(window, "Design", "E2E-001 Design");
  await window.waitUntil("design.md to scroll to its Code heading", async () => {
    const offset = await offsetFromTop(window, "#md-code");
    return (await scrollTop(window)) > 0 && offset !== null && offset >= -24 && offset < 200;
  });
  await window.screenshot("03-design-at-code-heading");

  // 3. A heading link within the document scrolls to it, from the bottom of the document.
  await window.clickByName("Requirements", { role: "tab" });
  await waitForDocument(window, "Requirements", "E2E-001 Reading fixture");
  await window.evaluate(`(() => { const s = document.querySelector(${JSON.stringify(SCROLLER)}); s.scrollTop = s.scrollHeight; })()`);
  const before = await scrollTop(window);
  await clickLink(window, 'a[href="#md-requirements"]');
  await window.waitUntil("the heading link to scroll up to Requirements", async () => {
    const offset = await offsetFromTop(window, "#md-requirements");
    return (await scrollTop(window)) < before - 50 && offset !== null && Math.abs(offset) < 80;
  });
  await window.screenshot("04-requirements-at-heading-link");

  // 4. The menu of a document link: right click, then Shift+F10 (or the context-menu key) on the focused link.
  const documentLink = 'a[data-ps-doc="design.md"][data-ps-doc-fragment="md-code"]';
  await rightClickLink(window, documentLink);
  await expectMenu(window, ["Open", "Open in external app"], "a document link");
  await window.screenshot("05-document-link-menu-light");
  await closeMenu(window, "a document link");

  await linkPoint(window, documentLink);
  await window.evaluate(`document.querySelector(${JSON.stringify(READER_FRAME)}).focus()`);
  await window.evaluateInFrame(READER_FRAME, `document.querySelector(${JSON.stringify(documentLink)}).focus()`);
  await window.press("F10", { shift: true });
  try {
    await window.waitUntil("Shift+F10 to open the link's menu", async () => (await menuEntries(window)) !== null, { timeout: 3000 });
  } catch {
    await window.press("ContextMenu");
    await window.waitUntil("the context-menu key to open the link's menu", async () => (await menuEntries(window)) !== null, { timeout: 3000 });
  }
  await expectMenu(window, ["Open", "Open in external app"], "a focused document link");
  await window.screenshot("06-document-link-keyboard-menu");
  // Open in external app reaches the host's checked external opening of design.md; nothing starts.
  await window.clickByName("Open in external app", { role: "menuitem" });
  await window.waitUntil("Open in external app to reach the host", async () => (await invocations(window)).length === 1);
  const [external] = await invocations(window);
  if (external.command !== "open_document_externally" || external.args.relative_path !== "design.md" || external.args.reveal !== false) {
    throw new StepFailure(`Open in external app sent ${JSON.stringify(external)}.`);
  }
  await window.waitUntil("the menu to close after a choice", async () => (await menuEntries(window)) === null);

  // 5. A web link: tooltip with its address, click and menu reach the host, no browser starts.
  const webLink = `a[data-ps-external="${WEB_LINK}"]`;
  const web = await linkPoint(window, webLink);
  const webHref = await window.evaluateInFrame(READER_FRAME, `document.querySelector(${JSON.stringify(webLink)}).getAttribute("href")`);
  if (!webHref?.startsWith("peerspec-external:")) throw new StepFailure(`The web link has the href ${JSON.stringify(webHref)}; expected a clickable link.`);
  await window.hoverAt(web.x, web.y);
  await window.waitUntil("the web link to carry its address as tooltip", async () =>
    (await window.evaluateInFrame(READER_FRAME, `document.querySelector(${JSON.stringify(webLink)}).title`)) === WEB_LINK);
  await window.clickAt(web.x, web.y);
  await window.waitUntil("the web link to reach the host", async () => (await invocations(window)).length === 2);
  const [, opened] = await invocations(window);
  if (opened.command !== "open_external_link" || opened.args.url !== WEB_LINK) {
    throw new StepFailure(`Clicking the web link sent ${JSON.stringify(opened)}.`);
  }
  await rightClickLink(window, webLink);
  await expectMenu(window, ["Open in browser"], "a web link");
  await window.screenshot("07-web-link-menu-light");
  await closeMenu(window, "a web link");
  if ((await invocations(window)).length !== 2) throw new StepFailure("Opening and closing the menu started something.");

  // 6. A file outside the specification is a link the core resolves when followed; it is not followed here.
  const outside = `a[data-ps-citation="${OUTSIDE_FILE}"]`;
  const outsideHref = await window.evaluateInFrame(READER_FRAME, `document.querySelector(${JSON.stringify(outside)})?.getAttribute("href") ?? null`);
  if (!outsideHref?.startsWith("peerspec-document:")) {
    throw new StepFailure(`The link to ${OUTSIDE_FILE} has the href ${JSON.stringify(outsideHref)}; expected a clickable link.`);
  }
  await rightClickLink(window, outside);
  await expectMenu(window, ["Open", "Open in external app"], "a link to a file outside the specification");
  await closeMenu(window, "a link to a file outside the specification");

  // The menu in Dark.
  await setAppearance(window, "Dark");
  await rightClickLink(window, documentLink);
  await expectMenu(window, ["Open", "Open in external app"], "a document link in Dark");
  await window.screenshot("08-document-link-menu-dark");
  await closeMenu(window, "a document link in Dark");

  // 7. The frame's sanitizer (a real engine, unlike the unit tests' DOM) keeps a web or mail
  // reference only on a link and only in the form the core emits. Rendered last: it replaces the document.
  const kept = await window.evaluateInFrame(READER_FRAME, `(async () => {
    await window.peerSpecRender(
      '<p><a data-ps-external="https://example.com/a?b=1">web</a> <a data-ps-external="mailto:team@example.com">mail</a> ' +
      '<a data-ps-external="javascript:alert(1)">script</a> <a data-ps-external="https://trusted.example@evil.example/">user</a> ' +
      '<a data-ps-external="file:///C:/Windows/notepad.exe">file</a> <a data-ps-external="https://exa mple.com">space</a> ' +
      '<span data-ps-external="https://example.com">span</span></p>', "e2e-sanitizer", {});
    return {
      links: [...document.querySelectorAll("#document a")].map((link) => [link.getAttribute("data-ps-external"), link.hasAttribute("href")]),
      span: document.querySelector("#document span[data-ps-external]") !== null,
    };
  })()`);
  const expectedLinks = [["https://example.com/a?b=1", true], ["mailto:team@example.com", true], [null, false], [null, false], [null, false], [null, false]];
  if (JSON.stringify(kept.links) !== JSON.stringify(expectedLinks) || kept.span) {
    throw new StepFailure(`The reader frame kept the external references ${JSON.stringify(kept)}; expected ${JSON.stringify(expectedLinks)} and no span reference.`);
  }
}

// Settings > Extensions (SPEC-022): install the packaged hello-viewer sample from a file, open a
// `.hello.json` document in its sandboxed viewer, turn the extension off and see the source text,
// then uninstall it. The native file dialog cannot be driven, so only the `choose_plugin_package`
// request is answered by the page; every other command is the real one.

import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { REPOSITORY } from "../app.mjs";
import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";

export const name = "extensions";
export const description =
  "Settings > Extensions: empty at first; Install from file… shows the not-verified confirmation and installs the packaged hello-viewer sample; its .hello.json document opens in the sandboxed viewer frame and the viewer draws it; the toolbar's Read | Source control checks Read, Source shows the file's text without the frame and Read brings the viewer back; turning the extension off shows the source text; Uninstall… confirms and returns to the empty state; light and dark screenshots";

const VIEW = ".settings-view";
const PAGE = `${VIEW} .settings-page-scroll[aria-label="Extensions"]`;
const EMPTY = `${PAGE} p.extension-empty[role="status"]`;
const ROW = `${PAGE} .extension-row[data-extension-id="hello-viewer"]`;
// The row is `display: contents` (it has no box), so the harness waits for its switch.
const SWITCH = `${ROW} button[role="switch"][aria-label="Turn on Hello viewer"]`;
const MENU_BUTTON = `${ROW} button[aria-label="Actions for Hello viewer"]`;
const DIALOG = "dialog[open]";
const VIEWER_FRAME = "iframe.plugin-viewer-frame";
const READ_RADIO = ".document-bar [role=radio]:nth-child(1)";
const SOURCE_RADIO = ".document-bar [role=radio]:nth-child(2)";
const FIND_BAR = ".document-reader .find-bar";
const DOCUMENT_NAME = "sample.hello.json";
const DOCUMENT_TEXT = '{\n  "greeting": "Hello from the sample",\n  "count": 3\n}\n';

function radioChecked(window, selector) {
  return window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.getAttribute("aria-checked")`);
}

/** Expression: whether the source view's text contains `text`. */
function sourceShows(text) {
  return `document.querySelector(".source-view")?.shadowRoot?.textContent.includes(${JSON.stringify(text)}) === true`;
}

/** Fails unless the Read | Source control checks exactly `mode` ("Read" or "Source"). */
async function expectPresentation(window, mode) {
  const read = await radioChecked(window, READ_RADIO);
  const source = await radioChecked(window, SOURCE_RADIO);
  if (read !== String(mode === "Read") || source !== String(mode === "Source")) {
    throw new StepFailure(`The Read | Source control checks Read=${read}, Source=${source}; expected ${mode}.`);
  }
}

/** Packages the sample extension into the run directory with the SDK's own tool. */
function packageSample(runDirectory) {
  const archive = join(runDirectory, "hello-viewer-1.0.0.zip");
  const result = spawnSync(
    process.execPath,
    [join(REPOSITORY, "sdk", "plugins", "package.mjs"), join(REPOSITORY, "examples", "plugins", "hello-viewer"), archive],
    { encoding: "utf8" },
  );
  if (result.status !== 0) throw new StepFailure(`Packaging the sample failed: ${result.stderr.trim()}`);
  return archive;
}

/** Adds the `.hello.json` document to the fixture specification, before the project is added. */
function addHelloDocument(app) {
  const folder = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, DOCUMENT_NAME), DOCUMENT_TEXT);
}

/**
 * Makes the page's file dialog answer `archive`. The interface locks `window.__TAURI_INTERNALS__`
 * (its `invoke` cannot be replaced) and CDP request interception does not see the host's `ipc`
 * scheme, so the page's `fetch` answers the one `choose_plugin_package` request itself, in the
 * shape the host does (JSON with the `Tauri-Response: ok` header); every other command goes on.
 */
function answerPackageDialog(window, archive) {
  return window.evaluate(`(() => {
    const real = window.fetch.bind(window);
    window.fetch = (input, init) => {
      const url = typeof input === "string" ? input : input.url;
      if (url.endsWith("/choose_plugin_package")) {
        return Promise.resolve(new Response(JSON.stringify(${JSON.stringify(archive)}), {
          headers: { "Content-Type": "application/json", "Tauri-Response": "ok" },
        }));
      }
      return real(input, init);
    };
  })()`);
}

async function openExtensions(window) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Extensions", { role: "option" });
  await window.waitForSelector(PAGE);
}

async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}

/** Clicks the button named `label` inside the open dialog. */
function clickInDialog(window, label) {
  return window.clickByName(label, { role: "button" });
}

/** Fails when the page cuts off or scrolls any text of the Extensions page. */
async function checkNoClipping(window) {
  const cut = await window.truncatedTexts(`${PAGE} .settings-row-label, ${PAGE} .extension-line`);
  const scrolls = await window.evaluate(`(() => { const page = document.querySelector(${JSON.stringify(`${VIEW} .settings-page-scroll`)}); return page.scrollWidth > page.clientWidth; })()`);
  if (cut.length > 0 || scrolls) throw new StepFailure(`The Extensions page clips text ${JSON.stringify(cut)} or scrolls horizontally (${String(scrolls)}).`);
}

export async function run(app) {
  const { window } = app;
  const archive = packageSample(app.runDirectory);
  addHelloDocument(app);
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");

  // Nothing is installed at first.
  await openExtensions(window);
  await window.waitForSelector(EMPTY);
  if (!(await window.evaluate(`document.querySelector(${JSON.stringify(EMPTY)}).textContent`)).includes("No extensions installed")) {
    throw new StepFailure("The empty Extensions page does not read No extensions installed.");
  }
  await window.screenshot("01-empty");

  // Install from file…: the dialog says who published it and that it is not verified.
  await answerPackageDialog(window, archive);
  await window.clickByName("Install from file…", { role: "button" });
  await window.waitForSelector(`${DIALOG} .extension-install-facts`);
  const facts = await window.evaluate(`document.querySelector(${JSON.stringify(`${DIALOG} .extension-install-facts`)}).innerText`);
  for (const line of ["1.0.0 · Peer Spec examples", "Opens .hello.json files", "Not verified by Peer Spec. Extensions run third-party code inside Peer Spec.", "Checksum "]) {
    if (!facts.includes(line)) throw new StepFailure(`The install dialog lacks ${JSON.stringify(line)}: ${JSON.stringify(facts)}.`);
  }
  const title = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}).getAttribute("aria-label") ?? document.querySelector(${JSON.stringify(DIALOG)}).innerText`);
  if (!title.includes("Install Hello viewer?")) throw new StepFailure(`The install dialog is titled ${JSON.stringify(title)}.`);
  await window.screenshot("02-install-dialog");
  await clickInDialog(window, "Install");
  await window.waitForSelector(SWITCH);
  if (!(await window.evaluate(`document.querySelector(${JSON.stringify(ROW)}).hasAttribute("data-enabled")`))) {
    throw new StepFailure("The installed extension is not on.");
  }
  await window.waitUntil("the install dialog to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
  await checkNoClipping(window);
  await window.chooseAppearance("Light");
  await window.clickByName("Extensions", { role: "option" });
  await window.waitForSelector(SWITCH);
  await checkNoClipping(window);
  await window.screenshot("03-installed-light");
  await window.chooseAppearance("Dark");
  await window.clickByName("Extensions", { role: "option" });
  await window.waitForSelector(SWITCH);
  await checkNoClipping(window);
  await window.screenshot("04-installed-dark");
  await closeSettings(window);

  // The document opens in the viewer frame, which draws it.
  await window.clickByName("More documents", { role: "tab" });
  await window.waitForSelector(".ps-menu-item");
  await window.clickByName(DOCUMENT_NAME, { role: "menuitemradio" });
  await window.waitForSelector(VIEWER_FRAME, { timeout: 20_000 });
  const sandbox = await window.evaluate(`document.querySelector(${JSON.stringify(VIEWER_FRAME)}).getAttribute("sandbox")`);
  if (sandbox !== "allow-scripts") throw new StepFailure(`The viewer frame's sandbox is ${JSON.stringify(sandbox)}; expected allow-scripts alone.`);
  await window.waitUntil("the viewer to draw the document", async () => {
    const drawn = await window.evaluateInFrame(VIEWER_FRAME, `JSON.stringify({
      headings: [...document.querySelectorAll(".card h2")].map((heading) => heading.textContent),
      values: [...document.querySelectorAll(".card pre")].map((value) => value.textContent),
      origin: window.origin,
      appearance: document.documentElement.dataset.appearance,
    })`);
    const { headings, values, origin, appearance } = JSON.parse(drawn);
    if (headings.length === 0) return false;
    if (JSON.stringify(headings) !== JSON.stringify(["greeting", "count"]) || JSON.stringify(values) !== JSON.stringify(["Hello from the sample", "3"])) {
      throw new StepFailure(`The viewer drew ${drawn}.`);
    }
    if (origin !== "null") throw new StepFailure(`The viewer frame's origin is ${JSON.stringify(origin)}; expected an opaque origin.`);
    if (appearance !== "dark") throw new StepFailure(`The viewer was told appearance ${JSON.stringify(appearance)}; the window is dark.`);
    return true;
  }, { timeout: 20_000 });
  if (await window.evaluate(`document.querySelector(".source-view") !== null`)) {
    throw new StepFailure("The source view is drawn beside the viewer frame.");
  }
  // The viewer runs third-party code: it must reach neither the host's command bridge nor this
  // window, and its policy must refuse connections, including to the IPC origin. CEF installs
  // `window.ipc` in every frame; without the main frame's invoke key it carries no command
  // (content/mod.rs), so only the Tauri bridge itself must be absent.
  const reach = JSON.parse(await window.evaluateInFrame(VIEWER_FRAME, `(async () => {
    let parentReadable = false;
    try { parentReadable = window.parent.document !== undefined; } catch { parentReadable = false; }
    let ipcFetch = "refused";
    try { await fetch("http://ipc.localhost/list_plugins", { method: "POST", body: "{}" }); ipcFetch = "answered"; } catch { ipcFetch = "refused"; }
    return JSON.stringify({
      internals: typeof window.__TAURI_INTERNALS__,
      tauri: typeof window.__TAURI__,
      parentReadable,
      ipcFetch,
    });
  })()`));
  if (reach.internals !== "undefined" || reach.tauri !== "undefined" || reach.parentReadable || reach.ipcFetch !== "refused") {
    throw new StepFailure(`The viewer frame can reach the host: ${JSON.stringify(reach)}.`);
  }
  // The refused fetch is the policy at work; the window must have reported it as a CSP refusal.
  const refusals = window.takeConsoleErrors(/ipc\.localhost\/list_plugins/);
  if (!refusals.some((error) => error.includes("connect-src 'none'"))) {
    throw new StepFailure(`The viewer frame's fetch to the IPC origin was not refused by its policy: ${JSON.stringify(refusals)}.`);
  }
  await window.screenshot("05-viewer");

  // The toolbar's Read | Source control works for the viewer document as it does for Markdown: Read is
  // checked with the viewer shown (and find is off), Source shows the file's text and no frame, and
  // Read brings the viewer back.
  await expectPresentation(window, "Read");
  await window.press("f", { ctrl: true });
  if (await window.evaluate(`document.querySelector(${JSON.stringify(FIND_BAR)}) !== null`)) {
    throw new StepFailure("Find opened over the extension's viewer.");
  }
  await window.click(SOURCE_RADIO);
  await window.waitUntil("Source to be checked", async () => (await radioChecked(window, SOURCE_RADIO)) === "true");
  await window.waitUntil(
    "the file's text to replace the viewer",
    () => window.evaluate(`${sourceShows("Hello from the sample")} && document.querySelector(${JSON.stringify(VIEWER_FRAME)}) === null`),
    { timeout: 20_000 },
  );
  await expectPresentation(window, "Source");
  await window.screenshot("05b-viewer-source");
  await window.press("f", { ctrl: true });
  await window.waitForSelector(FIND_BAR);
  await window.press("Escape");
  await window.click(READ_RADIO);
  await window.waitForSelector(VIEWER_FRAME, { timeout: 20_000 });
  await expectPresentation(window, "Read");
  if (await window.evaluate(`document.querySelector(".source-view") !== null`)) {
    throw new StepFailure("The source view stays beside the viewer after Read.");
  }
  await window.waitUntil("the viewer to draw the document again", async () => {
    const headings = await window.evaluateInFrame(VIEWER_FRAME, `JSON.stringify([...document.querySelectorAll(".card h2")].map((heading) => heading.textContent))`);
    return headings === JSON.stringify(["greeting", "count"]);
  }, { timeout: 20_000 });
  await window.screenshot("05c-viewer-read");

  // Turned off, the same document reads as source text again.
  await openExtensions(window);
  await window.click(SWITCH);
  await window.waitUntil("the extension to read off", () => window.evaluate(`!document.querySelector(${JSON.stringify(ROW)}).hasAttribute("data-enabled")`));
  await window.screenshot("06-off");
  await closeSettings(window);
  await window.waitUntil("the document to read as source text", () =>
    window.evaluate(`document.querySelector(".source-view")?.shadowRoot?.textContent.includes("Hello from the sample") === true && document.querySelector(${JSON.stringify(VIEWER_FRAME)}) === null`),
    { timeout: 20_000 });
  await window.screenshot("07-source");

  // Uninstall… asks, then the page is empty again.
  await openExtensions(window);
  await window.click(MENU_BUTTON);
  await window.clickByName("Uninstall…", { role: "menuitem" });
  await window.waitForSelector(DIALOG);
  const uninstallTitle = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}).innerText`);
  if (!uninstallTitle.includes("Uninstall Hello viewer?")) throw new StepFailure(`The uninstall dialog reads ${JSON.stringify(uninstallTitle)}.`);
  await window.screenshot("08-uninstall-dialog");
  await clickInDialog(window, "Uninstall");
  await window.waitForSelector(EMPTY);
  if (await window.evaluate(`document.querySelector(${JSON.stringify(ROW)}) !== null`)) {
    throw new StepFailure("The uninstalled extension is still listed.");
  }
  await window.screenshot("09-uninstalled");
}

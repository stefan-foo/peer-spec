// Drives the app's main window through a flattened DevTools session: script evaluation, waiting,
// real mouse and keyboard input, screenshots and the console errors of the window and its frames.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const DEFAULT_TIMEOUT_MS = 10_000;
const POLL_INTERVAL_MS = 100;

/** A step that could not complete: a missing element, a timeout or a failed evaluation. */
export class StepFailure extends Error {}

/**
 * Finds the first visible element that matches `query` ({ selector } or { name, role }) and
 * returns its centre in viewport coordinates, or a reason it cannot be clicked. Runs in the page,
 * so it must not refer to anything outside its own body.
 */
function locateInPage(query) {
  const collapse = (text) => (text ?? "").replace(/\s+/g, " ").trim();
  const implicitRole = (element) => {
    const tag = element.tagName.toLowerCase();
    if (tag === "button") return "button";
    if (tag === "a" && element.hasAttribute("href")) return "link";
    if (tag === "textarea") return "textbox";
    if (tag === "dialog") return "dialog";
    if (tag === "input") {
      const type = element.getAttribute("type") ?? "text";
      if (type === "checkbox" || type === "radio") return type;
      return "textbox";
    }
    return null;
  };
  const accessibleName = (element) => {
    const label = element.getAttribute("aria-label");
    if (label) return collapse(label);
    const labelledBy = element.getAttribute("aria-labelledby");
    if (labelledBy) {
      return collapse(
        labelledBy
          .split(/\s+/)
          .map((id) => document.getElementById(id)?.textContent)
          .join(" "),
      );
    }
    if (element.labels && element.labels.length > 0) return collapse(element.labels[0].textContent);
    return collapse(element.textContent);
  };
  const candidates = query.selector
    ? [...document.querySelectorAll(query.selector)]
    : [...document.querySelectorAll("[role], button, a[href], input, textarea, dialog, [aria-label]")].filter(
        (element) =>
          accessibleName(element) === query.name &&
          (query.role === undefined || (element.getAttribute("role") ?? implicitRole(element)) === query.role),
      );
  let covered = null;
  for (const element of candidates) {
    if (!element.checkVisibility({ visibilityProperty: true })) continue;
    element.scrollIntoView({ block: "nearest", inline: "nearest" });
    const rect = element.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) continue;
    const x = rect.left + rect.width / 2;
    const y = rect.top + rect.height / 2;
    const hit = document.elementFromPoint(x, y);
    if (hit !== null && (hit === element || element.contains(hit))) return { x, y };
    covered = hit === null ? "nothing" : hit.outerHTML.slice(0, 120);
  }
  if (covered !== null) return { reason: `it is covered by ${covered}` };
  return { reason: candidates.length === 0 ? "no element matches" : "no matching element is visible" };
}

/** Key definitions for `press`: DOM key, code and Windows virtual key code. */
const KEYS = {
  Enter: { key: "Enter", code: "Enter", keyCode: 13, text: "\r" },
  Escape: { key: "Escape", code: "Escape", keyCode: 27 },
  Tab: { key: "Tab", code: "Tab", keyCode: 9 },
  Backspace: { key: "Backspace", code: "Backspace", keyCode: 8 },
  Delete: { key: "Delete", code: "Delete", keyCode: 46 },
  ArrowUp: { key: "ArrowUp", code: "ArrowUp", keyCode: 38 },
  ArrowDown: { key: "ArrowDown", code: "ArrowDown", keyCode: 40 },
  ArrowLeft: { key: "ArrowLeft", code: "ArrowLeft", keyCode: 37 },
  ArrowRight: { key: "ArrowRight", code: "ArrowRight", keyCode: 39 },
  PageUp: { key: "PageUp", code: "PageUp", keyCode: 33 },
  PageDown: { key: "PageDown", code: "PageDown", keyCode: 34 },
  End: { key: "End", code: "End", keyCode: 35 },
  Home: { key: "Home", code: "Home", keyCode: 36 },
  F6: { key: "F6", code: "F6", keyCode: 117 },
  F10: { key: "F10", code: "F10", keyCode: 121 },
  F11: { key: "F11", code: "F11", keyCode: 122 },
  ContextMenu: { key: "ContextMenu", code: "ContextMenu", keyCode: 93 },
  ",": { key: ",", code: "Comma", keyCode: 188 },
  "=": { key: "=", code: "Equal", keyCode: 187 },
  "[": { key: "[", code: "BracketLeft", keyCode: 219 },
  "]": { key: "]", code: "BracketRight", keyCode: 221 },
  "\\": { key: "\\", code: "Backslash", keyCode: 220 },
};

function keyDefinition(key) {
  if (KEYS[key] !== undefined) return KEYS[key];
  if (/^[a-z0-9]$/i.test(key)) {
    const upper = key.toUpperCase();
    return { key: key.toLowerCase(), code: /\d/.test(key) ? `Digit${key}` : `Key${upper}`, keyCode: upper.charCodeAt(0) };
  }
  throw new StepFailure(`press: unknown key ${JSON.stringify(key)}; add it to KEYS in window.mjs.`);
}

function describeQuery(query) {
  if (query.selector !== undefined) return `selector ${JSON.stringify(query.selector)}`;
  return `${query.role ?? "element"} named ${JSON.stringify(query.name)}`;
}

/** The app's main window, attached through one flattened session of a `CdpConnection`. */
export class AppWindow {
  #connection;
  #sessionId;
  /** Child sessions of out-of-process frames: session id to { targetId, url }. */
  #frames = new Map();
  /** Default script context of each in-process frame of the window: frame id to context id. */
  #frameContexts = new Map();
  /** Origin of each script context of the window, to say where an error came from. */
  #contextOrigins = new Map();
  #consoleErrors = [];
  #screenshotDirectory;

  constructor(connection, sessionId, screenshotDirectory) {
    this.#connection = connection;
    this.#sessionId = sessionId;
    this.#screenshotDirectory = screenshotDirectory;
  }

  /** Attaches to the page target `targetId`, its frames included, and starts collecting console errors. */
  static async attach(connection, targetId, screenshotDirectory) {
    const { sessionId } = await connection.send("Target.attachToTarget", { targetId, flatten: true });
    const window = new AppWindow(connection, sessionId, screenshotDirectory);
    connection.onEvent((method, params, eventSessionId) => window.#onEvent(method, params, eventSessionId));
    await window.#enableSession(sessionId);
    await window.send("Page.enable");
    // Out-of-process frames (the content surface, the isolation frame) become child sessions.
    await window.send("Target.setAutoAttach", { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
    return window;
  }

  /** Sends a protocol command to the main window's session. */
  send(method, params = {}) {
    return this.#connection.send(method, params, this.#sessionId);
  }

  /** Errors the window and its frames reported so far: console errors, exceptions, log errors. */
  get consoleErrors() {
    return [...this.#consoleErrors];
  }

  /**
   * Removes and returns the errors so far that match `pattern`: a step that provokes an error on
   * purpose claims it as its evidence, so it does not fail the scenario.
   */
  takeConsoleErrors(pattern) {
    const taken = this.#consoleErrors.filter((error) => pattern.test(error));
    this.#consoleErrors = this.#consoleErrors.filter((error) => !pattern.test(error));
    return taken;
  }

  /** Evaluates `expression` in the main frame (awaiting a promise) and returns its JSON value. */
  async evaluate(expression) {
    return this.#evaluateIn(this.#sessionId, expression);
  }

  /**
   * Evaluates `expression` in the document of the first `<iframe>` matching `iframeSelector`, in
   * its own process (an attached child session) or in the window's (its default context).
   */
  async evaluateInFrame(iframeSelector, expression) {
    const { result } = await this.send("Runtime.evaluate", { expression: `document.querySelector(${JSON.stringify(iframeSelector)})` });
    if (result.objectId === undefined) throw new StepFailure(`No frame matches ${JSON.stringify(iframeSelector)}.`);
    const { node } = await this.send("DOM.describeNode", { objectId: result.objectId });
    await this.send("Runtime.releaseObject", { objectId: result.objectId });
    const frameId = node.frameId;
    if (frameId === undefined) throw new StepFailure(`${JSON.stringify(iframeSelector)} has no document yet.`);
    // A frame that reloaded in a new process is attached again under the same target id before its
    // old session detaches, and the old one may never answer: take the latest session.
    const child = [...this.#frames.entries()].findLast(([, frame]) => frame.targetId === frameId);
    if (child !== undefined) return this.#evaluateIn(child[0], expression);
    const contextId = this.#frameContexts.get(frameId);
    if (contextId === undefined) throw new StepFailure(`${JSON.stringify(iframeSelector)} has no script context yet.`);
    return this.#evaluateIn(this.#sessionId, expression, contextId);
  }

  /** Polls `check` (an async function returning a truthy value when done) until `timeout`. */
  async waitUntil(description, check, { timeout = DEFAULT_TIMEOUT_MS } = {}) {
    const deadline = Date.now() + timeout;
    let lastError = null;
    for (;;) {
      try {
        const value = await check();
        if (value) return value;
      } catch (error) {
        lastError = error;
      }
      if (Date.now() > deadline) {
        const cause = lastError === null ? "" : ` Last error: ${lastError.message}`;
        throw new StepFailure(`Timed out after ${timeout} ms waiting for ${description}.${cause}`);
      }
      await new Promise((resolve) => setTimeout(resolve, POLL_INTERVAL_MS));
    }
  }

  /** Waits until a visible element matches `selector`. */
  async waitForSelector(selector, options) {
    await this.waitUntil(`selector ${JSON.stringify(selector)}`, () => this.#locate({ selector }).then((found) => "x" in found), options);
  }

  /** Waits until a visible, unobscured element has the accessible `name` (and `role`, if given). */
  async waitForName(name, { role, ...options } = {}) {
    await this.waitUntil(describeQuery({ name, role }), () => this.#locate({ name, role }).then((found) => "x" in found), options);
  }

  /** Waits until the main frame's visible text contains `text`. */
  async waitForText(text, options) {
    await this.waitUntil(`text ${JSON.stringify(text)}`, () => this.evaluate(`document.body.innerText.includes(${JSON.stringify(text)})`), options);
  }

  /** Clicks the centre of the first visible element matching `selector` with the real mouse. */
  async click(selector, options) {
    await this.#clickQuery({ selector }, options);
  }

  /** Clicks the element with the accessible `name` (optionally of `role`) with the real mouse. */
  async clickByName(name, { role, ...options } = {}) {
    await this.#clickQuery({ name, role }, options);
  }

  /** Moves the real mouse to a point of the window, in CSS pixels from its top-left corner. */
  async hoverAt(x, y) {
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
  }

  /** Clicks a point of the window with the real mouse (a point inside a frame reaches the frame); `shift` holds Shift. */
  async clickAt(x, y, { shift = false } = {}) {
    const mouse = { x, y, button: "left", clickCount: 1, modifiers: shift ? 8 : 0 };
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse });
  }

  /** Right-clicks a point of the window with the real mouse (the context-menu gesture). */
  async rightClickAt(x, y) {
    const mouse = { x, y, button: "right", buttons: 2, clickCount: 1 };
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse });
  }

  /** Types `text` into the focused element, as an input method commits it. */
  async type(text) {
    await this.send("Input.insertText", { text });
  }

  /**
   * Moves keyboard focus out of a sandboxed frame (the reader) to the application page. The app's
   * keyboard shortcuts listen in the application page only: a key pressed with focus in the reader
   * frame stays in that frame, so a shortcut must be sent from the page. (A person's shortcut with
   * focus in the frame reaches the app only where the native menu has the accelerator; the
   * harness sends no native accelerators.)
   */
  async focusApplicationPage() {
    await this.evaluate(`(() => {
      const active = document.activeElement;
      if (active instanceof HTMLIFrameElement) active.blur();
    })()`);
  }

  /** Presses and releases `key` (`Enter`, `Escape`, `,`, a letter, ...) with optional modifiers. */
  async press(key, { ctrl = false, shift = false, alt = false } = {}) {
    const definition = keyDefinition(key);
    const modifiers = (alt ? 1 : 0) | (ctrl ? 2 : 0) | (shift ? 8 : 0);
    const common = {
      key: shift && definition.key.length === 1 ? definition.key.toUpperCase() : definition.key,
      code: definition.code,
      windowsVirtualKeyCode: definition.keyCode,
      modifiers,
    };
    const text = ctrl || alt ? undefined : (definition.text ?? (definition.key.length === 1 ? common.key : undefined));
    await this.send("Input.dispatchKeyEvent", { type: text === undefined ? "rawKeyDown" : "keyDown", text, ...common });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", ...common });
  }

  /** Chooses the Light or Dark appearance in Settings > General, which is open. */
  async chooseAppearance(appearance) {
    await this.clickByName("General", { role: "option" });
    await this.clickByName(appearance, { role: "radio" });
    const theme = appearance.toLowerCase();
    await this.waitUntil(`the window theme to be ${theme}`, () =>
      this.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
    );
  }

  /** Opens Settings, chooses the appearance (the focus may be inside a frame) and closes Settings again. */
  async setAppearance(appearance) {
    await this.focusApplicationPage();
    await this.press(",", { ctrl: true });
    await this.waitForSelector(".settings-view");
    await this.chooseAppearance(appearance);
    await this.press("Escape");
    await this.waitUntil("Settings to close", () => this.evaluate(`document.querySelector(".settings-view") === null`));
  }

  /**
   * Emulates a window of `width` x `height` CSS pixels once its layout settled, or the real window
   * again when `width` is null (restore it when the scenario is done).
   */
  async emulateViewport(width, height = 800) {
    if (width === null) {
      await this.send("Emulation.clearDeviceMetricsOverride");
      return;
    }
    await this.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
    await this.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await this.evaluate("innerWidth")) === width);
    await this.evaluate("new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
  }

  /** The text of each visible element matching `selector` that its box cuts off (an ellipsis). */
  async truncatedTexts(selector) {
    return this.evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})]
      .filter((element) => element.checkVisibility() && element.scrollWidth > element.clientWidth)
      .map((element) => element.textContent)`);
  }

  /** Captures the window as `<name>.png` in the scenario's directory and returns the path. */
  async screenshot(name) {
    return this.#saveScreenshot(name, await this.#capture());
  }

  /** The whole window as base64 PNG, painted after two animation frames so the last state change is in it. */
  async #capture() {
    await this.evaluate("new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))");
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    return data;
  }

  #saveScreenshot(name, base64) {
    mkdirSync(this.#screenshotDirectory, { recursive: true });
    const path = join(this.#screenshotDirectory, `${name}.png`);
    writeFileSync(path, Buffer.from(base64, "base64"));
    return path;
  }

  /**
   * Captures `rect` ({ x, y, width, height }, CSS pixels) magnified `scale` times as `<name>.png`
   * in the scenario's directory and returns the path, to look at a small control closely. The
   * window is captured whole (a clipped capture ends a hover) and the region is cut out and
   * magnified in the page, pixel for pixel.
   */
  async screenshotRegion(name, rect, scale = 4) {
    const data = await this.#capture();
    const cropped = await this.evaluate(`(async () => {
      // A bitmap, not an image element: the page's policy allows no data: image.
      const bytes = Uint8Array.from(atob("${data}"), (character) => character.charCodeAt(0));
      const image = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
      const ratio = image.width / innerWidth;
      const rect = ${JSON.stringify(rect)};
      const canvas = document.createElement("canvas");
      canvas.width = Math.round(rect.width * ratio * ${scale});
      canvas.height = Math.round(rect.height * ratio * ${scale});
      const context = canvas.getContext("2d");
      context.imageSmoothingEnabled = false;
      context.drawImage(image, rect.x * ratio, rect.y * ratio, rect.width * ratio, rect.height * ratio, 0, 0, canvas.width, canvas.height);
      return canvas.toDataURL("image/png").split(",")[1];
    })()`);
    return this.#saveScreenshot(name, cropped);
  }

  async #clickQuery(query, options) {
    // The element must also hold still for a few frames: a click read during a layout transition
    // (a pane sliding away) lands where the element no longer is.
    const point = await this.waitUntil(`${describeQuery(query)} to be clickable`, async () => {
      const found = await this.#locate(query);
      if (!("x" in found)) throw new StepFailure(found.reason);
      await this.evaluate(`new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 50))))`);
      const again = await this.#locate(query);
      if (!("x" in again) || again.x !== found.x || again.y !== found.y) throw new StepFailure(`${describeQuery(query)} is still moving`);
      return again;
    }, options);
    const mouse = { x: point.x, y: point.y, button: "left", clickCount: 1 };
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: point.x, y: point.y });
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", ...mouse });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", ...mouse });
  }

  #locate(query) {
    return this.evaluate(`(${locateInPage.toString()})(${JSON.stringify(query)})`);
  }

  async #evaluateIn(sessionId, expression, contextId = undefined) {
    const { result, exceptionDetails } = await this.#connection.send(
      "Runtime.evaluate",
      { expression, awaitPromise: true, returnByValue: true, contextId },
      sessionId,
    );
    if (exceptionDetails !== undefined) {
      const message = exceptionDetails.exception?.description ?? exceptionDetails.text;
      throw new StepFailure(`Evaluation failed: ${message}`);
    }
    return result.value;
  }

  async #enableSession(sessionId) {
    await this.#connection.send("Runtime.enable", {}, sessionId);
    await this.#connection.send("Log.enable", {}, sessionId);
  }

  #onEvent(method, params, sessionId) {
    if (method === "Target.attachedToTarget" && sessionId === this.#sessionId) {
      const child = params.sessionId;
      this.#frames.set(child, { targetId: params.targetInfo.targetId, url: params.targetInfo.url });
      this.#enableSession(child)
        .then(() => this.#connection.send("Runtime.runIfWaitingForDebugger", {}, child))
        .catch(() => {
          // The frame went away while it was being attached; it reported nothing to collect.
        });
      return;
    }
    if (method === "Target.detachedFromTarget") {
      this.#frames.delete(params.sessionId);
      return;
    }
    if (sessionId === this.#sessionId && method === "Runtime.executionContextCreated") {
      const { id, origin, auxData } = params.context;
      this.#contextOrigins.set(id, origin);
      if (auxData?.isDefault && auxData.frameId !== undefined) this.#frameContexts.set(auxData.frameId, id);
      return;
    }
    if (sessionId === this.#sessionId && method === "Runtime.executionContextDestroyed") {
      this.#contextOrigins.delete(params.executionContextId);
      for (const [frameId, id] of this.#frameContexts) {
        if (id === params.executionContextId) this.#frameContexts.delete(frameId);
      }
      return;
    }
    const isOurs = sessionId === this.#sessionId || this.#frames.has(sessionId);
    if (!isOurs) return;
    const where =
      sessionId === this.#sessionId
        ? `window ${this.#contextOrigins.get(params.executionContextId ?? params.exceptionDetails?.executionContextId) ?? ""}`.trim()
        : this.#frames.get(sessionId).url;
    if (method === "Runtime.consoleAPICalled" && (params.type === "error" || params.type === "assert")) {
      const text = params.args.map((argument) => argument.value ?? argument.description ?? "").join(" ");
      this.#consoleErrors.push(`[${where}] console.${params.type}: ${text}`);
    } else if (method === "Runtime.exceptionThrown") {
      const details = params.exceptionDetails;
      this.#consoleErrors.push(`[${where}] uncaught: ${details.exception?.description ?? details.text}`);
    } else if (method === "Log.entryAdded" && params.entry.level === "error") {
      const { source, text, url, lineNumber } = params.entry;
      const location = url ? ` (${url}${lineNumber === undefined ? "" : `:${lineNumber + 1}`})` : "";
      this.#consoleErrors.push(`[${where}] ${source}: ${text}${location}`);
    }
  }
}

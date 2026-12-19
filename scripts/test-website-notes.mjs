// Exercise passage selection and local discussions on the public site. Set CHROME to override its path.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { CdpConnection } from "./e2e/cdp.mjs";

const chrome = process.env.CHROME || (process.platform === "darwin"
  ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  : process.platform === "win32" ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : "google-chrome");
const home = new URL("../website/index.html", import.meta.url);
const tetherScreenshot = fileURLToPath(new URL("../.build/website-qa/passage-tether.png", import.meta.url));
const phoneScreenshot = fileURLToPath(new URL("../.build/website-qa/passage-phone.png", import.meta.url));

test("read and annotate the site's own text in Chrome", async t => {
  const profile = await mkdtemp(join(tmpdir(), "peer-spec-note-test-"));
  const child = spawn(chrome, ["--headless=new", "--disable-extensions", "--disable-background-networking",
    "--no-first-run", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0",
    "--user-data-dir=" + profile, "about:blank"], { windowsHide: true, stdio: "ignore" });
  let launchError;
  child.on("error", error => { launchError = error; });
  const stopped = new Promise(resolve => child.once("close", resolve));
  let browser;
  try {
    let port;
    for (let attempt = 0; attempt < 100 && !port; attempt++) {
      if (launchError) throw launchError;
      if (child.exitCode !== null) throw Error("Chrome exited with code " + child.exitCode);
      try {
        const file = await readFile(join(profile, "DevToolsActivePort"), "utf8");
        port = Number(file.split("\n")[0]);
      } catch (error) {
        // On Windows Chrome may still hold the newly created port file while writing it.
        if (error.code !== "ENOENT" && error.code !== "EBUSY") throw error;
      }
      if (!port) await wait(100);
    }
    assert.ok(port, "Chrome started with a temporary profile");
    browser = await CdpConnection.connect(port);
    const { targetId } = await browser.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await browser.send("Target.attachToTarget", { targetId, flatten: true });
    const send = (method, params = {}) => browser.send(method, params, sessionId);
    const evaluate = async expression => {
      const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
      assert.ok(!result.exceptionDetails, result.exceptionDetails?.exception?.description);
      return result.result.value;
    };
    async function until(expression, description) {
      for (let attempt = 0; attempt < 70; attempt++) {
        if (await evaluate(expression)) return;
        await wait(50);
      }
      const state = await evaluate(`({
        focus: document.activeElement?.outerHTML.slice(0, 180),
        selection: getSelection().toString(),
        balloonVisible: Boolean(document.querySelector("#passage-balloon")?.getClientRects().length),
        drawerOpen: Boolean(document.querySelector("#passage-drawer")?.open)
      })`);
      assert.fail(description + " " + JSON.stringify(state));
    }

    async function openPage(name = "index.html") {
      const href = new URL(name, home).href;
      await send("Page.navigate", { url: href });
      await until(`location.href === ${JSON.stringify(href)} && document.readyState === "complete" &&
        document.querySelector("[data-passage-controls] [data-passage-mode]") && window.PeerSpecPassagePins &&
        !document.querySelector("#passage-drawer[open]")`,
        "Passage controls did not initialize on " + name);
    }

    const query = selector => `document.querySelector(${JSON.stringify(selector)})`;
    const textOf = selector => evaluate(`${query(selector)}.textContent.trim()`);
    const hasBox = selector => `Boolean(${query(selector)}?.getClientRects().length)`;
    const drawer = "#passage-drawer";
    const compose = "#passage-drawer-input";
    const balloon = "#passage-balloon";
    const pin = "[data-passage-pin]";
    const tether = "#passage-tether";
    const chatMode = '[data-passage-mode="Chat"]';
    const agentMode = '[data-passage-mode="Your agent"]';
    const history = ".page-controls [data-passage-history]";

    async function pointAt(selector) {
      return evaluate(`(async () => {
        const element = ${query(selector)};
        const surface = element.closest(".passage-drawer-surface");
        if (surface) await Promise.all(surface.getAnimations().map(animation => animation.finished));
        element.scrollIntoView({block: "center", behavior: "instant"});
        // Chrome can redirect a tap near a link to that link. Aim at a line of ordinary
        // prose when the paragraph itself is the target. Links are tapped separately.
        let box = element.getBoundingClientRect();
        if (element.matches("p:has(a)")) {
          const text = [...element.childNodes].find(node => node.nodeType === Node.TEXT_NODE && node.textContent.trim());
          const range = document.createRange();
          range.selectNodeContents(text);
          box = range.getClientRects()[0];
        }
        return {x: box.left + box.width / 2, y: box.top + box.height / 2};
      })()`);
    }

    async function click(selector) {
      await until(hasBox(selector), "Missing click target " + selector);
      const point = await pointAt(selector);
      for (const type of ["mousePressed", "mouseReleased"]) {
        await send("Input.dispatchMouseEvent", {type, ...point, button: "left", clickCount: 1});
      }
    }

    async function moveTo(selector) {
      await until(hasBox(selector), "Missing hover target " + selector);
      const point = await pointAt(selector);
      await send("Input.dispatchMouseEvent", {type: "mouseMoved", ...point});
    }

    async function moveToPoint(point) {
      await send("Input.dispatchMouseEvent", {type: "mouseMoved", ...point});
    }

    async function tap(selector) {
      const point = await pointAt(selector);
      await send("Input.dispatchTouchEvent", {type: "touchStart", touchPoints: [point]});
      await send("Input.dispatchTouchEvent", {type: "touchEnd", touchPoints: []});
    }

    async function startPhoneTool(recipient) {
      await tap(history);
      const start = '.passage-start button[value="' + recipient + '"]';
      await until(hasBox(start), "Discussions offers " + recipient);
      await tap(start);
      await until(hasBox('[data-passage-mode="' + recipient + '"][aria-pressed="true"]'), "Return to the page with " + recipient);
    }

    async function press(key) {
      const letter = key.length === 1;
      const code = letter ? "Key" + key.toUpperCase() : key;
      const specialKeys = {Escape: 27, Tab: 9, Enter: 13, ArrowDown: 40};
      const windowsVirtualKeyCode = letter ? key.toUpperCase().charCodeAt(0) : specialKeys[key];
      const text = letter ? key : key === "Enter" ? "\r" : undefined;
      await send("Input.dispatchKeyEvent", {type: text === undefined ? "rawKeyDown" : "keyDown", key, code, windowsVirtualKeyCode, text});
      await send("Input.dispatchKeyEvent", {type: "keyUp", key, code, windowsVirtualKeyCode});
    }

    // Locate glyphs with a Range but leave the selection itself to normal mouse input.
    async function selectWords(selector, pointing = false) {
      const bounds = await evaluate(`(() => {
        const block = ${query(selector)};
        block.scrollIntoView({block: "center", behavior: "instant"});
        const text = document.createTreeWalker(block, NodeFilter.SHOW_TEXT).nextNode();
        const words = /\\S+\\s+\\S+/.exec(text.data);
        const range = document.createRange();
        range.setStart(text, words.index);
        range.setEnd(text, words.index + words[0].length);
        const boxes = [...range.getClientRects()];
        const start = boxes[0], end = boxes.at(-1);
        return {quote: words[0], x1: start.left + .25, y1: start.top + start.height / 2,
          x2: end.right - .25, y2: end.top + end.height / 2};
      })()`);
      await send("Input.dispatchMouseEvent", {type: "mousePressed", x: bounds.x1, y: bounds.y1, button: "left", clickCount: 1});
      await send("Input.dispatchMouseEvent", {type: "mouseMoved", x: bounds.x2, y: bounds.y2, button: "left", buttons: 1});
      await send("Input.dispatchMouseEvent", {type: "mouseReleased", x: bounds.x2, y: bounds.y2, button: "left", clickCount: 1});
      if (!pointing) {
        assert.equal(await evaluate("getSelection().toString()"), bounds.quote, "Native mouse selection on " + selector);
        await until(hasBox(balloon), "Selection should reveal the recipient balloon");
      }
      return bounds.quote;
    }

    async function assertDiscussion(recipient, quote) {
      await until(hasBox(drawer + '[open][data-passage-view="thread"]'), "The thread should open for " + recipient);
      assert.equal(await textOf("#passage-drawer-quote"), quote);
      assert.equal(await textOf("#passage-drawer-recipient"), recipient);
      assert.equal(await evaluate('Array.from(CSS.highlights.get("passage-discussion"))[0].toString()'), quote,
        "The same phrase stays highlighted in the original page while the drawer has focus");
    }

    async function assertPassageReleased() {
      assert.deepEqual(await evaluate(`({
        selection: getSelection().toString(),
        kept: CSS.highlights.has("passage-kept"),
        discussion: CSS.highlights.has("passage-discussion"),
        actionsVisible: !${query(balloon)}.hidden,
        composerOpen: ${query(drawer)}.open
      })`), {selection: "", kept: false, discussion: false, actionsVisible: false, composerOpen: false},
      "Closing the composer releases the passage in one action");
    }

    const requests = [];
    browser.onEvent((method, params, session) => {
      if (session === sessionId && method === "Network.requestWillBeSent") requests.push(params.request.url);
    });
    await send("Page.enable");
    await send("Network.enable");
    await t.test("desktop passage tools and prompts stay outside the reading column", async () => {
      for (const width of [740, 1280, 1440, 1920]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 900, deviceScaleFactor: 1, mobile: false});
        await openPage();
        await evaluate('document.querySelector("#features").scrollIntoView()');
        await until(hasBox(".passage-cue"), "Show the introductory passage hint");
        const inMargin = selector => evaluate(`(() => {
          const column = document.querySelector("#origin").getBoundingClientRect();
          const box = ${query(selector)}.getBoundingClientRect();
          return box.width > 0 && box.left >= column.right && box.right <= document.documentElement.clientWidth;
        })()`);
        assert.ok(await inMargin("[data-passage-controls]"), "Toolbar at " + width);
        assert.ok(await inMargin(".passage-cue"), "Introductory hint at " + width);
        await click(chatMode);
        await evaluate('document.querySelector("#origin").scrollIntoView()');
        assert.ok(await inMargin(".passage-instruction"), "Selection instructions at " + width);
        await press("Escape");
      }
    });

    await t.test("passage tools stay available as a desktop window narrows", async () => {
      await send("Emulation.setDeviceMetricsOverride", {width: 820, height: 800, deviceScaleFactor: 1, mobile: false});
      await openPage();
      await click(agentMode);
      await send("Emulation.setDeviceMetricsOverride", {width: 740, height: 800, deviceScaleFactor: 1, mobile: false});
      assert.ok(await evaluate(hasBox(agentMode)));
      assert.equal(await evaluate(query(agentMode) + '.getAttribute("aria-pressed")'), "true");
      await click(chatMode);
      assert.equal(await evaluate(query(chatMode) + '.getAttribute("aria-pressed")'), "true");
    });

    await send("Emulation.setDeviceMetricsOverride", {width: 1280, height: 800, deviceScaleFactor: 1, mobile: false});

    await t.test("select ordinary prose, leave a message, and reopen a discussion", async () => {
      await openPage();
      const downloadInHeader = 'header.mast a[href="download.html"]';
      await until(hasBox(history), "Discussions should be available before the first note");
      assert.equal(await textOf(".discussion-demo"), "Demo");
      assert.ok(await evaluate(`(() => {
        const launcher = ${query(history)}, button = launcher.getBoundingClientRect();
        const badge = launcher.querySelector(".discussion-demo").getBoundingClientRect();
        const icon = launcher.querySelector("svg").getBoundingClientRect();
        return badge.left > icon.left && badge.left < icon.right && badge.top < icon.top &&
          badge.bottom > icon.top && badge.right <= button.right && badge.top >= button.top &&
          launcher.contains(document.elementFromPoint(badge.right - 3, (badge.top + badge.bottom) / 2));
      })()`), "The desktop Demo badge overlaps the drawer icon and is clickable inside Discussions");
      assert.equal(await evaluate(`${query(history)}.getBoundingClientRect().left >=
        ${query(downloadInHeader)}.getBoundingClientRect().right`), true, "Discussions sits to the right of Download");
      const toolbarDismiss = '[data-passage-controls] .passage-dismiss';
      assert.equal(await evaluate(`getComputedStyle(${query(toolbarDismiss)}).opacity`), "0",
        "The toolbar dismiss control stays quiet until the toolbar is hovered");
      await moveTo("[data-passage-controls]");
      await until(`getComputedStyle(${query(toolbarDismiss)}).opacity === "1"`,
        "Hovering the toolbar reveals its overlapping dismiss control");
      await click(toolbarDismiss);
      assert.equal(await evaluate(hasBox("[data-passage-controls]")), false, "The toolbar can be dismissed");
      await click(history);
      await click(".passage-restore-tools");
      await until(hasBox("[data-passage-controls]"), "The discussion list can restore passage tools");
      await click(toolbarDismiss);
      const dismissedLoad = await evaluate("performance.timeOrigin");
      await send("Page.reload");
      await until(`performance.timeOrigin !== ${dismissedLoad} && ${hasBox("[data-passage-controls]")}`,
        "Refreshing a page restores dismissed passage tools");
      await click(history);
      await until(hasBox(drawer + '[data-passage-view="list"]'), "The mast should open the empty discussion list");
      assert.equal(await evaluate("document.querySelectorAll('.passage-thread-entry').length"), 0);
      await click("#passage-drawer-close");
      const quote = await selectWords("#origin p");
      await click(balloon + ' [data-recipient="Your agent"]');
      await assertDiscussion("Your agent", quote);
      assert.equal(await evaluate(`${query("#passage-drawer-send")}.parentElement.classList.contains("passage-send-pill")`), true,
        "The recipient and send controls stay joined in one pill");
      await click("#passage-model-trigger");
      await until(hasBox("#passage-model-options"), "The local demo model selector should open");
      assert.match(await textOf("#passage-model-options"), /Rubber Duck/);
      await press("Escape");
      await click(compose);
      await send("Input.insertText", {text: "  "});
      await click("#passage-drawer-send");
      assert.equal(await evaluate(hasBox('[data-passage-author="you"]')), false, "Blank drafts must not create a message");
      await evaluate(`${query(compose)}.focus(); ${query(compose)}.select()`);
      await press("c");
      await press("a");
      const draft = "can a <reviewer> amend this?";
      await send("Input.insertText", {text: draft.slice(2)});
      assert.equal(await evaluate(`${query(compose)}.value`), draft);
      await press("Escape");
      await until(`!${hasBox(drawer + "[open]")}`, "Escape should close the drawer");
      await click(history);
      await until(hasBox(drawer + '[data-passage-view="list"] .passage-thread-entry'), "The draft should appear in Discussions");
      await click(".passage-thread-entry");
      await assertDiscussion("Your agent", quote);
      assert.equal(await evaluate(`${query(compose)}.value`), draft, "Opening the draft should restore its text");
      await click("#passage-drawer-send");
      const you = '[data-passage-author="you"]';
      const cooking = '[data-passage-author="pending"]';
      const demo = '[data-passage-author="demo"]';
      await until(hasBox(cooking), "Posting should show the inline cooking status first");
      assert.equal(await textOf(cooking), "Cooking…");
      await until(hasBox(demo), "Sending should reveal a labeled sample reply");
      assert.ok((await textOf(you)).includes(draft), "The submitted message retains literal markup");
      assert.equal(await evaluate(`${query(you)}.querySelector("reviewer") === null`), true);
      assert.match(await textOf(demo), /PeerSpec demo/i);
      const download = await evaluate(`[...${query(drawer)}.querySelectorAll("a")].find(a => /download/i.test(a.textContent))?.href`);
      assert.equal(download, new URL("download.html", home).href);
      // Opening Discussions from the mast can scroll the quoted passage offscreen.
      await evaluate(`${query("#origin .founder-opening")}.scrollIntoView({block: "center", behavior: "instant"})`);
      await until(hasBox(pin), "Posting should leave a compact discussion pin at the source");
      assert.ok(await evaluate(`(() => {
        const slot = document.querySelector(".passage-pin-slot");
        const marker = ${query(pin)}.getBoundingClientRect();
        const reserved = slot.getBoundingClientRect();
        return Math.abs(marker.left - reserved.left) < 1 && Math.abs(marker.top - reserved.top) < 1 &&
          reserved.width >= marker.width && slot.textContent === "";
      })()`), "The circle should have its own space in the line without changing the quoted text");
      await until(`${query(tether)}.hasAttribute("data-shown")`,
        "The open discussion should draw a live source-to-quote tether on desktop");
      assert.ok(await evaluate(`Math.abs(Number(document.querySelector("#passage-tether-gradient").getAttribute("x2"))
        - (document.querySelector("#passage-drawer .passage-anchor").getBoundingClientRect().left - 2)) < 1`),
        "The ribbon should meet the edge of the quoted header");
      assert.equal(await evaluate(`${query(pin)}.getAttribute("aria-current")`), "true",
        "The active discussion pin should be marked current");
      await mkdir(dirname(tetherScreenshot), {recursive: true});
      const screenshot = await send("Page.captureScreenshot", {format: "png"});
      await writeFile(tetherScreenshot, Buffer.from(screenshot.data, "base64"));
      const scrollBefore = await evaluate("scrollY");
      const pinTopBefore = await evaluate(`${query(pin)}.getBoundingClientRect().top`);
      await send("Input.dispatchMouseEvent", {type: "mouseWheel", x: 420, y: 400, deltaY: 80, deltaX: 0});
      await until(`scrollY > ${scrollBefore} && ${query(tether)}.hasAttribute("data-shown")`,
        "The wide drawer should keep the reading column scrollable while tethered");
      assert.notEqual(await evaluate(`${query(pin)}.getBoundingClientRect().top`), pinTopBefore,
        "The source pin should follow the reading column while it scrolls");
      await click("#passage-drawer-close");
      assert.equal(await evaluate(`${query(tether)}.hasAttribute("data-shown")`), false,
        "Closing the drawer should hide the tether while leaving the pin");
      await click(pin);
      await assertDiscussion("Your agent", quote);
      await click("#passage-drawer-close");
      await evaluate(`${query(pin)}.focus()`);
      await press("Enter");
      await assertDiscussion("Your agent", quote);
      await click("#passage-drawer-back");
      assert.equal(await evaluate(`${query(tether)}.hasAttribute("data-shown")`), false,
        "The discussion list should not draw a tether");
      await click(".passage-thread-entry");
      assert.ok((await textOf(you)).includes(draft), "The sent discussion should remain in history");
      await send("Input.insertText", {text: "I’ll revise the wording."});
      await click("#passage-drawer-send");
      assert.equal(await evaluate(`document.querySelectorAll('${you}').length`), 2);
      assert.equal(await evaluate(`document.querySelectorAll('${demo}').length`), 1, "The demo invitation appears only once");
      await click("#passage-drawer-close");

      // A second passage owns its own pending reply; the first thread's timer must not consume it.
      const secondQuote = await selectWords(".feature-index dd");
      await click(balloon + ' [data-recipient="Chat"]');
      await assertDiscussion("Chat", secondQuote);
      await evaluate(`${query(compose)}.focus()`);
      await send("Input.insertText", {text: "Can you make this concrete?"});
      await click("#passage-drawer-send");
      await until(hasBox(cooking), "Each thread should show its own cooking status");
      await until(hasBox(demo), "Each thread should receive its own demo reply");
      await click("#passage-drawer-close");
      assert.deepEqual(requests.filter(url => /^https?:/.test(url)), [], "Posting and reading notes stays local");

      const previousLoad = await evaluate("performance.timeOrigin");
      await send("Page.reload");
      await until(`performance.timeOrigin !== ${previousLoad} && document.readyState === "complete" &&
        ${hasBox(history)}`, "The mast should be ready after reload");
      await click(history);
      await until(hasBox(drawer + '[data-passage-view="list"]'), "The reloaded page should open Discussions");
      assert.equal(await evaluate("document.querySelectorAll('.passage-thread-entry').length"), 0,
        "Reload should clear the local discussion history");
      await click("#passage-drawer-close");
    });

    await t.test("the composer keeps its action row and drafts when switching recipients", async () => {
      await openPage();
      const quote = await selectWords(".hero-copy p");
      await click(balloon + ' [data-recipient="Your agent"]');
      await assertDiscussion("Your agent", quote);
      const group = ".passage-composer-end";
      const picker = ".passage-to";
      const menu = "#passage-recipient-menu";
      const option = recipient => menu + ' [role="menuitemradio"][value="' + recipient + '"]';
      const submit = "#passage-drawer-send";
      const disabledControls = await evaluate(`[...document.querySelectorAll(".passage-composer button:disabled")].map(button => {
        const {x, y, width, height} = button.getBoundingClientRect();
        const target = document.elementFromPoint(x + width / 2, y + height / 2);
        return button.contains(target) && getComputedStyle(target).cursor === "not-allowed";
      })`);
      assert.deepEqual(disabledControls, [true, true, true, true], "All three desktop tools and empty Send show the unavailable cursor");
      const emptySendColor = await evaluate(`getComputedStyle(${query(submit)}).backgroundColor`);
      async function switchTo(recipient) {
        await click(picker);
        await click(option(recipient));
        assert.equal(await evaluate(hasBox(menu)), false);
      }
      await click(picker);
      assert.equal(await evaluate(`${query(option("Your agent"))}.getAttribute("aria-checked")`), "true");
      assert.ok(await evaluate(`${query(menu)}.getBoundingClientRect().right <= ${query(drawer)}.getBoundingClientRect().right`),
        "The menu stays aligned with the inline composer");
      await press("Escape");
      assert.equal(await evaluate("document.activeElement.matches('.passage-to')"), true);
      await press("ArrowDown");
      await press("ArrowDown");
      assert.equal(await evaluate("document.activeElement.value"), "Chat");
      await press("Enter");
      await assertDiscussion("Chat", quote);
      await switchTo("Your agent");
      await click(picker);
      await click(compose);
      assert.equal(await evaluate(hasBox(menu)), false, "Clicking the draft dismisses the recipient menu");
      assert.ok(await evaluate(`${query(group)}.contains(${query("#passage-model-trigger")}) &&
        ${query(".passage-send-pill")}.getBoundingClientRect().right >= ${query(".passage-send-row")}.getBoundingClientRect().right - 7`));
      const initialHeight = await evaluate(`${query(compose)}.clientHeight`);
      await send("Input.insertText", {text: Array(9).fill("Review this line.").join("\n")});
      assert.ok(await evaluate(`${query(submit)}.matches(":enabled") && getComputedStyle(${query(submit)}).cursor === "pointer"`));
      assert.notEqual(await evaluate(`getComputedStyle(${query(submit)}).backgroundColor`), emptySendColor);
      assert.ok(await evaluate(`${query(compose)}.clientHeight > ${initialHeight}`), "The field grows with a multiline draft");
      await click(submit);
      assert.equal(await evaluate(`${query(submit)}.disabled`), true);
      assert.equal(await evaluate(`${query(compose)}.placeholder`), "Message");
      await switchTo("Chat");
      assert.equal(await evaluate(`${query(compose)}.placeholder`), "Note");
      assert.equal(await evaluate(hasBox("#passage-model-trigger")), false);
      assert.equal(await evaluate(hasBox('[data-passage-author="you"]')), false, "Switching leaves the existing agent thread intact");
      await send("Input.insertText", {text: "Ask the team."});
      await switchTo("Your agent");
      assert.ok(await evaluate(hasBox('[data-passage-author="you"]')));
      await switchTo("Chat");
      assert.equal(await evaluate(`${query(compose)}.value`), "Ask the team.");
    });

    await t.test("try a different demo model in the same discussion", async () => {
      await openPage();
      await selectWords("#product-title");
      await click(balloon + ' [data-recipient="Your agent"]');
      const trigger = "#passage-model-trigger";
      const options = "#passage-model-options";
      await click(trigger);
      assert.deepEqual(await evaluate(`[...${query(options)}.querySelectorAll(".passage-model-list label")].map(label => label.textContent)`),
        ["Rubber Duck", "Spec reviewer", "Download PeerSpec"]);
      assert.equal(await evaluate(`${query(options)}.matches(":popover-open")`), true);
      assert.equal(await textOf(options + " .passage-levels label:nth-child(2)"), "Pond-er");
      await click(options + " .passage-levels label:nth-child(2) input");
      assert.equal(await textOf(trigger), "Rubber Duck· Pond-er");
      assert.equal(await evaluate(hasBox(options)), false);
      await click(trigger);

      for (const [value, question] of [["reviewer", "How would I test this?"], ["download", "Where can I try this?"]]) {
        await click(options + ' input[value="' + value + '"]');
        assert.equal(await evaluate(hasBox(options)), true, "Choosing a model keeps the menu open");
        if (value === "reviewer") {
          await click(options + " .passage-levels label:last-child input");
          assert.match(await textOf(trigger), /Nitpick/);
        } else {
          assert.equal(await evaluate(hasBox(options + " .passage-reasoning")), false);
          assert.equal(await textOf(options + " .passage-download-level"), "Download PeerSpec");
          assert.equal(await evaluate(query(options + " .passage-download-level") + ".href"), new URL("download.html", home).href);
          assert.equal(await textOf(trigger), "Download PeerSpec");
          await press("Escape");
        }
        await click(compose);
        await send("Input.insertText", {text: question});
        await click("#passage-drawer-send");
        await until(hasBox('[data-passage-author="pending"]'), "Sending to a new model shows Cooking…");
        if (value === "reviewer") await click(trigger);
      }

      const replies = '[data-passage-author="demo"]';
      await until(`document.querySelectorAll('${replies}').length === 2`, "Both models should finish in the same discussion");
      assert.deepEqual(await evaluate(`[...document.querySelectorAll('${replies} strong')].map(el => el.textContent)`),
        ["PeerSpec demo · Spec reviewer", "PeerSpec demo · Download PeerSpec"]);
      const downloadReply = replies + ":last-child";
      assert.match(await textOf(downloadReply + " p"), /download link below/i);
      assert.equal(await evaluate(`${query(downloadReply + " a")}.href`), new URL("download.html", home).href);
    });

    await t.test("holiday greetings use the visitor’s date and precede the download invitation", async () => {
      await send("Emulation.setTimezoneOverride", {timezoneId: "America/Los_Angeles"});
      try {
        for (const [day, greeting] of [
          ["2026-12-24", "Merry Christmas!"], ["2026-12-25", "Merry Christmas!"],
          ["2026-12-31", "Happy New Year! 🎉"], ["2027-01-01", "Happy New Year! 🎉"],
          ["2027-01-06", "Wishing you and your loved ones a peaceful Orthodox Christmas."],
          ["2027-01-07", "Wishing you and your loved ones a peaceful Orthodox Christmas."],
          ["2027-01-08", "That’s the whole demo."],
        ]) {
          await openPage("index.html?day=" + day);
          // Late evening locally is already the next calendar day in UTC.
          const instant = Date.parse(day + "T23:15:00-08:00");
          await evaluate(`window.Date = class extends Date {
            constructor(...args) { super(...(args.length ? args : [${instant}])); }
          }; true`);
          await selectWords("#product-title");
          await click(balloon + ' [data-recipient="Chat"]');
          await click(compose);
          await send("Input.insertText", {text: "Can we discuss this?"});
          await click("#passage-drawer-send");
          const bubble = '[data-passage-author="demo"]';
          await until(hasBox(bubble + " a"), "The demo should answer on " + day);
          const reply = await textOf(bubble + " p");
          assert.ok(reply.startsWith(greeting), day + " received " + reply);
          assert.ok(reply.indexOf("Bring your own agent") > 0);
          assert.equal(await textOf(bubble + " p + a"), "Download PeerSpec");
          await click("#passage-drawer-close");
        }
      } finally {
        await send("Emulation.setTimezoneOverride", {timezoneId: ""});
      }
    });

    await t.test("C and A on real selections address the intended recipient across pages", async () => {
      for (const [page, selector, key, recipient] of [
        ["index.html", "#product-title", "a", "Your agent"],
        ["workbench.html", "main h1", "c", "Chat"],
        ["design.html", "main h1", "c", "Chat"],
        ["git-review.html", "main h1", "a", "Your agent"],
        ["extensions.html", "main h1", "c", "Chat"],
        ["android.html", "main h1", "a", "Your agent"],
        ["docs.html", "main h1", "c", "Chat"],
        ["research.html", "main h1", "a", "Your agent"],
      ]) {
        await openPage(page);
        const quote = await selectWords(selector);
        await press(key);
        await assertDiscussion(recipient, quote);
        if (key === "a") await click("#passage-drawer-close");
        else await press("Escape");
        await assertPassageReleased();
      }
    });

    await t.test("pointing resolves only the latest pointer position per frame", async () => {
      await openPage();
      await press("c");
      assert.deepEqual(await evaluate(`(async () => {
        const block = document.querySelector(".hero-copy > p");
        const heading = document.querySelector("#product-title");
        const caretMethod = document.caretPositionFromPoint ? "caretPositionFromPoint" : "caretRangeFromPoint";
        const hitTest = document[caretMethod];
        let calls = 0;
        document[caretMethod] = (...args) => {
          calls++;
          return hitTest.apply(document, args);
        };
        try {
          for (const target of [heading, block, heading, block]) {
            const range = document.createRange();
            const text = document.createTreeWalker(target, NodeFilter.SHOW_TEXT).nextNode();
            const start = text.data.search(/\\S/);
            range.setStart(text, start);
            range.setEnd(text, start + 1);
            const rect = range.getBoundingClientRect();
            target.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, pointerType: "mouse",
              clientX: rect.x + rect.width / 2, clientY: rect.y + rect.height / 2 }));
          }
          const immediate = calls;
          await new Promise(requestAnimationFrame);
          return { immediate, calls, finalTarget: block.classList.contains("passage-pointed") };
        } finally {
          document[caretMethod] = hitTest;
        }
      })()`), { immediate: 0, calls: 1, finalTarget: true });
    });

    await t.test("pointing keeps navigation usable and supports tapping a passage on a phone", async () => {
      await openPage();
      const selected = await selectWords(".hero-copy > p");
      await moveToPoint({x: 10, y: 10});
      const balloonDismiss = balloon + " .passage-dismiss";
      await until(`getComputedStyle(${query(balloonDismiss)}).opacity === "0"`,
        "The selection dismiss control stays quiet before hover or keyboard focus");
      await moveTo(balloon);
      await until(`getComputedStyle(${query(balloonDismiss)}).opacity === "1"`,
        "Hovering the selection balloon reveals its overlapping dismiss control");
      assert.ok(await evaluate(`(() => {
        const button = ${query(balloonDismiss)}, mark = button.querySelector("path").getBoundingClientRect();
        const circle = button.getBoundingClientRect(), popup = button.parentElement.getBoundingClientRect();
        const x = circle.left + circle.width / 2, y = circle.top + circle.height / 2;
        return Math.abs(mark.left + mark.width / 2 - x) < 0.5 && Math.abs(mark.top + mark.height / 2 - y) < 0.5 &&
          Math.abs(x - popup.right) < 0.5 && Math.abs(y - popup.top) < 0.5 &&
          circle.right <= document.documentElement.clientWidth && circle.top >= 0;
      })()`), "The close mark, circle and popup corner share a center and the full target is visible");
      await moveToPoint({x: 10, y: 10});
      await press("Tab");
      assert.equal(await evaluate("document.activeElement.dataset.recipient"), "Chat", "Tab should reach the selection balloon");
      await until(`getComputedStyle(${query(balloonDismiss)}).opacity === "1"`, "Keyboard focus reveals the dismiss control");
      await click(balloonDismiss);
      assert.equal(await evaluate(hasBox(balloon)), false, "The selection balloon can be dismissed");
      await selectWords(".hero-copy > p");
      await until(hasBox(balloon), "Selecting again restores the selection actions");
      await press("Tab");
      await press("Enter");
      await assertDiscussion("Chat", selected);
      await press("Escape");
      await press("c");
      await until(`${query(chatMode)}.getAttribute("aria-pressed") === "true"`, "C activates Chat pointing");
      const pointed = ".passage-pointed";
      const target = ".passage-target-box";
      assert.equal(await evaluate(hasBox(pointed)), false, "Arming Chat must not preselect the first heading");
      const wordPoint = await evaluate(`(() => {
        const block = ${query(".hero-copy > p")};
        const text = document.createTreeWalker(block, NodeFilter.SHOW_TEXT).nextNode();
        const match = /\\S+/.exec(text.data);
        const range = document.createRange();
        range.setStart(text, match.index);
        range.setEnd(text, match.index + match[0].length);
        const box = range.getBoundingClientRect();
        return {x: box.left + box.width / 2, y: box.top + box.height / 2};
      })()`);
      await moveToPoint(wordPoint);
      await until(`${query(target)}.classList.contains("visible") && ${query(target)}.dataset.kind === "word"`,
        "Hovering a glyph should target the word");
      const whitespacePoint = await evaluate(`(() => {
        const box = ${query(".hero-copy > p")}.getBoundingClientRect();
        return {x: box.right - 2, y: box.bottom - 2};
      })()`);
      await moveToPoint(whitespacePoint);
      await until(`${query(target)}.classList.contains("visible") && ${query(target)}.dataset.kind === "block"`,
        "Hovering passage whitespace should target the block");
      await press("ArrowDown");
      const first = await textOf(pointed);
      await press("ArrowDown");
      const nextState = await evaluate(`(() => ({
        text: ${query(pointed)}?.textContent.trim(),
        visible: ${query(target)}.classList.contains("visible")
      }))()`);
      assert.notEqual(nextState.text, first, "Arrow keys should move the outlined target to the next passage");
      assert.equal(nextState.visible, true, "The gliding target box stays visible while navigating passages");
      const next = nextState.text;
      const beforeScroll = await evaluate("scrollY");
      await evaluate("window.scrollBy({top: scrollY >= 48 ? -48 : 48, behavior: 'instant'})");
      await until(`scrollY !== ${beforeScroll} && document.activeElement === ${query(pointed)} &&
        ${query(target)}.classList.contains("visible") && Math.abs(${query(target)}.getBoundingClientRect().top + 4 -
        document.activeElement.getBoundingClientRect().top) <= 1`,
        "Scrolling should keep the keyboard outline on the focused passage");
      await press("ArrowUp");
      assert.equal(await textOf(pointed), first, "Arrow Up returns to the previous passage");
      await press("ArrowDown");
      await press("Enter");
      await assertDiscussion("Chat", next);
      await press("Escape");
      await press("c");
      await press("c");
      assert.equal(await evaluate(`${query(chatMode)}.getAttribute("aria-pressed")`), "false");
      await press("a");
      await until(`${query(agentMode)}.getAttribute("aria-pressed") === "true"`, "A activates agent pointing");
      const exact = await selectWords("#origin .founder-opening", true);
      await assertDiscussion("Your agent", exact);
      await press("Escape");
      await click(chatMode);
      assert.equal(await evaluate(hasBox(pointed)), false, "Clicking the floating control does not select the title");
      const destination = 'header.mast a[href="workbench.html"]';
      await click(destination);
      await until(`location.pathname.endsWith("/workbench.html") && document.readyState === "complete"`, "Links still navigate in pointing mode");
      assert.equal(await evaluate(hasBox(drawer + "[open]")), false);

      await send("Emulation.setDeviceMetricsOverride", {width: 320, height: 760, deviceScaleFactor: 1, mobile: true});
      await send("Emulation.setTouchEmulationEnabled", {enabled: true});
      await openPage();
      assert.equal(await evaluate(hasBox(chatMode)), false, "Reading uses just one bottom bar");
      const paragraph = ".hero-copy > p";
      const quote = await textOf(paragraph);
      await tap(paragraph);
      await until(hasBox(balloon), "Tapping a phone paragraph reveals its contextual actions");
      assert.equal(await evaluate(`getComputedStyle(${query(balloonDismiss)}).opacity`), "1",
        "Touch readers keep the selection dismiss target visible");
      assert.ok(await evaluate(`(() => {
        const close = ${query(balloonDismiss)}.getBoundingClientRect();
        const agent = ${query(balloon + ' [data-recipient="Your agent"]')}.getBoundingClientRect();
        return close.width >= 44 && close.height >= 44 && close.left >= agent.right &&
          Math.abs((close.top + close.bottom) - (agent.top + agent.bottom)) < 1;
      })()`), "Close has its own aligned touch target beside Your agent");
      await tap(balloon + ' [data-recipient="Chat"]');
      await assertDiscussion("Chat", quote);
      assert.equal(await evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth"), true,
        "The open drawer must fit the narrow viewport");
      await tap("#passage-drawer-close");
      await until(hasBox(history), "History remains accessible at phone width");
      await tap(paragraph);
      await until(hasBox(balloon), "A plain tap on phone prose should also offer both recipients");
      await tap(balloon + ' [data-recipient="Your agent"]');
      await assertDiscussion("Your agent", quote);
      assert.equal(await evaluate(`${query(tether)}.hasAttribute("data-shown")`), false,
        "The inline phone composer should not draw a tether");
      const phoneShot = await send("Page.captureScreenshot", {format: "png"});
      await writeFile(phoneScreenshot, Buffer.from(phoneShot.data, "base64"));
      await tap(".passage-to");
      const recipientMenu = "#passage-recipient-menu";
      assert.ok(await evaluate(`(() => {
        const menu = ${query(recipientMenu)}.getBoundingClientRect();
        return menu.left >= 0 && menu.right <= visualViewport.width &&
          menu.top >= 0 && menu.bottom <= ${query(".page-controls")}.getBoundingClientRect().top &&
          [...${query(recipientMenu)}.querySelectorAll("button")].every(button => button.offsetHeight >= 44);
      })()`), "The phone menu fits above navigation with touch-sized rows");
      await tap(recipientMenu + ' [value="Chat"]');
      await assertDiscussion("Chat", quote);
      await tap(".passage-to");
      await tap(recipientMenu + ' [value="Your agent"]');
      await assertDiscussion("Your agent", quote);
      await tap(compose);
      await send("Input.insertText", {text: "Which timestamp determines the order?"});
      await tap("#passage-drawer-send");
      await tap(compose);
      await send("Input.insertText", {text: Array(24).fill("One more question.").join("\n")});
      await send("Emulation.setDeviceMetricsOverride", {width: 320, height: 400, deviceScaleFactor: 1, mobile: true});
      await until(`(() => {
        const input = ${query(compose)}, submit = ${query("#passage-drawer-send")}.getBoundingClientRect();
        const bar = ${query(".page-controls")}.getBoundingClientRect();
        return input.scrollHeight > input.clientHeight && submit.bottom <= bar.top &&
          ${query("#passage-drawer-send")}.contains(document.elementFromPoint(submit.x + submit.width / 2, submit.y + submit.height / 2));
      })()`, "A long draft scrolls while Send stays reachable above the phone navigation");
    });

    await t.test("a phone can choose reasoning and return from a compact quote to its full passage", async () => {
      await send("Emulation.setDeviceMetricsOverride", {width: 320, height: 580, deviceScaleFactor: 1, mobile: true});
      await send("Emulation.setTouchEmulationEnabled", {enabled: true});
      await openPage("design.html");
      const paragraph = ".design-lead .lede";
      await startPhoneTool("Your agent");
      await tap(paragraph);
      await assertDiscussion("Your agent", await textOf(paragraph));
      await tap("#passage-model-trigger");
      const menu = "#passage-model-options";
      const next = menu + " .passage-levels label:last-child input";
      assert.ok(await evaluate(`(() => {
        const rect = ${query(menu)}.getBoundingClientRect();
        return rect.left >= 0 && rect.right <= innerWidth && rect.top >= 0 && rect.bottom <= ${query(".page-controls")}.getBoundingClientRect().top;
      })()`), "Place the picker on screen above the phone navigation");
      await tap(next);
      assert.match(await textOf("#passage-model-trigger"), /Deep dive/);
      await tap(compose);
      await send("Input.insertText", {text: "Could we try this on the heading?"});
      await tap("#passage-drawer-send");
      assert.ok(await evaluate(`(() => {
        const quote = ${query("#passage-drawer-quote")}, style = getComputedStyle(quote);
        return quote.scrollHeight > quote.clientHeight && quote.clientHeight <= Math.ceil(parseFloat(style.lineHeight) * 3) &&
          style.overflowY === "hidden";
      })()`), "The full discussion shows just a three-line excerpt without an inner scrollbar");
      await tap(".passage-anchor");
      assert.equal(await evaluate(query(drawer) + ".open"), false);
      assert.equal(await evaluate(`${query(paragraph)}.contains(document.activeElement)`), true);
      assert.ok(await evaluate(`Math.abs(${query(paragraph)}.getBoundingClientRect().top - innerHeight / 3) < 4`));
    });

    await t.test("touch tools preview a block and use it for the chosen recipient", async () => {
      await send("Emulation.setDeviceMetricsOverride", {width: 390, height: 844, deviceScaleFactor: 1, mobile: true});
      await send("Emulation.setTouchEmulationEnabled", {enabled: true});
      await openPage();
      assert.equal(await evaluate(hasBox("[data-passage-controls]")), false);
      await startPhoneTool("Chat");
      const toolbarAboveNav = await evaluate(`(() => {
        const tools = document.querySelector("[data-passage-controls]").getBoundingClientRect();
        const nav = document.querySelector(".page-controls").getBoundingClientRect();
        return tools.left === nav.left && tools.right === nav.right && tools.bottom === nav.top;
      })()`);
      assert.ok(toolbarAboveNav, "The passage tools share the full width of the phone navigation");
      const paragraph = "#origin .founder-opening";
      const quote = await textOf(paragraph);
      for (const [tool, recipient] of [[chatMode, "Chat"], [agentMode, "Your agent"]]) {
        if (recipient === "Your agent") await startPhoneTool(recipient);
        assert.equal(await evaluate(`${query(tool)}.getAttribute("aria-pressed")`), "true");
        assert.equal(await evaluate(hasBox(".passage-pointed")), false, "Choosing a tool waits for a passage");
        const at = await pointAt(paragraph);
        await send("Input.dispatchTouchEvent", {type: "touchStart", touchPoints: [at]});
        await until(`${query(paragraph)}.classList.contains("passage-pointed") &&
          ${query(".passage-target-box")}.dataset.kind === "block"`, "A finger on the passage previews the whole block");
        await send("Input.dispatchTouchEvent", {type: "touchEnd", touchPoints: []});
        await assertDiscussion(recipient, quote);
        assert.equal(await evaluate(hasBox(tool)), false, "The tools yield space to the composer");
        await tap("#passage-drawer-close");
        await assertPassageReleased();
        assert.equal(await evaluate(hasBox(tool)), false, "Reading resumes without the demo row");
      }
      await startPhoneTool("Chat");
      const at = await pointAt(paragraph);
      const beforeSwipe = await evaluate("scrollY");
      await send("Input.dispatchTouchEvent", {type: "touchStart", touchPoints: [at]});
      await send("Input.dispatchTouchEvent", {type: "touchMove", touchPoints: [{x: at.x, y: at.y - 95}]});
      await send("Input.dispatchTouchEvent", {type: "touchEnd", touchPoints: []});
      await until(`scrollY !== ${beforeSwipe} && !${query(".passage-pointed")} && !${query(drawer)}.open`, "Swiping scrolls the page and clears the preview");
      await openPage();
      await startPhoneTool("Your agent");
      await tap(".hero-copy a");
      await until('location.href.endsWith("/design.html") && document.readyState === "complete"', "Links navigate while a touch tool is selected");
      await startPhoneTool("Your agent");
      await tap("[data-passage-controls] .passage-dismiss");
      await until(`!${hasBox(chatMode)}`, "The mobile controls can be dismissed");
      await startPhoneTool("Chat");
      await press("Escape");
      await until(`!${hasBox(chatMode)} && document.activeElement === ${query(history)}`, "Escape returns focus to Discussions");
    });

    await t.test("the full navigation and discussion launcher fit at both desktop breakpoints", async () => {
      await openPage("extensions.html");
      for (const width of [1152, 1153, 1248, 1249]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 844, deviceScaleFactor: 1, mobile: false});
        // CSS can switch the toggle before the media query listener moves the page controls.
        const compact = width <= 1152;
        const order = compact ? ".page-controls + #site-menu" : "#site-menu + .page-controls";
        await until(`${hasBox(".menu-toggle")} === ${compact} && ${hasBox("#site-menu")} === ${!compact} &&
          Boolean(${query(order)})`, "Responsive menu and controls at " + width);
        assert.ok(await evaluate(`(() => {
          const mast = document.querySelector(".mast").getBoundingClientRect();
          const launcher = document.querySelector(".discussion-launcher").getBoundingClientRect();
          const menu = document.querySelector("#site-menu").getBoundingClientRect();
          return launcher.right <= mast.right + 1 && menu.right <= launcher.left;
        })()`), "Discussions stays inside the header at " + width);
      }
    });

    await t.test("download and Docs keep the same header layout before navigation initializes", async () => {
      await send("Network.enable");
      for (const width of [390, 850, 1360]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 844, deviceScaleFactor: 1, mobile: width === 390});
        for (const page of ["download.html", "docs.html", "plugins.html", "plugin-api.html"]) {
          const href = new URL(page, home).href;
          const geometry = `(() => {
            const coordinates = selector => {
              const {left, top, width, height} = document.querySelector(selector).getBoundingClientRect();
              return {left, top, width, height};
            };
            return {header: coordinates(".mast"), tray: coordinates(".page-controls"), mainTop: document.querySelector("main").getBoundingClientRect().top};
          })()`;
          await send("Network.setBlockedURLs", {urls: ["*site-nav.js", "*passage-tools.js", "*release.js"]});
          try {
            await send("Page.navigate", {url: href});
            await until(`location.href === ${JSON.stringify(href)} && document.readyState === "complete"`, "Static page loaded");
            assert.equal(await evaluate("Boolean(window.PeerSpecNavigation)"), false);
            assert.equal(await evaluate(hasBox("#site-menu")), width > 1152, `${page} at ${width}px`);
            if (page === "download.html") {
              assert.equal(await textOf("#release-info"), "Checking for the latest release…");
              assert.ok(await evaluate(`[...document.querySelectorAll("#release-info, [data-release-status]")]
                .every(status => status.closest("div[data-nosnippet]"))`), "Temporary availability text stays out of snippets");
              assert.equal(await evaluate(`document.querySelector("[data-nosnippet] :is(a, #release-heading, #release-notes)")`),
                null, "Links and release information remain eligible for snippets");
            }
            const initial = await evaluate(geometry);
            await send("Network.setBlockedURLs", {urls: []});
            await openPage(page);
            assert.deepEqual(await evaluate(geometry), initial, `${page} header at ${width}px`);
          } finally {
            await send("Network.setBlockedURLs", {urls: []});
          }
        }
      }
    });

    await t.test("phone navigation remains available when JavaScript is disabled", async () => {
      await send("Emulation.setDeviceMetricsOverride", {width: 390, height: 844, deviceScaleFactor: 1, mobile: true});
      await send("Emulation.setScriptExecutionDisabled", {value: true});
      try {
        const href = new URL("docs.html", home).href;
        await send("Page.navigate", {url: href});
        await until(`location.href === ${JSON.stringify(href)} && document.readyState === "complete"`, "Docs loaded without JavaScript");
        assert.equal(await evaluate(hasBox(".page-controls")), false);
        assert.equal(await evaluate(hasBox('#site-menu a[href="download.html"]')), true);
        assert.equal(await evaluate(hasBox('.guide-index a[href="#project"]')), true);
        assert.equal(await evaluate(hasBox('.guide-index a[href="plugin-api.html"]')), true);
      } finally {
        await send("Emulation.setScriptExecutionDisabled", {value: false});
      }
    });

    await t.test("phone navigation stays reachable from the page, menu and discussion drawer", async () => {
      await send("Emulation.setDeviceMetricsOverride", {width: 390, height: 844, deviceScaleFactor: 1, mobile: true});
      await send("Emulation.setTouchEmulationEnabled", {enabled: true});
      await openPage("design.html");
      const menu = ".page-controls .menu-toggle";
      const homeLink = ".page-controls .phone-home";
      const bar = ".page-controls";
      async function checkBar() {
        assert.equal(await textOf(".discussion-demo"), "Demo");
        assert.ok(await evaluate(`${query(".phone-home img")}.naturalWidth > 0 &&
          ${query(".phone-home img")}.src === ${query(".mast .brand img")}.src`), "Home uses the PeerSpec icon");
        assert.equal(await textOf(homeLink), "");
        assert.equal(await evaluate(`${query(homeLink)}.getAttribute("aria-label")`), "PeerSpec home");
        assert.ok(await evaluate(`(() => {
          const home = ${query(homeLink)}, icon = home.querySelector("img").getBoundingClientRect();
          const rect = ${query(bar)}.getBoundingClientRect(), center = icon.left + icon.width / 2;
          return home.children.length === 1 && icon.width >= 36 && icon.top >= rect.top && icon.bottom <= rect.bottom &&
            home.contains(document.elementFromPoint(center, (icon.top + icon.bottom) / 2));
        })()`), "The Home icon sits inside the straight bottom bar");
        assert.ok(await evaluate(`(() => {
          const badge = document.querySelector(".discussion-demo").getBoundingClientRect();
          const icon = document.querySelector(".discussion-launcher svg").getBoundingClientRect();
          const bar = document.querySelector(".page-controls").getBoundingClientRect();
          const overlap = icon.right - badge.left;
          return overlap >= icon.width / 3 && overlap <= icon.width / 2 && badge.top < icon.top &&
            badge.bottom > icon.top && badge.bottom <= icon.bottom && badge.top >= bar.top && badge.right <= bar.right;
        })()`), "The badge sits at the drawer icon’s upper-right corner, fully inside the bar");
        const boxes = await evaluate(`[...${query(bar)}.children].map(el => {
          const r = el.getBoundingClientRect();
          const x = r.left + r.width / 2, y = r.top + r.height / 2;
          return {x, bottom: r.bottom, height: r.height, reachable: el.contains(document.elementFromPoint(x,y))};
        })`);
        assert.equal(boxes.length, 3);
        assert.ok(boxes.every(b => b.reachable && b.height >= 44), JSON.stringify(boxes));
        assert.ok(boxes[0].x < boxes[1].x && boxes[1].x < boxes[2].x);
        assert.equal(boxes[1].x, 195);
        assert.ok(Math.abs(boxes[1].bottom - await evaluate("visualViewport.height + visualViewport.offsetTop")) <= 1);
      }
      await checkBar();
      await tap(menu);
      await until(hasBox("#site-menu"), "Menu opens above the bar");
      const menuHome = '#site-menu a[href$="/index.html"]';
      assert.equal(await textOf(menuHome), "Home");
      assert.ok(await evaluate(`document.activeElement === ${query(menuHome)}`), "The first mobile menu item takes keyboard focus");
      await press("Enter");
      await until('location.href.endsWith("/index.html") && document.readyState === "complete"', "Home opens the front page by keyboard");
      await openPage("design.html");
      await tap(menu);
      await checkBar();
      await send("Emulation.setDeviceMetricsOverride", {width: 568, height: 320, deviceScaleFactor: 1, mobile: true});
      assert.ok(await evaluate(`(() => {
        const bar = ${query(bar)}.getBoundingClientRect();
        return [...document.querySelectorAll("#site-menu a")].every(link => {
          const rect = link.getBoundingClientRect();
          return rect.height >= 44 && rect.top >= 0 && rect.bottom <= bar.top;
        });
      })()`), "Home through Download fit above the navigation in landscape");
      const android = '#site-menu a[href="android.html"]';
      await tap(android);
      await until('location.href.endsWith("/android.html") && document.readyState === "complete"', "Open Android from the landscape menu");
      assert.equal(await evaluate(query(android) + '.getAttribute("aria-current")'), "page");
      await send("Emulation.setDeviceMetricsOverride", {width: 390, height: 844, deviceScaleFactor: 1, mobile: true});
      await tap(menu);
      await tap(".discussion-demo");
      await until(hasBox(drawer + '[open][data-passage-view="list"]'), "Switch from Menu to Discussions");
      assert.equal(await evaluate(hasBox("#site-menu")), false);
      await checkBar();
      await tap(menu);
      await until(hasBox("#site-menu"), "Menu is reachable from the native dialog");
      assert.equal(await evaluate(hasBox(drawer + "[open]")), false);
      await tap('#site-menu a[href="git-review.html"]');
      await until('location.href.endsWith("/git-review.html") && document.readyState === "complete"', "Menu link opens its page");
      await tap(history);
      await tap(homeLink);
      await until('location.href.endsWith("/index.html") && document.readyState === "complete"', "Home works from an open discussion");
      await tap(history);
      await tap(history);
      await until(`!${query(drawer)}.open`, "Tapping active Discussions returns to the page");
      await checkBar();
    });
    await t.test("discussions slide from the right and fill the phone screen above its navigation", async () => {
      for (const [width, height, phone] of [[1280, 800, false], [320, 640, true], [390, 844, true], [667, 375, true], [844, 390, true], [844, 390, false]]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height, deviceScaleFactor: 1, mobile: phone});
        await send("Emulation.setTouchEmulationEnabled", {enabled: phone});
        for (const reduced of [false, true]) {
          await send("Emulation.setEmulatedMedia", {features: [{name: "prefers-reduced-motion", value: reduced ? "reduce" : "no-preference"}]});
          await openPage();
          const result = await evaluate(`(async () => {
            const bar = document.querySelector(".page-controls");
            const trigger = bar.querySelector("[data-passage-history]");
            const barTop = bar.getBoundingClientRect().top;
            trigger.click();
            const dialog = document.querySelector("#passage-drawer");
            const surface = dialog.querySelector(".passage-drawer-surface");
            function motion() {
              return surface.getAnimations().find(animation => animation.transitionProperty === "translate");
            }
            function offset() {
              const panel = surface.getBoundingClientRect(), shell = dialog.getBoundingClientRect();
              return [panel.left - shell.left, panel.top - shell.top];
            }
            const entering = motion();
            const start = offset();
            const stationaryBar = Math.abs(bar.getBoundingClientRect().top - barTop) < 1;
            if (entering) await entering.finished;
            const resting = offset();
            const shell = dialog.getBoundingClientRect(), content = surface.getBoundingClientRect(), footer = bar.getBoundingClientRect();
            const fullScreen = Math.abs(shell.left) < 1 && Math.abs(shell.top - visualViewport.offsetTop) < 1 &&
              Math.abs(shell.width - visualViewport.width) < 1 && Math.abs(shell.height - visualViewport.height) < 1 &&
              Math.abs(content.bottom - footer.top) < 1 && Math.abs(footer.bottom - shell.bottom) < 1;
            document.querySelector("#passage-drawer-close").click();
            const leaving = motion();
            const closed = !dialog.open && dialog.inert && trigger.getAttribute("aria-expanded") === "false";
            if (leaving) await leaving.finished;
            return {entering: Boolean(entering), leaving: Boolean(leaving), start, resting, stationaryBar, fullScreen, closed};
          })()`);
          assert.equal(result.entering, !reduced, "Opening respects the motion preference at " + width);
          assert.equal(result.leaving, !reduced, "Closing respects the motion preference at " + width);
          if (!reduced) {
            assert.ok(result.start[0] > 1 && Math.abs(result.start[1]) < 1, JSON.stringify(result));
          }
          assert.ok(result.resting.every(value => Math.abs(value) < 1) && result.closed);
          assert.equal(result.fullScreen, phone, JSON.stringify(result));
          if (phone) assert.ok(result.stationaryBar, JSON.stringify(result));
        }
      }
    });
  } finally {
    browser?.close();
    if (child.exitCode === null) child.kill();
    await stopped;
    await rm(profile, { recursive: true, force: true, maxRetries: 4, retryDelay: 100 });
  }
});

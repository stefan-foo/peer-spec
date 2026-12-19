// Exercise the public screenshot links in Chrome. Set CHROME to use a different installation.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as wait } from "node:timers/promises";
import { CdpConnection } from "./e2e/cdp.mjs";

const home = new URL("../website/index.html", import.meta.url);
const chrome = process.env.CHROME || (process.platform === "darwin"
  ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  : process.platform === "win32" ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : "google-chrome");

test("site screenshots and interactive design previews", async t => {
  const profile = await mkdtemp(join(tmpdir(), "peer-spec-screenshots-"));
  const child = spawn(chrome, ["--headless=new", "--no-first-run", "--disable-background-networking",
    "--disable-extensions", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0",
    "--user-data-dir=" + profile, "about:blank"], { windowsHide: true, stdio: "ignore" });
  let browser, launchError;
  child.on("error", error => { launchError = error; });
  const stopped = new Promise(resolve => child.once("close", resolve));
  try {
    let port;
    for (let attempt = 0; attempt < 100 && !port; attempt++) {
      if (launchError) throw launchError;
      if (child.exitCode !== null) throw Error("Chrome exited with code " + child.exitCode);
      try {
        port = Number((await readFile(join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0]);
      } catch (error) {
        if (error.code !== "ENOENT" && error.code !== "EBUSY") throw error;
      }
      if (!port) await wait(100);
    }
    assert.ok(port, "Chrome started");
    browser = await CdpConnection.connect(port);
    const { targetId } = await browser.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await browser.send("Target.attachToTarget", { targetId, flatten: true });
    const send = (method, params = {}) => browser.send(method, params, sessionId);
    async function evaluate(expression) {
      const answer = await send("Runtime.evaluate", {expression, returnByValue: true});
      assert.ok(!answer.exceptionDetails, answer.exceptionDetails?.exception?.description);
      return answer.result.value;
    }
    async function until(check, description) {
      for (let attempt = 0; attempt < 80; attempt++) {
        if (await check()) return;
        await wait(50);
      }
      const state = await evaluate(`({scroll: scrollY, focus: document.activeElement?.outerHTML.slice(0, 160),
        dialog: document.querySelector("#screenshot-viewer")?.open, scale: visualViewport.scale,
        zoom: document.querySelector(".screenshot-zoom")?.getAttribute("aria-pressed")})`);
      assert.fail(description + " " + JSON.stringify(state));
    }
    async function navigate(filename) {
      const url = new URL(filename, home).href;
      await send("Page.navigate", {url});
      await until(async () => await evaluate("location.href") === url &&
        await evaluate("document.readyState") === "complete", "Load " + filename);
    }
    const q = selector => 'document.querySelector(' + JSON.stringify(selector) + ')';
    const workspace = 'main a[href="assets/workspace-overview.webp"]';
    const viewer = q("#screenshot-viewer");
    const stage = q(".screenshot-stage");
    const img = q(".screenshot-stage img");
    const close = ".screenshot-close";
    const zoom = ".screenshot-zoom";
    let touch = false;

    async function point(selector) {
      return evaluate(`(() => {
        // The center of a wrapped link's bounding box can fall between its lines.
        const boxes = [...${q(selector)}.getClientRects()].filter(box =>
          box.bottom > 0 && box.top < innerHeight && box.right > 0 && box.left < innerWidth);
        const box = boxes.sort((a, b) => b.width - a.width)[0];
        return {x: (Math.max(box.left, 0) + Math.min(box.right, innerWidth)) / 2,
          y: (Math.max(box.top, 0) + Math.min(box.bottom, innerHeight)) / 2};
      })()`);
    }
    async function activate(at, modifiers = 0, button = "left") {
      if (touch) {
        await send("Input.dispatchTouchEvent", {type: "touchStart", touchPoints: [at]});
        await send("Input.dispatchTouchEvent", {type: "touchEnd", touchPoints: []});
      } else {
        for (const type of ["mousePressed", "mouseReleased"]) {
          await send("Input.dispatchMouseEvent", {type, ...at, button, modifiers, clickCount: 1});
        }
      }
    }
    async function press(key, modifiers = 0) {
      const windowsVirtualKeyCode = {Enter: 13, Escape: 27, Tab: 9}[key];
      await send("Input.dispatchKeyEvent", {type: key === "Enter" ? "keyDown" : "rawKeyDown", key, code: key,
        windowsVirtualKeyCode, modifiers, text: key === "Enter" ? "\r" : undefined});
      await send("Input.dispatchKeyEvent", {type: "keyUp", key, code: key, windowsVirtualKeyCode, modifiers});
    }
    async function open(selector, keyboard = false) {
      const link = q(selector);
      await evaluate(link + '.scrollIntoView({block: "center", behavior: "instant"})');
      const origin = await evaluate(`({url: location.href, scroll: scrollY, history: history.length, alt: ${link}.dataset.screenshotDescription ?? ${link}.querySelector("img")?.alt})`);
      if (keyboard) {
        await evaluate(link + ".focus({preventScroll: true})");
        await press("Enter");
      } else {
        await activate(await point(selector));
      }
      await until(() => evaluate(`${viewer}?.open && ${img}.complete && ${img}.naturalWidth > 0 && ${img}.src === ${link}.href`),
        "Open and decode the linked screenshot for " + selector);
      // The browser clears "open" before it delivers the close event that restores the reading position.
      await evaluate(`window.viewerCloseDelivered = false;
        ${viewer}.addEventListener("close", () => { window.viewerCloseDelivered = true; }, {once: true})`);
      assert.equal(await evaluate(img + ".alt"), origin.alt);
      assert.equal(await evaluate(`document.activeElement === ${q(close)}`), true);
      return origin;
    }
    async function assertReturned(selector, origin) {
      await until(() => evaluate(`window.viewerCloseDelivered && !${viewer}?.open && document.activeElement === ${q(selector)} && scrollY === ${origin.scroll}`),
        "Return focus and the reading position to " + selector);
      assert.deepEqual(await evaluate('({url: location.href, scroll: scrollY, history: history.length})'),
        {url: origin.url, scroll: origin.scroll, history: origin.history});
    }
    async function assertSize(original) {
      await until(() => evaluate(`${q(zoom)}.getAttribute("aria-pressed") === "${original}"`), "Change the zoom state");
      const size = await evaluate(`({w: ${img}.clientWidth, h: ${img}.clientHeight, naturalW: ${img}.naturalWidth,
        naturalH: ${img}.naturalHeight, availableW: ${stage}.clientWidth, availableH: ${stage}.clientHeight})`);
      if (original) {
        assert.deepEqual([size.w, size.h], [size.naturalW, size.naturalH], "Display every source pixel");
      } else {
        assert.ok(size.w <= size.availableW && size.h <= size.availableH, "Fit the entire image " + JSON.stringify(size));
        assert.ok(Math.abs(size.w - size.h * size.naturalW / size.naturalH) < 2, "Preserve the screenshot's aspect ratio");
      }
    }
    await send("Emulation.setDeviceMetricsOverride", {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});

    await t.test("the prototype paints at its final height before its script arrives", async () => {
      await send("Network.enable");
      const state = () => evaluate(`({
        height: ${q("#feedback-title")}.getBoundingClientRect().height,
        request: ${q("#design-request")}.checkVisibility(),
        workspaceHeader: ${q("#feedback-title .workspace-header-capture")}.checkVisibility(),
        story: ${q("#homepage-preview .prototype-story")}.innerText,
        preview: ${q("#homepage-preview")}.checkVisibility()
      })`);
      for (const width of [390, 1440]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 900, deviceScaleFactor: 1, mobile: width < 500});
        await send("Network.setBlockedURLs", {urls: ["*design-preview.js*"]});
        await navigate("design.html");
        const first = await state();
        assert.equal(first.workspaceHeader, true);
        assert.equal(first.request, false);
        assert.equal(first.preview, true);
        assert.match(first.story, /Working out what to build/);
        await send("Network.setBlockedURLs", {urls: []});
        await navigate("index.html");
        await navigate("design.html");
        assert.deepEqual(await state(), first);
      }
      await send("Network.disable");
    });

    await t.test("select the homepage heading and inspect its actual design change", async () => {
      await navigate("design.html");
      assert.equal(await evaluate(q("#select-heading") + ".parentElement.tagName"), "H2");
      await evaluate(q("#select-heading") + ".focus()");
      await press("Enter");
      await until(() => evaluate(q("#design-request") + ".checkVisibility()"), "The heading opens its captured agent request");
      assert.equal(await evaluate("document.activeElement.id"), "back-to-prototype");
      await press("Enter");
      await until(() => evaluate("document.activeElement?.id === 'select-heading'"), "Return focus to the selected HTML element");

      await evaluate(q("#show-source") + ".click()");
      assert.equal(await evaluate(q("#source-comparison") + ".checkVisibility()"), true);
      assert.equal(await evaluate(q("#visual-comparison") + ".checkVisibility({visibilityProperty: true})"), false);
      const diffLink = '#source-comparison a';
      const location = await open(diffLink, true);
      await press("Escape");
      await assertReturned(diffLink, location);
      await evaluate(q("#show-preview") + ".click()");
      assert.equal(await evaluate(q("#visual-comparison") + ".checkVisibility()"), true);
    });

    await t.test("Changes keeps the preview height as the comparison reflows", async () => {
      await navigate("design.html");
      const heightOf = selector => evaluate(q(selector) + ".getBoundingClientRect().height");
      for (const width of [390, 768, 1440]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 900, deviceScaleFactor: 1, mobile: width < 500});
        const previewHeight = await heightOf("#visual-comparison");
        const sectionHeight = await heightOf("#design-comparison");
        await evaluate(q("#show-source") + ".click()");
        assert.equal(await heightOf("#source-comparison"), previewHeight, `Changes at ${width}px`);
        assert.equal(await heightOf("#design-comparison"), sectionHeight);
        const linesFit = await evaluate(`(() => {
          const lines = [...document.querySelectorAll(".source-diff code")];
          return lines.length > 0 && lines.every(line => line.scrollWidth <= line.clientWidth);
        })()`);
        assert.ok(linesFit, `Diff lines fit at ${width}px`);
        const bandEdges = await evaluate(`(() => {
          const panel = document.getElementById("source-comparison");
          const band = panel.querySelector("ins").getBoundingClientRect();
          const left = panel.getBoundingClientRect().left + panel.clientLeft;
          return {leftGap: band.left - left, rightGap: left + panel.clientWidth - band.right};
        })()`);
        assert.ok(Math.abs(bandEdges.leftGap) < 1 && Math.abs(bandEdges.rightGap) < 1,
          `Added lines fill the panel at ${width}px`);
        assert.equal(await heightOf("#show-source"), await heightOf("#show-preview"));
        await evaluate(q("#show-preview") + ".click()");
        assert.equal(await heightOf("#visual-comparison"), previewHeight);
      }
    });

    await t.test("review the discussion and keep one of the agent's three layout proposals", async () => {
      await navigate("design.html#design-variations");
      const discussion = ".variation-chat a";
      const origin = await open(discussion, true);
      await press("Escape");
      await assertReturned(discussion, origin);

      async function checkLayout(id, name, position) {
        assert.equal(await evaluate(q("#variation-preview") + ".dataset.layout"), id);
        assert.equal(await evaluate(q("#variation-count") + ".textContent"), position);
        assert.equal(await evaluate(q("#variation-name") + ".textContent"), name);
        assert.equal(await evaluate(q('.variation-proposals [aria-pressed="true"]') + ".dataset.layout"), id);
        assert.equal(await evaluate(q(".variation-app-header") + ".getAttribute('href')"), "assets/layout-" + id + ".webp");
        if (await evaluate(q(".variation-capture") + ".checkVisibility()")) {
          await until(() => evaluate(q(".variation-capture img") + ".complete && " + q(".variation-capture img") + ".naturalWidth > 0"), "Load the matching app capture");
        }
      }
      await checkLayout("under-heading", "Under the heading", "1 / 3");
      await evaluate(q("#next-variation") + ".focus()");
      await press("Enter");
      await checkLayout("image-first", "Image first", "2 / 3");
      await press("Enter");
      await checkLayout("in-text", "In the text", "3 / 3");
      await evaluate(q("#keep-variation") + ".click()");
      assert.equal(await evaluate(q(".variation-steps") + ".hidden"), true);
      assert.match(await evaluate(q("#variation-name") + ".textContent"), /Kept.*In the text/);
      await evaluate(q("#keep-variation") + ".click()");
      assert.equal(await evaluate(q(".variation-steps") + ".hidden"), false);
      await checkLayout("in-text", "In the text", "3 / 3");
      await evaluate(q("#next-variation") + ".click()");
      await checkLayout("under-heading", "Under the heading", "1 / 3");
      await evaluate(q("#previous-variation") + ".click()");
      await checkLayout("in-text", "In the text", "3 / 3");
      assert.equal(await evaluate("history.length"), origin.history, "Comparing proposals preserves browser history");
      for (const width of [1440, 768, 390, 320]) {
        await send("Emulation.setDeviceMetricsOverride", {width, height: 800, deviceScaleFactor: 1, mobile: width < 500});
        for (const [index, id, title] of [[0, "under-heading", "Under the heading"], [1, "image-first", "Image first"], [2, "in-text", "In the text"]]) {
          const option = '.variation-proposals button[data-layout="' + id + '"]';
          await evaluate(q(option) + '.scrollIntoView({block:"center", behavior:"instant"})');
          await activate(await point(option));
          await checkLayout(id, title, (index + 1) + " / 3");
          assert.ok(await evaluate("document.documentElement.scrollWidth <= innerWidth"));
          assert.equal(await evaluate(q(".variation-capture") + ".checkVisibility()"), width > 560);
          assert.equal(await evaluate(q(".variation-responsive-design") + ".checkVisibility()"), width <= 560);
        }
        const keep = q("#keep-variation");
        for (const label of ["Keep this", "Compare again"]) {
          await evaluate(keep + '.scrollIntoView({block:"center", behavior:"instant"})');
          const control = await evaluate(`(() => {
            const button = ${keep}, target = button.getBoundingClientRect();
            const face = button.querySelector("span").getBoundingClientRect();
            return {label: button.textContent, height: target.height, face: face.height, inset: face.top - target.top,
              point: {x: target.left + target.width / 2, y: target.top + 2}};
          })()`);
          assert.equal(control.label, label);
          assert.equal(control.face, 24, "Use the desktop app’s compact control size");
          if (width <= 768) assert.ok(control.height >= 44 && control.inset > 2, "Keep the phone tap area around the label");
          await activate(control.point);
          assert.equal(await evaluate(q(".variation-steps") + ".hidden"), label === "Keep this");
        }
        const header = ".variation-app-header";
        const zoomed = await open(header, true);
        await press("Escape");
        await assertReturned(header, zoomed);
      }
      await send("Emulation.setDeviceMetricsOverride", {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
    });

    await t.test("both homepage revisions render HTML text at native scale", async () => {
      await navigate("index.html");
      const story = await evaluate(q("#origin .founder-opening") + ".textContent");
      await navigate("design.html");
      assert.deepEqual(await evaluate("Array.from(document.querySelectorAll('.prototype-story'), entry => entry.textContent)"),
        Array(4).fill(story), "Every layout uses the actual homepage excerpt");
      assert.deepEqual(await evaluate("Array.from(document.querySelectorAll('.comparison-panes .prototype'), entry => Boolean(entry.querySelector('.prototype-art')))"),
        [false, true]);
      for (const side of ["before", "after"]) {
        await navigate("homepage-prototype.html#" + side);
        assert.equal(await evaluate(q("#origin-title") + ".textContent"), "Why I built PeerSpec");
        assert.equal(await evaluate(q(".founder-illustration") + ".checkVisibility()"), side === "after");
        assert.equal(await evaluate(q("#origin-title") + ".hasAttribute('role')"), false);
        assert.equal(await evaluate("getComputedStyle(document.querySelector('main')).transform"), "none");
      }
    });

    await t.test("desktop zooms from a full-resolution file and closes by button, Escape or the background", async () => {
      await navigate("index.html");
      const workspaceBounds = () => evaluate(`(() => {
        const {left, width} = ${q(workspace)}.getBoundingClientRect();
        return {left, width};
      })()`);
      const bounds = await workspaceBounds();
      const origin = await open(workspace);
      assert.match(await evaluate(q(workspace + " img") + ".currentSrc"), /workspace-overview[^/]*\.webp$/);
      assert.deepEqual(await workspaceBounds(), bounds, "Opening a screenshot keeps the page in place");
      assert.notEqual(await evaluate(q(workspace + " img") + ".currentSrc"), await evaluate(img + ".src"), "Open the full image from its thumbnail");
      await assertSize(false);
      await press("Tab", 8);
      assert.equal(await evaluate(`document.activeElement === ${q(zoom)}`), true, "The zoom control is reachable from Close");
      await press("Enter");
      await assertSize(true);
      await activate(await point(".screenshot-stage img"));
      await assertSize(false);
      await activate(await point(".screenshot-stage img"));
      await assertSize(true);
      assert.ok(await evaluate(`${stage}.scrollLeft > 0 && ${stage}.scrollTop > 0`), "Zoom on the clicked area");
      await activate(await point(zoom));
      await assertSize(false);
      await activate(await point(close));
      await assertReturned(workspace, origin);

      // The two-project file browser is 904 px tall at its original size.
      await send("Page.navigate", {url: new URL("#repo-files-title", home).href});
      const guideLocation = new URL("workbench.html#repo-files-title", home).href;
      await until(() => evaluate(`location.href === ${JSON.stringify(guideLocation)} && document.readyState === "complete"`),
        "The old homepage bookmark opens the repository example in the writing guide");
      await send("Emulation.setDeviceMetricsOverride", {width: 1440, height: 1080, deviceScaleFactor: 1, mobile: false});
      const files = 'main a[href="assets/specification-files.webp"]';
      const belowFold = await open(files, true);
      assert.ok(belowFold.scroll > 0, "The opener is below the fold");
      assert.equal(await evaluate(q(zoom) + ".hidden"), true, "A small original already fits");
      await press("Escape");
      await assertReturned(files, belowFold);
      const keyboardOrigin = await open(files, true);
      await press("Enter");
      await assertReturned(files, keyboardOrigin);
      const backgroundOrigin = await open(files);
      await activate({x: 20, y: 20});
      await assertReturned(files, backgroundOrigin);
    });

    await t.test("Docs opens the app guide, links to each task and enlarges real examples", async () => {
      for (const width of [1440, 390]) {
        touch = width === 390;
        await send("Emulation.setDeviceMetricsOverride", {width, height: 844, deviceScaleFactor: 1, mobile: touch});
        await send("Emulation.setTouchEmulationEnabled", {enabled: touch});
        await navigate("index.html");
        if (touch) await activate(await point(".menu-toggle"));
        const docs = '#site-menu a[href="docs.html"]';
        await until(() => evaluate(q(docs) + ".checkVisibility()"), "Docs is available in the main menu");
        await activate(await point(docs));
        await until(() => evaluate('location.pathname.endsWith("/docs.html") && document.readyState === "complete"'),
          "Open the getting started guide");
        assert.ok(await evaluate(`[...document.querySelectorAll("article section")].every(section =>
          section.id && document.querySelector('.guide-index a[href="#' + section.id + '"]')?.checkVisibility())`),
          "Every guide section has a visible shortcut");
        assert.ok(await evaluate("document.documentElement.scrollWidth <= innerWidth"), "Guide fits the window");
        const existing = '.guide-index a[href="#existing-code"]';
        await evaluate(q(existing) + '.scrollIntoView({block: "center"})');
        await activate(await point(existing));
        await until(() => evaluate('location.hash === "#existing-code" && document.querySelector("#existing-code:target pre").getBoundingClientRect().top < innerHeight'),
          "The project discussion example is reachable from the guide");
        assert.ok(await evaluate('document.querySelector("#existing-code pre").scrollWidth <= document.querySelector("#existing-code pre").clientWidth'),
          "The example prompt wraps within the reading column");
        const review = '.guide-index a[href="#review"]';
        await evaluate(q(review) + '.scrollIntoView({block: "center"})');
        await activate(await point(review));
        await until(() => evaluate('location.hash === "#review" && document.querySelector("#review:target h2").getBoundingClientRect().top < innerHeight / 2'),
          "The review link lands on its heading");
        const example = "#review figure a";
        await until(() => evaluate(q(example + " img") + ".naturalWidth > 0"), "Review screenshot loads");
        assert.equal(await evaluate(q(example + " img") + '.currentSrc.split("/").pop()'),
          touch ? "guide-review-card.webp" : "guide-review-diff.webp");
        const origin = await open(example, !touch);
        await assertSize(false);
        if (touch) await activate(await point(close));
        else await press("Escape");
        await assertReturned(example, origin);
        const reference = '.guide-index a[href="plugin-api.html"]';
        await evaluate(q(reference) + '.scrollIntoView({block: "center"})');
        await activate(await point(reference));
        await until(() => evaluate('location.pathname.endsWith("/plugin-api.html") && document.readyState === "complete"'),
          "Keep the plugin reference accessible");
        assert.ok(await evaluate(q('.guide-index a[href="docs.html"]') + ".checkVisibility()"));
      }
    });

    await t.test("mobile taps and pans an original, then opens a different responsive crop", async () => {
      touch = true;
      await send("Emulation.setDeviceMetricsOverride", {width: 390, height: 780, deviceScaleFactor: 2, mobile: true});
      await send("Emulation.setTouchEmulationEnabled", {enabled: true});
      await navigate("index.html");
      const origin = await open(workspace);
      assert.match(await evaluate(q(workspace + " img") + ".currentSrc"), /workspace-shipment-requirement\.webp$/);
      await activate(await point(zoom));
      await assertSize(true);
      const start = await evaluate(stage + ".scrollLeft");
      await send("Input.dispatchTouchEvent", {type: "touchStart", touchPoints: [{x: 290, y: 450}]});
      for (const x of [260, 230, 200, 170]) {
        await send("Input.dispatchTouchEvent", {type: "touchMove", touchPoints: [{x, y: 450}]});
      }
      await evaluate(`window.panFinished = false; ${stage}.addEventListener("scrollend", () => window.panFinished = true, {once: true})`);
      await send("Input.dispatchTouchEvent", {type: "touchEnd", touchPoints: []});
      await until(() => evaluate(`window.panFinished && ${stage}.scrollLeft > ${start}`), "Pan across the original image");
      await activate(await point(zoom));
      await assertSize(false);
      await activate({x: 195, y: 100});
      await assertReturned(workspace, origin);

      const feature = '.feature-index a[href="android.html"]';
      assert.equal(await evaluate(q('img[src*="android-guest-checkout"]')), null, "Keep the phone example off the homepage");
      await evaluate(q(feature) + '.scrollIntoView({block: "center"})');
      await activate(await point(feature));
      await until(() => evaluate('location.pathname.endsWith("/android.html") && document.readyState === "complete"'),
        "The homepage feature opens the Android page");
      const android = 'main a[href="assets/android-guest-checkout.webp"]';
      const phoneOrigin = await open(android);
      assert.match(await evaluate(q(android + " img") + ".currentSrc"), /android-guest-checkout-detail\.webp$/);
      assert.ok(await evaluate(`(() => {
        const detail = ${q(android + " img")};
        return detail.naturalWidth === Number(detail.getAttribute("width")) && detail.naturalHeight === Number(detail.getAttribute("height"));
      })()`), "Reserve the correct space for the Android detail before it loads");
      assert.deepEqual(await evaluate(`[${img}.naturalWidth, ${img}.naturalHeight]`), [1080, 2400], "Open the complete Android conversation");
      await activate(await point(close));
      await assertReturned(android, phoneOrigin);

      const setup = 'main a[href="download.html#android"]';
      await evaluate(q(setup) + '.scrollIntoView({block: "center"})');
      await activate(await point(setup));
      await until(() => evaluate('location.href.endsWith("/download.html#android") && document.querySelector("#android:target") !== null'),
        "The pairing link opens Android setup on Download");
      await send("Page.navigate", {url: new URL("#android", home).href});
      await until(() => evaluate('location.pathname.endsWith("/android.html") && document.readyState === "complete"'),
        "The old Android bookmark opens the dedicated page");

      await navigate("design.html#feedback-title");
      const review = 'main a[href="assets/homepage-design-request.webp"]';
      const reviewOrigin = await open(review);
      assert.match(await evaluate(q(review + " img") + ".currentSrc"), /homepage-design-request-mobile\.webp$/);
      await activate(await point(close));
      await assertReturned(review, reviewOrigin);
    });

    await t.test("modified clicks open separate image tabs and links work with page JavaScript disabled", async () => {
      touch = false;
      await send("Emulation.setDeviceMetricsOverride", {width: 1440, height: 900, deviceScaleFactor: 1, mobile: false});
      await send("Emulation.setTouchEmulationEnabled", {enabled: false});
      await navigate("index.html");
      const asset = await evaluate(q(workspace) + ".href");
      const opened = new Set([targetId]);
      for (const [modifiers, button] of [[process.platform === "darwin" ? 4 : 2, "left"], [0, "middle"]]) {
        await activate(await point(workspace), modifiers, button);
        let tab;
        await until(async () => {
          const {targetInfos} = await browser.send("Target.getTargets");
          tab = targetInfos.find(target => target.url === asset && !opened.has(target.targetId));
          return tab;
        }, "A modified click opens the linked asset in another tab");
        opened.add(tab.targetId);
        await browser.send("Target.closeTarget", {targetId: tab.targetId});
        assert.equal(await evaluate(viewer + "?.open ?? false"), false);
        assert.equal(await evaluate("location.href"), home.href);
      }
      await send("Emulation.setScriptExecutionDisabled", {value: true});
      await navigate("workbench.html");
      await navigate("index.html");
      await activate(await point(workspace));
      await until(() => evaluate(`location.href === ${JSON.stringify(asset)} && document.contentType === "image/webp"`),
        "With JavaScript off, the homepage links directly to the original image");
    });
  } finally {
    browser?.close();
    if (child.exitCode === null) child.kill();
    await stopped;
    await rm(profile, {recursive: true, force: true, maxRetries: 4, retryDelay: 100});
  }
});

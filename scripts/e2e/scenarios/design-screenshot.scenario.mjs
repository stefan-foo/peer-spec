// SPEC-024 T4.3, T4.5 (REQ-183, REQ-181.2; SCN-476 complete, SCN-487): the pictures of a design request.
// Three places sent to your agent post one discussion "3 places" whose message carries one picture of the
// screen: it is the design's CSS size, a colour sampled in it matches the same point of a window capture,
// the transcript shows it as a thumbnail named by its screen at the transcript's size, and the fake Codex
// receives its optional file reference without forced image input. With the debug-only
// capture failure switch (`PEER_SPEC_DEBUG_DESIGN_CAPTURE_FAILURE`) a request is still sent, its message says
// "No picture of ‹screen›: ‹reason›" and the agent context says the same (needs the fake-codex binary).

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { TRANSCRIPT, transcriptShows } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { PANEL, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";
import { DESIGN_FRAME, DIALOG, DIALOG_FIELD, SELECT, TRAY, chooseMenuEntry, chooseSelectionMenuEntry, dialogState, enterDesignMode, inDesign, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-screenshot";
export const description =
  "a design request keeps its picture and thumbnail locally without automatic image input; capture failures remain explicit (needs the fake-codex binary)";

const MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] }];
/** The `#side` panel's background in the fixture (`#e8eefc`). */
const SIDE_COLOUR = [232, 238, 252];
/** How far two samples of one colour may differ per channel (colour management, rounding). */
const COLOUR_TOLERANCE = 6;
const FAILURE_VARIABLE = "PEER_SPEC_DEBUG_DESIGN_CAPTURE_FAILURE";
const FAILURE_LINE = `No picture of ${SELECT}: the capture failed (simulated)`;
const CLOSE_UP_FAILURE_LINE = `No close-up of place 1 on ${SELECT}: the capture failed (simulated)`;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);

/** The `turn/start` requests the fake received. */
const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

async function select(window, selector, quote) {
  await pickElement(window, selector, `the dialog on ${selector}`, async () => (await dialogState(window))?.quote.includes(quote) ?? false);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
}

async function say(window, text) {
  await window.type(text);
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes(${JSON.stringify(text)})`));
}

/** The newest discussion's first message, read from the core. */
async function newestRequestMessage(window, specificationId) {
  const page = await invoke(window, "discussion_summaries", { specification_id: specificationId, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  check(page.items.length > 0, "The specification has no discussion.");
  return (await invoke(window, "message_page", { conversation_id: page.items[0].id, after: 0 })).messages[0];
}

/** The RGB of pixel (`x`, `y`) of the PNG or JPEG `bytes`, decoded in the page (its policy allows no data: image). */
function samplePixel(window, bytes, x, y) {
  return window.evaluate(`(async () => {
    const bytes = Uint8Array.from(atob(${JSON.stringify(Buffer.from(bytes).toString("base64"))}), (character) => character.charCodeAt(0));
    const image = await createImageBitmap(new Blob([bytes]));
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0);
    return [...context.getImageData(${Math.round(x)}, ${Math.round(y)}, 1, 1).data].slice(0, 3);
  })()`);
}

const close = (a, b) => a.every((channel, index) => Math.abs(channel - b[index]) <= COLOUR_TOLERANCE);

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests, models: MODELS, localImages: true });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith("E2E-001-reading-fixture"));
  // Wide enough that the design beside the navigator and the pinned panel is over 600 px: narrower, the
  // fixture hides its #side panel, the colour sampled below.
  await window.emulateViewport(1400, 820);
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);
  await window.click('.design-bar .design-bar-text-button[aria-haspopup="menu"]');
  await window.waitForSelector('[role="menu"]');
  await chooseMenuEntry(window, "Laptop");
  await window.waitUntil("the scaled laptop design", () => window.evaluate(`document.querySelector(".design-size-name")?.textContent === "Laptop" && document.querySelector(".design-size-scale") !== null`));

  // SCN-476: three places to your agent.
  await select(window, "#pay", "Button “Pay”");
  await setRecipient(window, DIALOG, "own_agent");
  await say(window, "one");
  await chooseSelectionMenuEntry(window, "Another place");
  await select(window, "#total", "Paragraph");
  await say(window, "two");
  await chooseSelectionMenuEntry(window, "Another place");
  await select(window, "#back", "Button “Back”");
  await say(window, "three");
  // Observe every resize/paint through capture and posting. A clipped Chromium screenshot used
  // to change the main viewport for each screen/close-up and briefly cover the navigator.
  await window.evaluate(`(() => {
    const frame = document.querySelector(${JSON.stringify(DESIGN_FRAME)});
    const navigator = document.querySelector("#shell-navigator");
    const sample = () => ({
      width: innerWidth, height: innerHeight,
      navigator: navigator.dataset.state,
      sameFrame: document.querySelector(${JSON.stringify(DESIGN_FRAME)}) === frame && frame.isConnected,
      frameLeft: document.querySelector(${JSON.stringify(DESIGN_FRAME)})?.getBoundingClientRect().left,
      frameWidth: document.querySelector(${JSON.stringify(DESIGN_FRAME)})?.getBoundingClientRect().width,
      src: document.querySelector(${JSON.stringify(DESIGN_FRAME)})?.src,
    });
    const initial = sample();
    const changes = [];
    const check = () => {
      const next = sample();
      if (JSON.stringify(next) !== JSON.stringify(initial)) changes.push(next);
    };
    let animation;
    const paint = () => { check(); animation = requestAnimationFrame(paint); };
    addEventListener("resize", check);
    animation = requestAnimationFrame(paint);
    window.designCaptureLayout = { initial, changes, stop: () => {
      cancelAnimationFrame(animation); removeEventListener("resize", check); check();
      return { initial, changes };
    } };
  })()`);
  // Where the frame is drawn and the design's CSS size of its part the floating Discussions panel leaves
  // visible, which the picture must match.
  const frame = await window.evaluate(`(() => {
    const box = document.querySelector(".design-frame-box").getBoundingClientRect();
    const stage = document.querySelector(".design-stage");
    const covered = parseFloat(stage.style.getPropertyValue("--design-covered-right")) || 0;
    const right = Math.min(box.right, stage.getBoundingClientRect().right - covered);
    const iframe = document.querySelector(${JSON.stringify(DESIGN_FRAME)});
    const scale = box.width / iframe.offsetWidth;
    return { x: box.left, y: box.top, width: Math.round((right - box.left) / scale), height: iframe.offsetHeight, scale, covered, ratio: devicePixelRatio };
  })()`);
  await window.screenshot("01-three-places");
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)) && (await window.evaluate(`document.querySelector(${JSON.stringify(TRAY)}) === null`)), { timeout: 30_000 });
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 60_000 });
  const layout = await window.evaluate(`window.designCaptureLayout.stop()`);
  check(layout.initial.navigator === "column", `The regression needs a pinned navigator: ${JSON.stringify(layout)}.`);
  check(layout.changes.length === 0, `Sending a design request changed its viewport, frame or navigator: ${JSON.stringify(layout)}.`);
  await window.waitUntil("the posted places without element frames", () => window.evaluate(`(() => {
    const places = [...document.querySelectorAll('.design-mark[data-kind="discussion"]:not([data-area])')];
    return places.length === 3 && places.every((place) => getComputedStyle(place).borderTopWidth === "0px");
  })()`), { timeout: 20_000 });

  const message = await newestRequestMessage(window, specification.id);
  // One picture of the screen, plus a close-up of each pointed place.
  const screens = message.design_pictures.filter((item) => item.place === null);
  check(screens.length === 1 && message.design_pictures.every((item) => item.place === null || item.place >= 1),
    `The message has ${JSON.stringify(message.design_pictures)}; expected one screen picture and close-ups of places.`);
  const [picture] = screens;
  check(picture.screen_path === SELECT && "Attached" in picture.content, `The picture is ${JSON.stringify(picture)}.`);
  const attachment = message.attachments.find((item) => item.id === picture.content.Attached.attachment_id);
  check(attachment !== undefined, "The picture's attachment is not on the message.");
  console.log(`    picture ${attachment.name} ${String(attachment.width)} x ${String(attachment.height)} ${attachment.media_type} ${String(attachment.bytes)} bytes; visible frame ${String(frame.width)} x ${String(frame.height)} at scale ${String(frame.scale)} (${String(frame.covered)} px covered by the panel), device ratio ${String(frame.ratio)}`);
  check(Math.abs(attachment.width - frame.width) <= 1 && Math.abs(attachment.height - frame.height) <= 1,
    `The picture is ${String(attachment.width)} x ${String(attachment.height)}; the visible design is ${String(frame.width)} x ${String(frame.height)} CSS px.`);

  // A colour of the picture matches the same point of a window capture (and the fixture's CSS).
  const bytes = readFileSync(join(app.runDirectory, "data", "objects", attachment.digest.slice(0, 2), attachment.digest));
  const side = await inDesign(window, `(() => { const rect = document.getElementById("side").getBoundingClientRect(); return { x: rect.left + rect.width / 2, y: rect.top + rect.height - 4, shown: rect.width > 0 }; })()`);
  check(side.shown, `The design hides #side at ${String(frame.width)} CSS px; the sampled colour needs it.`);
  const inPicture = await samplePixel(window, bytes, side.x, side.y);
  const { data: windowCapture } = await window.send("Page.captureScreenshot", { format: "png" });
  const inWindow = await samplePixel(window, Buffer.from(windowCapture, "base64"), (frame.x + side.x * frame.scale) * frame.ratio, (frame.y + side.y * frame.scale) * frame.ratio);
  console.log(`    sampled #side: picture ${JSON.stringify(inPicture)}, window ${JSON.stringify(inWindow)}`);
  check(close(inPicture, inWindow), `The picture's colour ${JSON.stringify(inPicture)} differs from the window's ${JSON.stringify(inWindow)}.`);
  check(close(inPicture, SIDE_COLOUR), `The picture's colour ${JSON.stringify(inPicture)} is not the design's ${JSON.stringify(SIDE_COLOUR)}.`);

  // The agent gets the request and optional picture references, without generated image input.
  const turn = turnStarts(requests)[0];
  check(JSON.stringify(turn).includes("peerspec_design_request"), "The turn does not carry the design request.");
  const images = turn.params.input.filter((item) => item.type === "localImage");
  check(images.length === 0, `The turn received ${images.length} generated pictures without requesting them.`);
  const context = turn.params.additionalContext?.peerspec_design_request;
  const requestContext = typeof context?.value === "string" ? JSON.parse(context.value) : null;
  check(requestContext?.images?.length === message.design_pictures.length &&
    requestContext.images.every((item) => item.given_as_image === false),
    `The request context misreports automatic picture delivery: ${JSON.stringify(requestContext)}.`);

  // The message shows the thumbnail, named by its screen, at the transcript's size.
  await showPanelList(window);
  await window.waitUntil("a row listing 3 places", () => window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].some((row) => row.textContent.includes("3 places"))`), { timeout: 20_000 });
  await window.evaluate(`[...document.querySelectorAll('${PANEL} [role=option]')].find((row) => row.textContent.includes("3 places")).click()`);
  await transcriptShows(window, "three");
  const tile = await window.waitUntil("the picture's thumbnail to load", () => window.evaluateInFrame(TRANSCRIPT, `(() => {
    const tile = document.querySelector('[title="Picture of ${SELECT}"]');
    const image = tile?.querySelector("img");
    if (!image || !image.complete || image.naturalWidth === 0) return null;
    const rect = image.getBoundingClientRect();
    return { label: tile.getAttribute("aria-label"), width: rect.width, height: rect.height, naturalWidth: image.naturalWidth, naturalHeight: image.naturalHeight };
  })()`), { timeout: 20_000 });
  console.log(`    thumbnail ${JSON.stringify(tile)}`);
  check(tile.naturalWidth === attachment.width && tile.naturalHeight === attachment.height, `The thumbnail's image is ${String(tile.naturalWidth)} x ${String(tile.naturalHeight)}.`);
  // The screen picture and the places' close-ups are a grid of 132 x 96 tiles (1 px border); a single
  // picture would be fitted into 240 x 180.
  const fit = Math.min(1, 240 / attachment.width, 180 / attachment.height);
  const expected = message.attachments.length > 1 ? { width: 130, height: 94 } : { width: attachment.width * fit, height: attachment.height * fit };
  check(Math.abs(tile.width - expected.width) <= 1 && Math.abs(tile.height - expected.height) <= 1,
    `The thumbnail is drawn at ${String(tile.width)} x ${String(tile.height)}; expected ${String(expected.width)} x ${String(expected.height)}.`);
  await window.screenshot("02-thumbnail");

  // SCN-487: a failed capture still sends; the message and the agent context say which picture is missing.
  process.env[FAILURE_VARIABLE] = "1";
  try {
    await app.restart();
  } finally {
    delete process.env[FAILURE_VARIABLE];
  }
  const restarted = app.window;
  await restarted.waitForName("E2E-001-reading-fixture", { role: "treeitem", timeout: 30_000 });
  await openDesign(restarted, SELECT);
  await showDiscussionsPanel(restarted);
  await pinDiscussionsPanel(restarted);
  await enterDesignMode(restarted);
  await select(restarted, "#pay", "Button “Pay”");
  await setRecipient(restarted, DIALOG, "own_agent");
  await say(restarted, "darker");
  await restarted.press("Enter");
  await restarted.waitUntil("the request to post", async () => !(await dialogOpen(restarted)), { timeout: 30_000 });
  await restarted.waitUntil("the second turn", () => turnStarts(requests).length === 2, { timeout: 60_000 });
  const failed = await newestRequestMessage(restarted, specification.id);
  check(failed.attachments.length === 0, "A failed capture attached a picture.");
  // The screen picture and the place's close-up are both missing.
  const missing = (place) => ({ screen_path: SELECT, variant: null, place, role: "Request", content: { Missing: { reason: "the capture failed (simulated)" } } });
  check(JSON.stringify(failed.design_pictures) === JSON.stringify([missing(null), missing(1)]),
    `The failed request's pictures are ${JSON.stringify(failed.design_pictures)}.`);
  check(JSON.stringify(turnStarts(requests)[1]).includes(FAILURE_LINE), `The agent context does not say "${FAILURE_LINE}".`);
  await restarted.waitForSelector(`${PANEL} .discussions-panel-thread`, { timeout: 20_000 }).catch(() => undefined);
  await transcriptShows(restarted, FAILURE_LINE);
  await transcriptShows(restarted, CLOSE_UP_FAILURE_LINE);
  await restarted.screenshot("03-no-picture");
}

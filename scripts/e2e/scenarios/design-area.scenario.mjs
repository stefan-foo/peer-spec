// SPEC-024 T4.7 (SCN-565 on one design; REQ-236, REQ-182.1, REQ-183.1): the Area tool. Area (R) in the design
// bar takes the pointer above the frame; dragging over the design selects the area and opens the dialog
// "Area · select.html" with the area's starters and only Describe, Variations and Another place in its strip; the dialog
// stays inside the window at 900 px, light and dark. The request sent to your agent has one picture with the
// area drawn (its tint inside the region, the design's white outside), the agent context names the place as
// an Area, and after an edit above it the discussion stays attached to the new first start tag with the
// same region, drawn again at its region (needs the fake-codex binary).

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel } from "./fixture-project.mjs";
import {
  AREA_TOOL,
  DIALOG,
  DIALOG_FIELD,
  SELECT,
  SELECT_TOOL,
  dialogState,
  designElementPoint,
  dragOverDesign,
  enterDesignMode,
  inDesign,
  installSelectFixture,
  layoutProblems,
  openDesign,
  openDesignRequest,
} from "./design-steps.mjs";

export const name = "design-area";
export const description =
  "the Area tool: R and the bar's Area take the pointer, a drag opens the dialog on the area, the request's picture shows the area drawn, the agent context names an Area, and the area's discussion survives an edit above it (needs the fake-codex binary)";

const MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] }];
const AREA_STARTERS = ["Simplify this part", "Make it easier to scan", "Match the rest of the design"];
const WHITE = [255, 255, 255];
/** How far two samples of one colour may differ per channel (colour management, rounding). */
const COLOUR_TOLERANCE = 6;

const check = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};
const pressed = (window, selector) => window.evaluate(`document.querySelector(${JSON.stringify(selector)})?.getAttribute("aria-pressed") === "true"`);
const dialogOpen = (window) => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`);
const close = (a, b) => a.every((channel, index) => Math.abs(channel - b[index]) <= COLOUR_TOLERANCE);

/** The `turn/start` requests the fake received. */
const turnStarts = (requests) =>
  existsSync(requests)
    ? readFileSync(requests, "utf8").split("\n").filter((line) => line.includes('"turn/start"')).map((line) => JSON.parse(line))
    : [];

/** The RGB of pixel (`x`, `y`) of the PNG or JPEG `bytes`, decoded in the page. */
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

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  const requests = join(app.runDirectory, "codex-requests.jsonl");
  await installFakeProvider(app, "Noted.", { requests, models: MODELS, localImages: true });
  await invoke(window, "discover_agent", { operation_id: randomUUID() });
  const catalog = await invoke(window, "catalog_view", { sort: { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] }, query: "", visibility: "Complete" });
  const specification = catalog.projects.flatMap((project) => project.specifications).find((candidate) => candidate.relative_path.endsWith(FIXTURE_SPECIFICATION));
  await window.setAppearance("Light");
  await openDesign(window, SELECT);
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  await enterDesignMode(window);

  // Area in the bar takes over from Select; R leaves it and chooses it again.
  await window.click(AREA_TOOL);
  await window.waitUntil("Area to be on and Select off", async () => (await pressed(window, AREA_TOOL)) && !(await pressed(window, SELECT_TOOL)));
  await window.press("r");
  await window.waitUntil("R to leave Area", async () => !(await pressed(window, AREA_TOOL)));
  await window.press("r");
  await window.waitUntil("R to choose Area", () => pressed(window, AREA_TOOL));
  check(await window.evaluate(`document.querySelector(".design-area-layer") !== null`), "Area does not lay its layer over the frame.");
  // The design under the layer is not hovered: the frame holds the inert tool.
  const pay = await designElementPoint(window, "#pay");
  await window.hoverAt(pay.x, pay.y);
  await window.evaluate("new Promise((resolve) => setTimeout(resolve, 300))");
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="hover"]') === null`), "An element is outlined under the Area tool.");

  // SCN-565 on one design: a drag over the empty part of the heading selects the area and opens the dialog.
  const heading = await inDesign(window, `(() => { const rect = document.getElementById("title").getBoundingClientRect(); return { left: rect.left, top: rect.top, bottom: rect.bottom }; })()`);
  const from = { x: heading.left + 180, y: heading.top + 4 };
  const to = { x: heading.left + 340, y: heading.bottom - 4 };
  await dragOverDesign(window, from, to);
  await window.waitUntil("the dialog on the area", () => dialogOpen(window), { timeout: 5_000 });
  check(await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}) === null`), "Selecting an area opened an agent request.");
  await openDesignRequest(window);
  const dialog = await dialogState(window);
  check(dialog.quote === "Area·select.html", `The quote line reads ${JSON.stringify(dialog.quote)}.`);
  check(JSON.stringify(dialog.starters) === JSON.stringify(AREA_STARTERS), `The starters are ${JSON.stringify(dialog.starters)}.`);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
  const strip = await window.evaluate(`[...document.querySelectorAll("${DIALOG} .design-tool-strip button")].map((button) => button.textContent)`);
  check(JSON.stringify(strip) === JSON.stringify(["Describe", "Variations", "Another place", "More"]), `The strip offers ${JSON.stringify(strip)}.`);
  check(await window.evaluate(`document.querySelector('${DIALOG} button[aria-label="Select parent"]') === null`), "An area offers Select parent.");
  const placeholder = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).placeholder`);
  check(placeholder === "Comment, or ask the agent about this area…", `The placeholder reads ${JSON.stringify(placeholder)}.`);
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="selection"][data-area]') !== null`), "The area is not drawn.");
  await window.screenshot("01-area-dialog");

  // The dialog stays inside the window at 900 px, light and dark.
  await window.emulateViewport(900, 600);
  await window.waitUntil("the dialog to lay out", async () => (await layoutProblems(window)).length === 0, { timeout: 5_000 }).catch(async (error) => {
    await window.screenshot("02-area-900-failed");
    throw new StepFailure(`${error.message} ${JSON.stringify(await layoutProblems(window))}`);
  });
  const pill = await dialogState(window);
  check(pill.toShown !== null && pill.toShown.length > 1, `At 900 px with the panel pinned the send pill shows ${JSON.stringify(pill.toShown)} for To.`);
  await window.screenshot("02-area-900");
  await window.setAppearance("Dark");
  await window.waitUntil("the dialog after the appearance changed", () => dialogOpen(window), { timeout: 5_000 });
  await window.screenshot("03-area-900-dark");
  await window.emulateViewport(null);
  await window.screenshot("04-area-wide-dark");
  await window.setAppearance("Light");
  await window.waitUntil("the dialog on the area again", () => dialogOpen(window), { timeout: 5_000 });

  // The request to your agent: one picture with the area drawn.
  await setRecipient(window, DIALOG, "own_agent");
  await window.click(DIALOG_FIELD);
  await window.type("Give this part more room");
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes("more room")`));
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)), { timeout: 30_000 });
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 60_000 });

  const page = await invoke(window, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  const conversationId = page.items[0].id;
  const message = (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages[0];
  check(message.design_pictures.length === 1 && "Attached" in message.design_pictures[0].content, `The message has ${JSON.stringify(message.design_pictures)}; expected one picture.`);
  const attachment = message.attachments.find((item) => item.id === message.design_pictures[0].content.Attached.attachment_id);
  check(attachment !== undefined, "The picture's attachment is not on the message.");
  const bytes = readFileSync(join(app.runDirectory, "data", "objects", attachment.digest.slice(0, 2), attachment.digest));
  const inside = await samplePixel(window, bytes, (from.x + to.x) / 2, (from.y + to.y) / 2);
  const outside = await samplePixel(window, bytes, (from.x + to.x) / 2, Math.max(2, heading.top / 2));
  console.log(`    picture ${String(attachment.width)} x ${String(attachment.height)}; inside the area ${JSON.stringify(inside)}, above it ${JSON.stringify(outside)}`);
  check(close(outside, WHITE), `The design above the area is ${JSON.stringify(outside)} in the picture, not white.`);
  check(!close(inside, outside), `The area is not drawn in the picture: ${JSON.stringify(inside)} inside, ${JSON.stringify(outside)} outside.`);
  await window.waitUntil("the area discussion's quote", () =>
    window.evaluate(`document.querySelector(".discussions-panel-thread .discussion-passage-location")?.textContent === "Area · select.html"`), { timeout: 20_000 }).catch(async () => {
    throw new StepFailure(`The thread's quote reads ${JSON.stringify(await window.evaluate(`document.querySelector(".discussions-panel-thread .discussion-passage")?.textContent ?? null`))}.`);
  });
  const turn = JSON.stringify(turnStarts(requests)[0]);
  check(/kind\W+Area/.test(turn), "The agent context does not name the place as an Area.");

  const shown = await invoke(window, "design_request_places", { conversation_id: conversationId });
  check(shown?.places.length === 1 && "Area" in shown.places[0].target, `The request's places are ${JSON.stringify(shown?.places)}.`);
  const region = shown.places[0].target.Area.region;

  // An edit above the area: the discussion stays attached to the new first start tag and keeps its region.
  const file = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, SELECT);
  const edited = readFileSync(file, "utf8").replace("<!doctype html>\n", "<!doctype html>\n<!-- edited above the area -->\n");
  writeFileSync(file, edited);
  const htmlOffset = edited.indexOf("<html");
  await window.waitUntil("the area's discussion to follow the edit", async () => {
    const places = (await invoke(window, "design_request_places", { conversation_id: conversationId }))?.places ?? [];
    const current = places[0]?.anchor.current;
    return current !== undefined && "Located" in current && "Attached" in current.Located && current.Located.Attached.range.start === htmlOffset;
  }, { timeout: 20_000 });
  const after = await invoke(window, "design_request_places", { conversation_id: conversationId });
  check(JSON.stringify(after.places[0].target.Area.region) === JSON.stringify(region), `The region changed to ${JSON.stringify(after.places[0].target)}.`);
  await window.waitUntil("the open discussion's area drawn on the edited design", () =>
    window.evaluate(`document.querySelector('.design-mark[data-kind="discussion"][data-area]') !== null`), { timeout: 20_000 });
  await window.screenshot("05-area-after-edit");
}

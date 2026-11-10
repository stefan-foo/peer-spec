// SPEC-024 T4.7 (SCN-565 on one design; REQ-236, REQ-182.1, REQ-183.1), SPEC-034 D8 and design §6: Point. Point (V,
// A or R) in the design bar outlines the element under the pointer and, dashed with a label, its nearest component;
// dragging over the design selects the area and opens the dialog "Area · select.html" with no element edits (Style,
// Text, Remove) in its "…" menu; the dialog stays inside the window at 900 px, light and dark. The request sent to
// your agent has the screen's picture with the area drawn (its tint inside the region, the design's white outside)
// and the area's close-up, and the agent context names the place as an Area. Then a click points at the Pay button
// and a drag adds a box after it; the tray holds the button as place 1, the request sends the screen's picture with
// a close-up of each (the button's shows its component), and its agent context names the Element with its
// component. Last, after an edit above the area the first discussion stays attached to the new first start tag with
// the same stored region (needs the fake-codex binary).

import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomUUID } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { FIXTURE_SPECIFICATION, addFixtureProject, pinDiscussionsPanel, setRecipient, showDiscussionsPanel } from "./fixture-project.mjs";
import {
  DIALOG,
  TRAY,
  DIALOG_FIELD,
  clickDialogField,
  dialogPlaceholder,
  POINT_TOOL,
  SELECT,
  dialogState,
  designElementPoint,
  dragOverDesign,
  enterDesignMode,
  trayChips,
  inDesign,
  installSelectFixture,
  layoutProblems,
  openDesign,
  openDesignRequest,
  selectionMenuEntries,
} from "./design-steps.mjs";

export const name = "design-area";
export const description =
  "Point: V, A and R choose it, the element under the pointer and its component are outlined, a drag opens the dialog on the area, the request's picture shows the area drawn, the agent context names an Area, and the area's discussion survives an edit above it; a click points at an element, a drag adds a box, and the request sends both with their close-ups and names the Element with its component (needs the fake-codex binary)";

const MODELS = [{ id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] }];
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
  const file = join(app.projectDirectory, ".specs", FIXTURE_SPECIFICATION, SELECT);
  const tall = readFileSync(file, "utf8").replace("</head>", "<style>body { min-height: 1600px }</style></head>");
  writeFileSync(file, tall);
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

  // The bar has Interact and Point; the bar's button, V, A and R leave Point and choose it again.
  const tools = await window.evaluate(`[...document.querySelectorAll(".design-tools > button")].map((button) => button.getAttribute("aria-label"))`);
  check(JSON.stringify(tools) === JSON.stringify(["Interact", "Point"]), `The tool group holds ${JSON.stringify(tools)}.`);
  await window.click(POINT_TOOL);
  await window.waitUntil("the bar's button to leave Point", async () => !(await pressed(window, POINT_TOOL)));
  for (const key of ["v", "a", "r"]) {
    await window.press(key);
    await window.waitUntil(`${key.toUpperCase()} to choose Point`, () => pressed(window, POINT_TOOL));
    if (key !== "r") {
      await window.press(key);
      await window.waitUntil(`${key.toUpperCase()} to leave Point`, async () => !(await pressed(window, POINT_TOOL)));
    }
  }
  check(await window.evaluate(`document.querySelector(".design-area-layer") === null`), "Point lays a layer over the frame.");
  // The element under the pointer is outlined, and its nearest component dashed with its label.
  const pay = await designElementPoint(window, "#pay");
  await window.hoverAt(pay.x, pay.y);
  await window.waitUntil("the element and its component to be outlined", () =>
    window.evaluate(`document.querySelector('.design-mark[data-kind="hover"]') !== null && document.querySelector('.design-mark[data-kind="component"] .design-component-label')?.textContent.startsWith("div · ")`), { timeout: 5_000 });
  await window.screenshot("00-hover-component");

  // SCN-565 on one design: a drag over the empty part of the heading selects the area and opens the dialog.
  const heading = await inDesign(window, `(() => { const rect = document.getElementById("title").getBoundingClientRect(); return { left: rect.left, top: rect.top, bottom: rect.bottom }; })()`);
  const from = { x: heading.left + 180, y: heading.top + 4 };
  const to = { x: heading.left + 340, y: heading.bottom - 4 };
  await dragOverDesign(window, from, to);
  await window.waitUntil("the dialog on the area", () => dialogOpen(window), { timeout: 5_000 });
  await openDesignRequest(window);
  const dialog = await dialogState(window);
  check(dialog.quote === "Area·select.html", `The quote line reads ${JSON.stringify(dialog.quote)}.`);
  await window.waitUntil("the field to have the focus", async () => (await dialogState(window)).focused, { timeout: 5_000 });
  const menu = (await selectionMenuEntries(window)).map((entry) => entry.label);
  check(JSON.stringify(menu) === JSON.stringify(["Variations", "Another place", "Add states", "Fill with realistic content", "Check at other sizes"]), `The menu offers ${JSON.stringify(menu)}.`);
  check(await window.evaluate(`document.querySelector('${DIALOG} button[aria-label="Select parent"]') === null`), "An area offers Select parent.");
  const placeholder = await dialogPlaceholder(window);
  check(placeholder === "Comment", `The placeholder reads ${JSON.stringify(placeholder)}.`);
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="selection"][data-area]') !== null`), "The area is not drawn.");
  await window.screenshot("01-area-dialog");

  await inDesign(window, "window.scrollTo(0, 240)");
  await window.waitUntil("scroll to close the unsent area selection", async () => !(await dialogOpen(window)));
  await inDesign(window, "window.scrollTo(0, 0)");
  await window.waitUntil("the design back at the top", () => inDesign(window, "window.scrollY === 0"));
  await dragOverDesign(window, from, to);
  await window.waitUntil("the new area selection", () => dialogOpen(window));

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
  await clickDialogField(window);
  await window.type("Give this part more room");
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes("more room")`));
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)), { timeout: 30_000 });
  await window.waitUntil("the agent's turn", () => turnStarts(requests).length === 1, { timeout: 60_000 });
  await inDesign(window, "window.scrollTo(0, 240)");
  await window.waitUntil("the posted design to scroll", () => inDesign(window, "window.scrollY > 0"));
  check(await window.evaluate(`document.querySelector('.design-mark[data-area]') === null`), "The posted area still covers the scrolled preview.");
  await inDesign(window, "window.scrollTo(0, 0)");

  const page = await invoke(window, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  const conversationId = page.items[0].id;
  const message = (await invoke(window, "message_page", { conversation_id: conversationId, after: 0 })).messages[0];
  // The screen's picture and the area's close-up (SPEC-034 D8).
  const screenPicture = message.design_pictures.find((picture) => picture.place === null);
  check(
    message.design_pictures.length === 2 &&
      message.design_pictures.every((picture) => "Attached" in picture.content) &&
      screenPicture !== undefined &&
      message.design_pictures.some((picture) => picture.place === 1),
    `The message has ${JSON.stringify(message.design_pictures)}; expected the screen's picture and the area's close-up.`,
  );
  const attachment = message.attachments.find((item) => item.id === screenPicture.content.Attached.attachment_id);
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

  // A click points at the element under it and opens its request (the focus out of the thread's composer).
  const payNow = await designElementPoint(window, "#pay");
  await window.clickAt(payNow.x, payNow.y);
  await window.waitUntil("the dialog on the button", () => dialogOpen(window), { timeout: 10_000 }).catch(async (error) => {
    await window.screenshot("06-point-failed");
    throw error;
  });
  const pointDialog = await dialogState(window);
  check(pointDialog.quote.includes("Pay"), `The button's quote line reads ${JSON.stringify(pointDialog.quote)}.`);
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="selection"]:not([data-area])') !== null`), "The button is not marked.");
  await window.screenshot("05-point-dialog");
  // A drag adds a box after it: the button becomes place 1 in the tray.
  await dragOverDesign(window, { x: heading.left + 10, y: heading.top + 4 }, { x: heading.left + 150, y: heading.bottom - 4 });
  await window.waitUntil("the button kept in the tray", async () => (await trayChips(window)).length === 1, { timeout: 10_000 });
  const chips = await trayChips(window);
  check(chips[0].number === "1", `The tray holds ${JSON.stringify(chips)}.`);
  await window.waitUntil("the dialog on the box", async () => (await dialogState(window))?.quote === "Area·select.html", { timeout: 10_000 });
  check(await window.evaluate(`document.querySelector('.design-mark[data-kind="kept"]') !== null && document.querySelector(${JSON.stringify(TRAY)}) !== null`), "The kept button or the tray is not drawn.");
  await window.screenshot("06-element-and-box");
  // At 900 px the design fits a narrower width.
  await window.emulateViewport(900, 600);
  await window.waitUntil("the dialog on the box at 900 px", () => dialogOpen(window), { timeout: 5_000 });
  await window.screenshot("07-element-and-box-900");
  await window.emulateViewport(null);
  await window.waitUntil("the dialog on the box again", () => dialogOpen(window), { timeout: 5_000 });

  // The request: the screen's picture and a close-up of the button (its component) and of the box; the context names the Element and its component.
  await setRecipient(window, DIALOG, "own_agent");
  await clickDialogField(window);
  await window.type("Tighten these");
  await window.waitUntil("the field to hold the words", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG_FIELD)}).value.includes("Tighten")`));
  await window.press("Enter");
  await window.waitUntil("the request to post", async () => !(await dialogOpen(window)), { timeout: 30_000 });
  await window.waitUntil("the agent's second turn", () => turnStarts(requests).length === 2, { timeout: 60_000 });
  const pointed = await invoke(window, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
  const pointedId = pointed.items.find((item) => item.id !== conversationId).id;
  const pointedMessage = (await invoke(window, "message_page", { conversation_id: pointedId, after: 0 })).messages[0];
  const pictured = pointedMessage.design_pictures.map((picture) => ({ place: picture.place ?? null, attached: "Attached" in picture.content }));
  console.log(`    pictures ${JSON.stringify(pictured)}`);
  check(
    JSON.stringify(pictured.map((picture) => picture.place).sort()) === JSON.stringify([1, 2, null]) && pictured.every((picture) => picture.attached),
    `The pointed request has the pictures ${JSON.stringify(pictured)}; expected the screen and close-ups of places 1 and 2.`,
  );
  const pointedTurn = JSON.stringify(turnStarts(requests)[1]);
  check(/kind\W+Element/.test(pointedTurn), "The agent context does not name the Element.");
  check(/button#pay|button\W+path/.test(pointedTurn) || pointedTurn.includes("Pay"), "The agent context does not name the pointed element.");
  check(/component\W+\{\W*tag\W+div/.test(pointedTurn), "The agent context does not name the element's component.");
  check(pointedTurn.includes("close-up of the numbered place"), "The agent context does not describe the close-ups.");

  // Last, as it reloads the design: an edit above the area: the discussion stays attached to the new first start tag and keeps its region.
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
  await window.screenshot("08-area-after-edit");
}

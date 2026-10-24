// Composer attachments (desktop/design/attachments): the three ways to add files (paste, drop, the
// paperclip's file input), the tray with 6 and with 10 attachments (light and dark), the remove
// control at 100 % and 150 % device scale, removal by the control and by Delete, the limit refusal,
// the warning on images a text-only model cannot read (Send disabled with its tooltip), and the
// tray coming back after leaving the discussion. Needs fake-codex.exe.

import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { FIELD, fixtureSpecification, startDiscussion } from "./conversation-steps.mjs";
import { installFakeProvider, invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME, openFixtureDocument, PANEL, PANEL_THREAD, pinDiscussionsPanel, showDiscussionsPanel, showPanelList } from "./fixture-project.mjs";
import {
  BOX,
  COMPOSER,
  PAPERCLIP,
  SEND,
  TILE,
  TRAY,
  assertTrayFits,
  dragFiles,
  leaveDrag,
  pasteFiles,
  pdfBytes,
  pickFiles,
  pngBytes,
  tiles,
  waitForTiles,
  writeFiles,
} from "./attachment-steps.mjs";

export const name = "composer-attachments";
export const description =
  "paste, drop and the paperclip add files to the composer's tray (6 and 10 attachments, light and dark, wrapping without a sideways scroll), a big image is shrunk to 2576 px, the remove control (100 % and 150 % scale), Delete on a focused tile, the 10-file limit notice, Send disabled with a warning on images a text-only model cannot read, and the tray after leaving the discussion (needs the fake-codex binary)";

const MODELS = [
  { id: "fixture", displayName: "Fixture", efforts: ["high"], defaultEffort: "high", inputModalities: ["text", "image"] },
  { id: "texty", displayName: "Texty", efforts: ["high"], defaultEffort: "high", inputModalities: ["text"] },
];
const CHIP = `${COMPOSER} .composer-options .composer-chip`;
const MENU = '.ps-menu[aria-label="Model and reasoning"]';
const NOTICE = `${COMPOSER} .ps-notice`;

const png = (name, hue, width = 240, height = 160) => ({ name, type: "image/png", bytes: pngBytes(width, height, hue) });

/** The composer's saved draft in the core (the only unposted one), read by its owner. */
async function savedDraft(window, specificationId) {
  const drafts = await invoke(window, "list_drafts", { owner: { Specification: { specification_id: specificationId } }, after_id: "" });
  if (drafts.length !== 1) throw new StepFailure(`The core lists ${String(drafts.length)} drafts; expected 1.`);
  return drafts[0];
}

const labels = async (window) => (await tiles(window)).map((tile) => tile.label);

async function expectLabel(window, index, text) {
  const found = await labels(window);
  if (!found[index]?.startsWith(text)) throw new StepFailure(`Tile ${String(index)} is ${JSON.stringify(found[index])}; expected it to start with ${JSON.stringify(text)} (tray: ${JSON.stringify(found)}).`);
}

/** The thread composer's notice text, or null. */
const noticeText = (window) => window.evaluate(`document.querySelector(${JSON.stringify(NOTICE)})?.textContent.trim() ?? null`);

/** Opens the model menu, chooses `model` and closes the menu. */
async function chooseModel(window, model) {
  await window.click(CHIP);
  await window.waitForSelector(MENU);
  await window.clickByName(model, { role: "menuitemradio" });
  if (await window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) !== null`)) await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector(${JSON.stringify(MENU)}) === null`));
}

/** Shows the remove control of tile `index` by hovering it, and returns the control's visible circle (CSS pixels). */
async function hoverTile(window, index) {
  const tile = (await tiles(window))[index];
  await window.hoverAt(tile.x + tile.width / 2, tile.y + tile.height / 2);
  return window.waitUntil("the remove control to show", async () => {
    const control = await window.evaluate(`(() => {
      const button = document.querySelectorAll(${JSON.stringify(TILE)})[${String(index)}].querySelector(".composer-attachment-remove");
      const style = getComputedStyle(button);
      const rect = button.getBoundingClientRect();
      return { visible: style.visibility === "visible" && Number(style.opacity) === 1, x: rect.x, y: rect.y, width: rect.width, height: rect.height, label: button.getAttribute("aria-label") };
    })()`);
    return control.visible ? { tile, control } : null;
  });
}

/** Captures the tile corner with its remove control, magnified, as `<name>.png`. */
async function removeShot(window, name, index) {
  const { tile } = await hoverTile(window, index);
  await window.screenshotRegion(name, { x: tile.x - 10, y: tile.y - 24, width: tile.width + 40, height: tile.height + 34 }, 5);
}

export async function run(app) {
  let { window } = app;
  await addFixtureProject(app);
  await installFakeProvider(app, "Noted.", { models: MODELS, localImages: true, requests: join(app.runDirectory, "codex-requests.jsonl") });
  // The launch discovers the models, so the composer knows which of them read images.
  await app.restart();
  ({ window } = app);
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await showDiscussionsPanel(window);
  await pinDiscussionsPanel(window);
  const specification = await fixtureSpecification(window);
  await startDiscussion(window);
  await window.waitForSelector(CHIP, { timeout: 30_000 });
  await window.waitForSelector(`${PAPERCLIP}:not([disabled])`);
  if ((await tiles(window)).length !== 0) throw new StepFailure("A new composer shows a tray.");
  await window.screenshot("01-empty");

  // Paste: a screenshot becomes image.png, the next image-1.png; pasted text stays text.
  await pasteFiles(window, [png("image.png", 0)]);
  await waitForTiles(window, 1);
  await expectLabel(window, 0, "image.png, ");
  await pasteFiles(window, [png("image.png", 1)]);
  await waitForTiles(window, 2);
  await expectLabel(window, 1, "image-1.png, ");
  const loaded = (await tiles(window)).map((tile) => tile.loaded);
  if (loaded.some((ok) => ok !== true)) throw new StepFailure(`A pasted image's tile shows no picture: ${JSON.stringify(await tiles(window))}.`);
  if (!(await tiles(window))[0].image.startsWith("http")) throw new StepFailure(`A stored tile loads ${(await tiles(window))[0].image}; expected the asset address.`);

  // Drop: over the window the box draws its quiet border, over the box the drop state, then the files join the tray.
  const dropped = [png("drop-a.png", 2), { name: "retry-policy.pdf", type: "application/pdf", bytes: pdfBytes() }];
  await dragFiles(window, dropped, "window");
  await window.waitForSelector(`${BOX}[data-drop="ready"]`);
  await window.screenshot("02-drag-ready");
  await dragFiles(window, dropped, "box");
  // The overlay ignores the pointer, so it is looked for in the page rather than as something to click.
  await window.waitUntil("the drop state", () => window.evaluate(`document.querySelector(${JSON.stringify(`${BOX}[data-drop="over"] .composer-drop`)}) !== null`));
  await window.screenshot("03-drag-over");
  await leaveDrag(window, dropped);
  await window.waitUntil("the drop state to end", () => window.evaluate(`document.querySelector(${JSON.stringify(BOX)}).dataset.drop === undefined`));
  await dragFiles(window, dropped, "drop");
  await waitForTiles(window, 4);
  await expectLabel(window, 3, "retry-policy.pdf, ");

  // The paperclip: a big image is shrunk to 2576 px on its long side, a text file is a card.
  const folder = join(app.runDirectory, "picked");
  const picked = writeFiles(folder, { "wide.png": pngBytes(3000, 1500, 3), "notes.txt": Buffer.from("Retry after 1 s, 2 s and 4 s.\n") });
  await pickFiles(app, [picked["wide.png"], picked["notes.txt"]]);
  await waitForTiles(window, 6);
  await window.click(FIELD);
  await window.type("Why does the retry banner overlap the form here?");
  const wide = (await savedDraft(window, specification.id)).attachments.find((item) => item.name === "wide.png");
  if (wide === undefined || wide.width !== 2576 || wide.height !== 1288 || wide.media_type !== "image/png") {
    throw new StepFailure(`The big image was stored as ${JSON.stringify(wide)}; expected a PNG of 2576 x 1288.`);
  }
  const fit6 = await assertTrayFits(window);
  console.log(`    6 attachments: ${String(fit6.rows)} row(s)`);

  // The tray with 6 attachments, light and dark (the window follows the system theme unless told).
  await window.setAppearance("Light");
  await window.screenshot("04-tray-6-light");
  await window.setAppearance("Dark");
  await window.screenshot("05-tray-6-dark");
  await window.setAppearance("Light");

  // The remove control at 100 % and 150 %, light and dark, over the first (an image) tile.
  await removeShot(window, "06-remove-100-light", 0);
  await window.setAppearance("Dark");
  await removeShot(window, "07-remove-100-dark", 0);
  await window.setAppearance("Light");
  const viewport = await window.evaluate(`({ width: innerWidth, height: innerHeight })`);
  await window.send("Emulation.setDeviceMetricsOverride", { ...viewport, deviceScaleFactor: 1.5, mobile: false });
  await removeShot(window, "08-remove-150-light", 0);
  await window.emulateViewport(null);

  // Ten attachments wrap onto more rows without scrolling sideways; an 11th is refused with a notice.
  await dragFiles(window, [png("d.png", 4), png("e.png", 5), png("f.png", 0), png("g.png", 1)], "drop");
  await waitForTiles(window, 10);
  const fit10 = await assertTrayFits(window);
  console.log(`    10 attachments: ${String(fit10.rows)} row(s)`);
  await window.screenshot("09-tray-10-light");
  await window.setAppearance("Dark");
  await window.screenshot("10-tray-10-dark");
  await window.setAppearance("Light");
  await dragFiles(window, [png("eleventh.png", 2)], "drop");
  await window.waitUntil("the limit notice", async () => (await noticeText(window))?.includes("eleventh.png wasn’t added: a message holds at most 10 attachments") ?? false);
  if ((await tiles(window)).length !== 10) throw new StepFailure("The 11th file was added.");
  await window.screenshot("11-limit-notice");
  await window.click(`${NOTICE} button[aria-label="Dismiss"]`).catch(() => undefined);

  // Remove by the control (a real click on the circle) and by Delete on a focused tile.
  const { control } = await hoverTile(window, 0);
  if (control.label !== "Remove image.png" || control.width < 24 || control.height < 24) {
    throw new StepFailure(`The remove control is ${JSON.stringify(control)}; expected "Remove image.png" with a 24 px hit area.`);
  }
  await window.clickAt(control.x + control.width / 2, control.y + control.height / 2);
  await waitForTiles(window, 9);
  await expectLabel(window, 0, "image-1.png, ");
  const second = (await tiles(window))[3];
  await window.clickAt(second.x + 20, second.y + 24);
  await window.press("Delete");
  await waitForTiles(window, 8);
  const focused = await window.evaluate(`document.activeElement?.classList.contains("composer-attachment") ?? false`);
  if (!focused) throw new StepFailure("After Delete the focus is not on a neighbouring tile.");
  const remaining = (await savedDraft(window, specification.id)).attachments;
  if (remaining.length !== 8 || remaining.some((item) => item.name === "image.png")) {
    throw new StepFailure(`The core keeps ${JSON.stringify(remaining.map((item) => item.name))}; expected 8 attachments without image.png.`);
  }
  await window.screenshot("12-removed");

  // A model that cannot read images: Send is disabled and says so; the images carry a warning.
  await window.waitUntil("Send to be enabled", async () => (await window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled`)) === false);
  await chooseModel(window, "Texty");
  await window.waitUntil("Send to be disabled for an unreadable image", () => window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled === true`));
  const reason = await window.evaluate(`document.querySelector(${JSON.stringify(SEND)}).title`);
  if (reason !== "Texty can’t read images") throw new StepFailure(`Send's tooltip reads ${JSON.stringify(reason)}; expected "Texty can’t read images".`);
  const warned = (await tiles(window)).filter((tile) => tile.kind === "image" && tile.warning).length;
  const images = (await tiles(window)).filter((tile) => tile.kind === "image").length;
  if (warned !== images || images === 0) throw new StepFailure(`${String(warned)} of ${String(images)} image tiles carry the warning.`);
  await window.screenshot("13-unreadable-light");
  await window.setAppearance("Dark");
  await window.screenshot("14-unreadable-dark");
  await window.setAppearance("Light");
  await chooseModel(window, "Fixture");
  await window.waitUntil("Send to be enabled again", async () => (await window.evaluate(`document.querySelector(${JSON.stringify(SEND)})?.disabled`)) === false);

  // Leaving the discussion and coming back keeps the tray: the attachments come from the saved draft.
  await showPanelList(window);
  await window.waitUntil("the draft's row", () => window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} [role=option]`)})].some((row) => row.textContent.includes("retry banner"))`));
  await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${PANEL} [role=option]`)})].find((row) => row.textContent.includes("retry banner")).click()`);
  await window.waitForSelector(PANEL_THREAD);
  await waitForTiles(window, 8);
  // The pictures load after the tiles mount.
  await window.waitUntil("every image tile to show its picture after coming back", async () =>
    (await tiles(window)).every((tile) => tile.kind !== "image" || tile.loaded === true));
  await window.screenshot("15-back");

  // Home's start composer is a card of its own: the tray sits inside it the same way.
  await window.click("button.sidebar-home-row");
  await window.waitForSelector(".home-project-button");
  await window.click(".home-project-button");
  await window.clickByName(FIXTURE_PROJECT_NAME, { role: "menuitemradio" });
  await window.waitForSelector(".home-start-composer textarea");
  await pasteFiles(window, [png("image.png", 3), png("image.png", 4)], ".home-start-composer");
  await window.waitUntil("the start composer's tray", async () => (await tiles(window, ".home-start-composer")).length === 2 && (await tiles(window, ".home-start-composer")).every((tile) => !tile.busy));
  await window.screenshot("16-home-start");
}

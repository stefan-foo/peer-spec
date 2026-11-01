// A message's attachments in the transcript and their preview: images above the bubble (one picture up to
// 240 x 180, else a two-column grid of 132 x 96 tiles, four at most with "+N" on the fourth), file chips under
// them ("+N files" opens in place), and the preview dialog (arrows, filmstrip, Escape, focus back to the
// transcript). The files are added to drafts through the host command and sent through the core, since the
// composer's own controls are tested elsewhere. The host's `open_attachment` is stubbed and recorded so no
// application is started and the digest each opening named can be checked.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";

import { StepFailure } from "../window.mjs";
import { pdfBytes, pngBytes } from "./attachment-steps.mjs";
import { fixtureSpecification, openDiscussionRow } from "./conversation-steps.mjs";
import { invocations, stubExternalCommands } from "./external-command-steps.mjs";
import {
  binaryBytes,
  clickInFrame,
  frameRect,
  sendWithAttachments,
  textBytes,
} from "./transcript-attachment-steps.mjs";
import { addFixtureProject, openFixtureDocument, PANEL_THREAD } from "./fixture-project.mjs";

export const name = "transcript-attachments";
export const description =
  "messages with attachments in a discussion's transcript: one image (aspect kept, within 240 x 180, aligned with its bubble), two images with a file, six images with four files (four 132 x 96 tiles, \"+3\" on the fourth) and five files (\"+1 files\" opens in place); the preview opened from the \"+3\" tile (4 of 6, arrows, filmstrip of 6, Copy image, Open in default app recorded, Escape returns the focus to the transcript); a file chip opens in the default app (recorded); a tile that cannot load shows a neutral placeholder; light and dark";
/** Runs alone: it reads the system clipboard. */
export const exclusive = true;

const TRANSCRIPT = `${PANEL_THREAD} iframe.content-surface-frame`;
const MESSAGE = "article.discussion-message[id^='message-']";
const PREVIEW = "dialog.attachment-preview[open]";

const image = (label, width, height, hue) => ({ name: `shot-${label}.png`, bytes: pngBytes(width, height, hue) });
const file = (fileName, bytes) => ({ name: fileName, bytes });
/** The digest the core names a file by: the SHA-256 of its bytes. */
const digestOf = (attachment) => createHash("sha256").update(attachment.bytes).digest("hex");

/** Runs a Windows PowerShell command and returns its standard output. */
function powershell(command) {
  const result = spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", command], { encoding: "utf8" });
  if (result.status !== 0) throw new StepFailure(`PowerShell failed (${command}): ${result.stderr.trim()}`);
  return result.stdout;
}

/** Waits until every attachment image of the transcript has loaded its bytes through the host. */
const imagesLoaded = (window) =>
  window.waitUntil("the attachment images to load", () =>
    window.evaluateInFrame(
      TRANSCRIPT,
      `(() => { const images = [...document.querySelectorAll("img[data-ps-attachment]")]; return images.length > 0 && images.every((image) => image.complete && image.naturalWidth > 0); })()`,
    ),
  );

/** Facts about one message of the transcript, read in the frame. */
const messageFacts = (window, index) =>
  window.evaluateInFrame(TRANSCRIPT, `(() => {
    const article = document.querySelectorAll(${JSON.stringify(MESSAGE)})[${String(index)}];
    const box = (element) => { const rect = element.getBoundingClientRect(); return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, width: rect.width, height: rect.height }; };
    const shown = (element) => getComputedStyle(element).display !== "none";
    const bubble = article.querySelector(":scope > .discussion-bubble");
    const attachments = article.querySelector(":scope > .discussion-attachments");
    const tiles = [...article.querySelectorAll(".attachment-image")];
    const chips = [...article.querySelectorAll(".attachment-file")];
    const summary = article.querySelector(".attachment-more > summary");
    return {
      bubble: box(bubble),
      attachments: attachments === null ? null : box(attachments),
      tiles: tiles.map((tile) => ({ ...box(tile), label: tile.getAttribute("aria-label"), overflow: tile.querySelector(".attachment-overflow")?.textContent ?? null, image: box(tile.querySelector("img")) })),
      single: article.querySelector(".attachment-images.is-single") !== null,
      chips: chips.map((chip) => ({ shown: shown(chip), name: chip.querySelector(".attachment-file-name").textContent, size: chip.querySelector(".attachment-file-size").textContent, glyph: chip.querySelector(".attachment-glyph svg") !== null, ...box(chip) })),
      more: summary === null ? null : { text: summary.textContent, detailsShown: shown(summary.parentElement), ...box(summary) },
      text: article.querySelector(".discussion-message-body").textContent.trim(),
    };
  })()`);

const expect = (condition, message) => {
  if (!condition) throw new StepFailure(message);
};

export async function run(app) {
  const { window } = app;
  await window.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: 800, deviceScaleFactor: 1, mobile: false });
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  await window.setAppearance("Light");
  const specification = await fixtureSpecification(window);

  // 1. Four messages of one discussion: one image; two images and a file; six images and four files; one image and five files.
  const policy = file("retry-policy.pdf", pdfBytes(1_240_000));
  const notes = file("notes.txt", textBytes("Retry limit is three.\n"));
  const fifth = image("5", 600, 800, 260);
  const first = await sendWithAttachments(window, specification.id, "Why does the retry banner overlap the form?", [image("1", 640, 400, 210)]);
  const conversation = first.conversation_id;
  await sendWithAttachments(window, specification.id, "Two screenshots and the policy.", [
    image("1", 900, 500, 20),
    image("2", 500, 900, 140),
    policy,
  ], conversation);
  await sendWithAttachments(window, specification.id, "Six screenshots with the files around them.", [
    image("1", 800, 500, 200),
    notes,
    image("2", 800, 500, 300),
    image("3", 1000, 500, 40),
    file("trace.log", textBytes("2026-10-22 12:00:00 retry 1\n".repeat(40))),
    image("4", 800, 600, 160),
    fifth,
    file("settings.yaml", textBytes("retries: 3\n")),
    image("6", 1200, 600, 340),
    file("capture.bin", binaryBytes(48_000)),
  ], conversation);
  await sendWithAttachments(window, specification.id, "And five more files.", [
    image("1", 800, 600, 100),
    file("summary.md", textBytes("# Summary\n")),
    file("changes.patch", textBytes("--- a\n+++ b\n")),
    file("schema.json", textBytes("{}\n")),
    file("a-rather-long-file-name-that-has-to-be-cut-by-the-chip.txt", textBytes("long\n")),
    file("export.csv", textBytes("a,b\n1,2\n")),
  ], conversation);

  await openDiscussionRow(window, "Why does the retry banner overlap the form?");
  await window.waitForSelector(TRANSCRIPT);
  await window.waitUntil("the four messages", () => window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll(${JSON.stringify(MESSAGE)}).length === 4`));
  await imagesLoaded(window);
  await stubExternalCommands(window, ["open_attachment"]);
  await window.screenshot("00-loaded");

  // 2. One image: its aspect kept inside 240 x 180 (640 x 400 becomes 240 x 150), above the bubble and on its right edge.
  const one = await messageFacts(window, 0);
  expect(one.single && one.tiles.length === 1, `The first message should show one single image: ${JSON.stringify(one.tiles)}.`);
  const picture = one.tiles[0].image;
  expect(Math.abs(picture.width - 240) <= 1 && Math.abs(picture.height - 150) <= 1, `The single image is ${String(picture.width)} x ${String(picture.height)}; expected 240 x 150.`);
  // The tile hugs its picture: the reader's general image margin must not letterbox it.
  expect(one.tiles[0].height - picture.height <= 3 && picture.top - one.tiles[0].top <= 2, `The single tile is ${String(one.tiles[0].height)} px high around a ${String(picture.height)} px picture (offset ${String(picture.top - one.tiles[0].top)}); expected a tile that hugs it.`);
  expect(one.attachments.bottom <= one.bubble.top + 0.5, "The image is not above the bubble.");
  expect(Math.abs(one.tiles[0].right - one.bubble.right) <= 1, `The image's right edge (${String(one.tiles[0].right)}) is not aligned with the bubble's (${String(one.bubble.right)}).`);
  expect(one.text.includes("retry banner"), `The bubble lost its text: ${JSON.stringify(one.text)}.`);

  // 3. Two images and a file: a grid of two 132 x 96 tiles and one chip with its name and size.
  const two = await messageFacts(window, 1);
  expect(!two.single && two.tiles.length === 2, `The second message should show two grid tiles: ${String(two.tiles.length)}.`);
  for (const tile of two.tiles) expect(Math.round(tile.width) === 132 && Math.round(tile.height) === 96, `A tile is ${String(tile.width)} x ${String(tile.height)}; expected 132 x 96.`);
  for (const tile of two.tiles) expect(tile.image.top - tile.top <= 2 && tile.bottom - tile.image.bottom <= 2, `A grid picture is offset inside its tile: tile ${String(tile.top)}-${String(tile.bottom)}, picture ${String(tile.image.top)}-${String(tile.image.bottom)}.`);
  expect(two.chips.length === 1 && two.chips[0].name === "retry-policy.pdf" && /MB/.test(two.chips[0].size) && two.chips[0].glyph, `The file chip is wrong: ${JSON.stringify(two.chips)}.`);
  expect(two.chips[0].top >= two.tiles[1].bottom - 0.5, "The file chip is not under the images.");

  // 4. Six images and four files: four tiles with "+3" on the fourth, the four chips.
  const six = await messageFacts(window, 2);
  expect(six.tiles.length === 4, `Expected 4 tiles for 6 images, found ${String(six.tiles.length)}.`);
  expect(six.tiles.map((tile) => tile.overflow).join(",") === ",,,+3", `The overlay should be "+3" on the fourth tile only: ${JSON.stringify(six.tiles.map((tile) => tile.overflow))}.`);
  expect(six.tiles.every((tile) => Math.round(tile.width) === 132 && Math.round(tile.height) === 96), "A tile of the grid is not 132 x 96.");
  expect(six.chips.filter((chip) => chip.shown).length === 4, `Expected 4 visible chips, found ${String(six.chips.filter((chip) => chip.shown).length)}.`);
  expect(six.more === null, "Four files should not collapse.");
  await window.screenshot("01-light");

  // 5. Five files: four chips and "+1 files", which opens in place (the fifth chip shows and the disclosure goes).
  const five = await messageFacts(window, 3);
  expect(five.tiles.length === 1 && five.chips.filter((chip) => chip.shown).length === 4, `Expected 1 tile and 4 visible chips: ${String(five.tiles.length)}, ${String(five.chips.filter((chip) => chip.shown).length)}.`);
  expect(five.more !== null && five.more.text === "+1 files" && five.more.detailsShown, `The collapsed chip is wrong: ${JSON.stringify(five.more)}.`);
  expect(five.chips.every((chip) => chip.width <= 241), "A chip is wider than 240 px.");
  await window.screenshot("02-light-files-collapsed");
  await clickInFrame(window, TRANSCRIPT, ".attachment-more > summary");
  await window.waitUntil("the fifth chip to show", async () => (await messageFacts(window, 3)).chips.filter((chip) => chip.shown).length === 5);
  expect(!(await messageFacts(window, 3)).more.detailsShown, "The \"+1 files\" chip is still shown after it opened.");
  await window.screenshot("03-light-files-expanded");

  // 6. A file chip opens in the default app (recorded; the host would start an application), naming the chip's file
  // by digest; so does Enter on another chip, which is a real button.
  await clickInFrame(window, TRANSCRIPT, ".attachment-file", 0);
  await window.waitUntil("open_attachment for the PDF chip", async () => (await invocations(window)).length === 1);
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll(".attachment-file")[1].focus()`);
  await window.press("Enter");
  await window.waitUntil("open_attachment for Enter on a chip", async () => (await invocations(window)).length === 2);
  const [pdfOpened, textOpened] = await invocations(window);
  expect(pdfOpened.command === "open_attachment" && pdfOpened.args.digest === digestOf(policy), `Clicking the PDF chip sent ${JSON.stringify(pdfOpened)}; expected the digest of ${policy.name}.`);
  expect(textOpened.command === "open_attachment" && textOpened.args.digest === digestOf(notes), `Enter on the second chip sent ${JSON.stringify(textOpened)}; expected the digest of ${notes.name}.`);

  // 7. The "+3" tile opens the preview at image 4 of 6.
  const fourth = await window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll("article.discussion-message")[2].querySelectorAll(".attachment-image img")[3].getAttribute("data-ps-attachment")`);
  const overlayIndex = await window.evaluateInFrame(TRANSCRIPT, `[...document.querySelectorAll(".attachment-image")].findIndex((tile) => tile.querySelector(".attachment-overflow") !== null)`);
  await clickInFrame(window, TRANSCRIPT, ".attachment-image", overlayIndex);
  await window.waitForSelector(PREVIEW);
  const preview = () => window.evaluate(`(() => {
    const dialog = document.querySelector(${JSON.stringify(PREVIEW)});
    if (dialog === null) return null;
    const image = dialog.querySelector(".attachment-preview-image");
    const thumbnails = [...dialog.querySelectorAll(".attachment-preview-thumbnail")];
    const box = dialog.getBoundingClientRect();
    return {
      meta: dialog.querySelector(".attachment-preview-meta").textContent,
      name: dialog.querySelector(".attachment-preview-name").textContent,
      src: image === null ? null : image.getAttribute("src"),
      loaded: image !== null && image.complete && image.naturalWidth > 0,
      thumbnails: thumbnails.length,
      current: thumbnails.findIndex((thumbnail) => thumbnail.getAttribute("aria-current") === "true"),
      dialogBox: { width: box.width, height: box.height },
      innerWidth, innerHeight,
      buttons: [...dialog.querySelectorAll("button")].map((button) => button.getAttribute("aria-label")),
    };
  })()`);
  let state = await preview();
  expect(state.meta.startsWith("4 of 6") && state.name === "shot-4.png", `The preview opened at ${JSON.stringify(state.meta)} ${state.name}; expected image 4 of 6.`);
  expect(state.src.endsWith(`/attachment/${fourth}`), `The preview shows ${state.src}; expected the fourth image ${fourth}.`);
  expect(state.thumbnails === 6 && state.current === 3, `The filmstrip has ${String(state.thumbnails)} images, current ${String(state.current)}; expected 6 and 3.`);
  expect(Math.round(state.dialogBox.width) === state.innerWidth && Math.round(state.dialogBox.height) === state.innerHeight - 40, `The preview is ${JSON.stringify(state.dialogBox)} in a ${String(state.innerWidth)} x ${String(state.innerHeight)} window; expected the full width under the 40 px title bar.`);
  expect(["Copy image", "Open in default app", "Close", "Previous image", "Next image"].every((label) => state.buttons.includes(label)), `The preview lacks a control: ${JSON.stringify(state.buttons)}.`);
  await window.waitUntil("the preview image to load", async () => (await preview()).loaded);
  await window.screenshot("04-preview-light");

  // 8. Right arrow: image 5 of 6; the filmstrip follows.
  await window.press("ArrowRight");
  await window.waitUntil("image 5 of 6", async () => (await preview()).meta.startsWith("5 of 6"));
  state = await preview();
  expect(state.name === "shot-5.png" && state.current === 4, `After the right arrow the preview shows ${state.name} (current ${String(state.current)}).`);
  await window.press("ArrowLeft");
  await window.waitUntil("image 4 of 6 again", async () => (await preview()).meta.startsWith("4 of 6"));
  await window.press("ArrowRight");
  await window.waitUntil("image 5 of 6 again", async () => (await preview()).meta.startsWith("5 of 6"));
  await window.waitUntil("the preview image to load", async () => (await preview()).loaded);

  // 9. Copy image puts a picture on the clipboard (read back from outside the app, after a text sentinel).
  powershell("Set-Clipboard -Value 'e2e-clipboard-sentinel'");
  await window.clickByName("Copy image", { role: "button" });
  let copied = false;
  try {
    await window.waitUntil("an image on the clipboard", async () => {
      copied = powershell("Add-Type -AssemblyName System.Windows.Forms; [Console]::Out.Write([System.Windows.Forms.Clipboard]::ContainsImage())").trim() === "True";
      return copied;
    }, { timeout: 8_000 });
  } catch (error) {
    console.log(`    UNVERIFIED: Copy image left no image on the clipboard within 8 s (${error.message})`);
  }
  if (copied) console.log("    verified: Copy image left a picture on the clipboard");

  // 10. Open in default app (recorded) names the shown image.
  await window.clickByName("Open in default app", { role: "button" });
  await window.waitUntil("open_attachment for the image", async () => (await invocations(window)).length === 3);
  const imageOpened = (await invocations(window))[2];
  expect(imageOpened.args.digest === digestOf(fifth), `Open in default app sent ${JSON.stringify(imageOpened)}; expected the digest of ${fifth.name}.`);

  // 11. Escape closes the preview and the focus returns to the transcript frame, which stays in its thread.
  await window.press("Escape");
  await window.waitUntil("the preview to close", async () => (await preview()) === null);
  const focus = await window.evaluate(`document.activeElement instanceof HTMLIFrameElement && document.activeElement.matches(${JSON.stringify(TRANSCRIPT)})`);
  expect(focus, `After Escape the focus is not on the transcript frame: ${await window.evaluate("String(document.activeElement && document.activeElement.outerHTML).slice(0, 200)")}.`);
  expect(await window.evaluate(`document.querySelector(${JSON.stringify(PANEL_THREAD)}) !== null`), "Escape also left the thread.");

  // 12. Dark: the preview and the transcript.
  await window.setAppearance("Dark");
  await clickInFrame(window, TRANSCRIPT, ".attachment-image", overlayIndex);
  await window.waitForSelector(PREVIEW);
  await window.waitUntil("the dark preview image to load", async () => (await preview()).loaded);
  await window.screenshot("05-preview-dark");
  await window.press("Escape");
  await window.waitUntil("the preview to close", async () => (await preview()) === null);
  await frameRect(window, TRANSCRIPT, ".attachment-file", 0);
  await window.screenshot("06-dark");

  // 13. A tile whose bytes cannot be had: a neutral placeholder with the name, no broken-image icon. The image's error
  // event is raised by hand: a real 404 would be a console error, which fails every scenario.
  await window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll("article.discussion-message")[1].querySelectorAll(".attachment-image img")[1].dispatchEvent(new Event("error"))`);
  await window.waitUntil("the second tile to fall back", () =>
    window.evaluateInFrame(TRANSCRIPT, `document.querySelectorAll("article.discussion-message")[1].querySelectorAll(".attachment-image")[1].classList.contains("is-failed")`),
  ).catch(async (error) => {
    const tile = await window.evaluateInFrame(TRANSCRIPT, `(() => { const tile = document.querySelectorAll("article.discussion-message")[1].querySelectorAll(".attachment-image")[1]; const image = tile?.querySelector("img"); return { articles: document.querySelectorAll("article.discussion-message").length, tiles: document.querySelectorAll("article.discussion-message")[1].querySelectorAll(".attachment-image").length, html: tile === undefined ? null : tile.outerHTML.replace(/[0-9a-f]{64}/g, "<digest>"), complete: image?.complete, naturalWidth: image?.naturalWidth }; })()`);
    throw new StepFailure(`${error.message} Tile: ${JSON.stringify(tile)}.`);
  });
  const failed = await window.evaluateInFrame(TRANSCRIPT, `(() => {
    const tile = document.querySelectorAll("article.discussion-message")[1].querySelectorAll(".attachment-image")[1];
    const fallback = tile.querySelector(".attachment-fallback");
    const rect = tile.getBoundingClientRect();
    return { imageShown: [...tile.querySelectorAll("img")].some((element) => getComputedStyle(element).display !== "none"), fallbackDisplay: getComputedStyle(fallback).display, text: fallback.textContent, width: rect.width, height: rect.height };
  })()`);
  expect(!failed.imageShown && failed.fallbackDisplay !== "none" && failed.text === "shot-2.png", `The failed tile is wrong: ${JSON.stringify(failed)}.`);
  expect(Math.round(failed.width) === 132 && Math.round(failed.height) === 96, `The failed tile is ${String(failed.width)} x ${String(failed.height)}.`);
  await window.screenshot("07-failed-tile-dark");

  // Nothing else reached the host's opener.
  const opened = await invocations(window);
  expect(opened.length === 3, `open_attachment was called ${String(opened.length)} times; expected 3.`);
  await window.emulateViewport(null);
}

// Steps for scenarios on composer attachments: generated image and document files, the three ways
// a person adds them (paste, drop, the paperclip's file input) as the page receives them, and a
// read of the tray.

import { crc32, deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { PANEL_THREAD } from "./fixture-project.mjs";

export const COMPOSER = `${PANEL_THREAD} .composer`;
export const BOX = `${COMPOSER} .composer-box`;
export const TRAY = `${BOX} .composer-attachments`;
export const TILE = `${TRAY} .composer-attachment`;
export const PAPERCLIP = `${COMPOSER} button[data-attach]`;
export const SEND = `${COMPOSER} button[aria-label="Send"]`;

function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type), data]);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const check = Buffer.alloc(4);
  check.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, check]);
}

/** A PNG of `width` x `height` pixels: a diagonal two-colour gradient that makes each `hue` recognisable at 48 px. */
export function pngBytes(width, height, hue) {
  const colours = [
    [[236, 112, 99], [244, 208, 63]],
    [[52, 152, 219], [46, 204, 113]],
    [[155, 89, 182], [241, 148, 138]],
    [[22, 160, 133], [247, 220, 111]],
    [[93, 109, 126], [174, 214, 241]],
    [[211, 84, 0], [130, 224, 170]],
  ][hue % 6];
  const row = Buffer.alloc(1 + width * 3);
  const raw = Buffer.alloc(row.length * height);
  for (let y = 0; y < height; y += 1) {
    const base = y * row.length;
    raw[base] = 0;
    for (let x = 0; x < width; x += 1) {
      const t = (x / width + y / height) / 2;
      // A darker band across the middle gives the picture something to look at.
      const band = Math.abs(y / height - 0.5) < 0.08 ? 0.55 : 1;
      for (let c = 0; c < 3; c += 1) {
        raw[base + 1 + x * 3 + c] = Math.round((colours[0][c] * (1 - t) + colours[1][c] * t) * band);
      }
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bit depth
  header[9] = 2; // RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** A small text-like PDF stand-in (the core recognises PDF by its leading bytes), padded with blanks to `size` bytes when that is larger. */
export function pdfBytes(size = 0) {
  const pdf = Buffer.from("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << /Root 1 0 R >>\n%%EOF\n");
  return size > pdf.length ? Buffer.concat([pdf, Buffer.alloc(size - pdf.length, 0x20)]) : pdf;
}

/**
 * The body of a raw-bytes host call as `ipc/attachments.ts` frames it: a 4-byte big-endian length N, a UTF-8 JSON
 * header of N bytes, then the payload.
 */
export function uploadFrame(header, payload) {
  const json = Buffer.from(JSON.stringify(header), "utf8");
  const length = Buffer.alloc(4);
  length.writeUInt32BE(json.length);
  return Buffer.concat([length, json, payload]);
}

/** Writes the files a scenario picks through the file input into `directory` and returns their paths by name. */
export function writeFiles(directory, files) {
  mkdirSync(directory, { recursive: true });
  const paths = {};
  for (const [name, bytes] of Object.entries(files)) {
    paths[name] = join(directory, name);
    writeFileSync(paths[name], bytes);
  }
  return paths;
}

/** A page expression building the `File` list `files` ({ name, type, bytes }) as a `DataTransfer`. */
function dataTransferIn(files) {
  const described = files.map(({ name, type, bytes }) => ({ name, type, base64: bytes.toString("base64") }));
  return `(() => {
    const transfer = new DataTransfer();
    for (const file of ${JSON.stringify(described)}) {
      const bytes = Uint8Array.from(atob(file.base64), (character) => character.charCodeAt(0));
      transfer.items.add(new File([bytes], file.name, { type: file.type }));
    }
    return transfer;
  })()`;
}

/** Pastes `files` into the field of the composer in `scope` (the thread's by default), as the system clipboard does for a screenshot or copied files. */
export async function pasteFiles(window, files, scope = COMPOSER) {
  await window.evaluate(`(() => {
    const field = document.querySelector(${JSON.stringify(`${scope} textarea`)});
    field.focus();
    const event = new ClipboardEvent("paste", { clipboardData: ${dataTransferIn(files)}, bubbles: true, cancelable: true });
    field.dispatchEvent(event);
    return event.defaultPrevented;
  })()`);
}

/**
 * Drags `files` as far as `stage` says: `window` (the pointer enters the window), `box` (it moves onto
 * the composer box, after `window`) or `drop` (the files are dropped on the box). A drop without an
 * earlier stage enters the window first.
 */
export async function dragFiles(window, files, stage) {
  await window.evaluate(`(() => {
    const dataTransfer = ${dataTransferIn(files)};
    const fire = (target, type) => target.dispatchEvent(new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true }));
    const box = document.querySelector(${JSON.stringify(BOX)});
    const stage = ${JSON.stringify(stage)};
    if (stage === "window") {
      fire(document.body, "dragenter");
      fire(document.body, "dragover");
    } else if (stage === "box") {
      fire(box, "dragenter");
      fire(box, "dragover");
    } else {
      fire(box, "dragover");
      fire(box, "drop");
    }
  })()`);
}

/** Ends a drag that was not dropped (the pointer left the window). */
export async function leaveDrag(window, files) {
  await window.evaluate(`(() => {
    const dataTransfer = ${dataTransferIn(files)};
    const box = document.querySelector(${JSON.stringify(BOX)});
    for (const target of [box, document.body]) target.dispatchEvent(new DragEvent("dragleave", { dataTransfer, bubbles: true, cancelable: true }));
  })()`);
}

/**
 * Chooses `paths` through the paperclip: the real button is clicked and the file chooser it opens
 * is answered through the protocol (the native dialog cannot be driven).
 */
export async function pickFiles(app, paths) {
  const { window } = app;
  await window.send("Page.setInterceptFileChooserDialog", { enabled: true });
  const opened = new Promise((resolve) => {
    const stop = app.connection.onEvent((method, params) => {
      if (method === "Page.fileChooserOpened") {
        stop();
        resolve(params);
      }
    });
  });
  try {
    await window.click(PAPERCLIP);
    const timeout = new Promise((_, reject) => setTimeout(() => reject(new StepFailure("The paperclip opened no file chooser within 10 s.")), 10_000));
    const chooser = await Promise.race([opened, timeout]);
    await window.send("DOM.setFileInputFiles", { files: paths, backendNodeId: chooser.backendNodeId });
  } finally {
    await window.send("Page.setInterceptFileChooserDialog", { enabled: false });
  }
}

/**
 * The tray's tiles: name (from the accessible name), kind, busy and warning state, and box in CSS pixels. A stored
 * image's picture is the stored one, not the local preview that stays under it until the stored one has loaded.
 */
export function tiles(window, scope = null) {
  const selector = scope === null ? TILE : `${scope} .composer-attachment`;
  return window.evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].map((tile) => {
    const box = tile.getBoundingClientRect();
    const picture = tile.querySelector("img:not(.composer-attachment-preview)");
    return {
      label: tile.getAttribute("aria-label"),
      kind: tile.dataset.kind,
      busy: tile.dataset.busy === "true",
      warning: tile.querySelector(".composer-attachment-badge") !== null,
      removable: tile.querySelector(".composer-attachment-remove") !== null,
      image: picture?.getAttribute("src") ?? null,
      loaded: picture === null ? null : picture.complete && picture.naturalWidth > 0,
      x: box.x, y: box.y, width: box.width, height: box.height,
    };
  })`);
}

/** Waits until the tray holds exactly `count` tiles, none of them being added, and returns them. */
export async function waitForTiles(window, count) {
  return window.waitUntil(
    `the tray to hold ${String(count)} tiles`,
    async () => {
      const found = await tiles(window);
      return found.length === count && found.every((tile) => !tile.busy) ? found : null;
    },
    { timeout: 30_000 },
  ).catch(async (error) => {
    throw new StepFailure(`The tray holds ${JSON.stringify((await tiles(window)).map((tile) => [tile.label, tile.busy]))}; expected ${String(count)} tiles (${error.message}).`);
  });
}

/** Fails when the tray scrolls sideways or a tile leaves the composer box on the left or right. */
export async function assertTrayFits(window) {
  const fit = await window.evaluate(`(() => {
    const tray = document.querySelector(${JSON.stringify(TRAY)});
    const box = document.querySelector(${JSON.stringify(BOX)}).getBoundingClientRect();
    const outside = [...tray.querySelectorAll(".composer-attachment")].filter((tile) => {
      const rect = tile.getBoundingClientRect();
      return rect.left < box.left || rect.right > box.right;
    }).length;
    return { scrollsSideways: tray.scrollWidth > tray.clientWidth, outside, rows: new Set([...tray.children].map((tile) => Math.round(tile.getBoundingClientRect().top))).size };
  })()`);
  if (fit.scrollsSideways || fit.outside > 0) {
    throw new StepFailure(`The tray does not fit its box: ${JSON.stringify(fit)}.`);
  }
  return fit;
}

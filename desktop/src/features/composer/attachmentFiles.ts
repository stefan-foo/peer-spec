import type { Attachment } from "../../generated/bindings";
import { attachmentUrl } from "../../ipc/attachments";

/**
 * The files of a composer's attachments before they reach the core: what kind they are, their
 * names, the limits the interface checks ahead of the core for instant feedback, and the shrinking
 * of big screenshots. The core decides the media type from the bytes and enforces every limit
 * again (`attachments.rs`); this file never replaces that check.
 */

/** The most attachments one message holds (`MAX_ATTACHMENTS`). */
export const maxAttachments = 10;
/** The largest image in bytes (`MAX_IMAGE_BYTES`). */
export const maxImageBytes = 5 * 1024 * 1024;
/** The largest file that is not an image, in bytes (`MAX_FILE_BYTES`). */
export const maxFileBytes = 20 * 1024 * 1024;
/** The most bytes one message's attachments hold together (`MAX_TOTAL_BYTES`). */
export const maxTotalBytes = 32 * 1024 * 1024;
/** Images longer than this on a side are scaled down when they are added (the models do the same). */
export const maxImageSide = 2576;

/** A picture the models can look at, or any other file the agent reads by its path. */
export type AttachmentKind = "image" | "file";

const imageTypes: ReadonlySet<string> = new Set(["image/png", "image/jpeg", "image/webp", "image/gif"]);
/** The types a canvas re-encodes without losing what the person sees; a GIF keeps its bytes. */
const shrinkableTypes: ReadonlySet<string> = new Set(["image/png", "image/jpeg", "image/webp"]);
const extensions: Readonly<Record<string, string>> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
};
const typesByExtension: Readonly<Record<string, string>> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  gif: "image/gif",
};

/** The type a file claims, from the system or, when it names none, from its extension. */
export function claimedType(file: { name: string; type: string }): string {
  if (file.type !== "") return file.type;
  const dot = file.name.lastIndexOf(".");
  return dot < 0 ? "" : (typesByExtension[file.name.slice(dot + 1).toLowerCase()] ?? "");
}

/** Whether a file is shown as a picture; the core's own reading of the bytes decides what it really is. */
export function kindOf(file: { name: string; type: string }): AttachmentKind {
  return imageTypes.has(claimedType(file)) ? "image" : "file";
}

/** Whether `file` may have been pasted as a bare image: the system names a pasted screenshot `image.png` or nothing. */
function isBareImage(file: { name: string; type: string }): boolean {
  return kindOf(file) === "image" && (file.name === "" || /^image\.[a-z0-9]+$/i.test(file.name));
}

/**
 * The name a pasted file gets. A pasted screenshot arrives as `image.png` or nameless and is named
 * `image.png`, `image-1.png`, … (the first not used by `taken`); a pasted file that has a name keeps it.
 */
export function pastedName(file: { name: string; type: string }, taken: ReadonlySet<string>): string {
  if (!isBareImage(file)) return file.name;
  const extension = extensions[claimedType(file)] ?? "png";
  for (let index = 0; ; index += 1) {
    const candidate = index === 0 ? `image.${extension}` : `image-${String(index)}.${extension}`;
    if (!taken.has(candidate)) return candidate;
  }
}

/** The room left for new attachments of a message that already holds `held` bytes in `count` files. */
export interface Holdings {
  count: number;
  bytes: number;
}

/** The holdings of the attachments a draft lists. */
export function holdingsOf(attachments: readonly Pick<Attachment, "bytes">[]): Holdings {
  return { count: attachments.length, bytes: attachments.reduce((total, item) => total + item.bytes, 0) };
}

function megabytes(bytes: number): string {
  return `${String(bytes / (1024 * 1024))} MB`;
}

/** Why a message cannot take a file of `size` bytes beside what it holds, or `null` when it can. */
export function limitRefusal(held: Holdings, kind: AttachmentKind, size: number): string | null {
  if (held.count >= maxAttachments) return `a message holds at most ${String(maxAttachments)} attachments`;
  if (size === 0) return "it is empty";
  if (kind === "image" && size > maxImageBytes) return `an image can be at most ${megabytes(maxImageBytes)}`;
  if (size > maxFileBytes) return `a file can be at most ${megabytes(maxFileBytes)}`;
  if (held.bytes + size > maxTotalBytes) {
    return `a message's attachments can be at most ${megabytes(maxTotalBytes)} together`;
  }
  return null;
}

/** The sentence that tells a file was not added and why. */
export function refusalText(name: string, reason: string): string {
  return `${name} wasn’t added: ${reason}.`;
}

/** A file ready to upload: its bytes, shrunk when it was a big image. */
export interface PreparedFile {
  blob: Blob;
}

/**
 * The bytes to upload for `file`. A PNG, JPEG or WebP longer than {@link maxImageSide} on a side is
 * drawn smaller on a canvas and keeps its type (PNG stays PNG; JPEG and WebP are re-encoded at high
 * quality); anything else, and an image that cannot be decoded here, is sent as it is, because the
 * core decides what a file is and refuses a damaged one.
 */
export async function prepareFile(file: File): Promise<PreparedFile> {
  const type = claimedType(file);
  if (!shrinkableTypes.has(type)) return { blob: file };
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    return { blob: file };
  }
  try {
    const longest = Math.max(bitmap.width, bitmap.height);
    if (longest <= maxImageSide) return { blob: file };
    const scale = maxImageSide / longest;
    const width = Math.max(1, Math.round(bitmap.width * scale));
    const height = Math.max(1, Math.round(bitmap.height * scale));
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d");
    if (context === null) return { blob: file };
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, width, height);
    const blob = await canvas.convertToBlob({ type, quality: 0.92 });
    // The canvas answers PNG when it cannot encode the type; a different type would be a different file.
    return blob.type === type ? { blob } : { blob: file };
  } finally {
    bitmap.close();
  }
}

/**
 * Resolves once the browser has the stored image of `attachment` decoded, so a tile that swaps its
 * local preview for the stored file does not flash empty. A file that is not an image, or an image
 * that does not load, resolves at once: the tile then shows what it can.
 */
export function storedImageReady(attachment: Attachment): Promise<void> {
  if (attachment.width === null) return Promise.resolve();
  return new Promise((resolve) => {
    const image = new Image();
    image.onload = () => {
      resolve();
    };
    image.onerror = () => {
      resolve();
    };
    image.src = attachmentUrl(attachment.digest);
  });
}

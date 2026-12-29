/** Check the image header before asking the browser to allocate pixels for a viewer's Blob.
 * The composer independently validates the JPEG that the review dialog produces. */
const maxImageBytes = 2 * 1024 * 1024;
export const maxDraftImagesBytes = 6 * 1024 * 1024;

export function isDraftImage(value: unknown): value is Blob {
  return (
    value instanceof Blob &&
    (value.type === "image/png" || value.type === "image/jpeg") &&
    value.size > 0 &&
    value.size <= maxImageBytes
  );
}

type Size = { width: number; height: number };

function pngSize(bytes: DataView): Size | null {
  // Eight signature bytes, followed by the complete 13-byte IHDR chunk and its CRC.
  if (
    bytes.byteLength < 33 ||
    bytes.getUint32(0) !== 0x89504e47 ||
    bytes.getUint32(4) !== 0x0d0a1a0a ||
    bytes.getUint32(8) !== 13 ||
    bytes.getUint32(12) !== 0x49484452
  )
    return null;
  return { width: bytes.getUint32(16), height: bytes.getUint32(20) };
}

/** Skip metadata by its declared segment length. A frame must precede the first scan.
 * This follows the JPEG marker grammar in peer-spec-core/src/attachments/image.rs. */
function jpegSize(bytes: DataView): Size | null {
  const end = bytes.byteLength;
  if (end < 4 || bytes.getUint16(0) !== 0xffd8) return null;
  let frame: Size | null = null;
  let at = 2;
  while (at < end) {
    if (bytes.getUint8(at) !== 0xff) return null;
    while (at < end && bytes.getUint8(at) === 0xff) at++;
    if (at + 3 > end) return null;
    const marker = bytes.getUint8(at++);
    if (marker === 0 || marker === 0xd8 || marker === 0xd9) return null;
    if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) continue;
    const length = bytes.getUint16(at);
    if (length < 2 || length > end - at) return null;
    if (marker === 0xda) return length >= 8 && at + length < end ? frame : null;
    if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) {
      if (frame || length < 11 || length !== 8 + 3 * bytes.getUint8(at + 7)) return null;
      frame = { height: bytes.getUint16(at + 3), width: bytes.getUint16(at + 5) };
    }
    at += length;
  }
  return null;
}

function fits({ width, height }: Size): boolean {
  return width > 0 && height > 0 && Math.max(width, height) <= 4096 && width * height <= 16_000_000;
}

/** Returns a bounded bitmap owned by the caller. EXIF orientation may exchange the axes. */
export async function decodeDraftImage(image: Blob): Promise<ImageBitmap> {
  if (!isDraftImage(image)) throw new Error("Choose a JPEG or PNG up to 2 MiB.");
  const bytes = new DataView(await image.arrayBuffer());
  const size = image.type === "image/png" ? pngSize(bytes) : jpegSize(bytes);
  if (!size) throw new Error("This picture has an invalid JPEG or PNG header.");
  if (!fits(size)) throw new Error("Choose a smaller picture and try again.");
  const bitmap = await createImageBitmap(image);
  const matches =
    (bitmap.width === size.width && bitmap.height === size.height) ||
    (bitmap.width === size.height && bitmap.height === size.width);
  if (!fits(bitmap) || !matches) {
    bitmap.close();
    throw new Error("The decoded image size does not match its header.");
  }
  return bitmap;
}

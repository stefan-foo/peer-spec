import type { Attachment } from "../../generated/bindings";
import { readAttachmentBytes } from "../../ipc/attachments";

/**
 * The image as a PNG, the one image type every clipboard accepts: PNG bytes are used as they are, any other type is
 * decoded and drawn on a canvas (an animated GIF copies its first frame).
 */
async function pngOf(bytes: ArrayBuffer, mediaType: string): Promise<Blob> {
  if (mediaType === "image/png") return new Blob([bytes], { type: "image/png" });
  const bitmap = await createImageBitmap(new Blob([bytes], { type: mediaType }));
  try {
    const canvas = document.createElement("canvas");
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    const context = canvas.getContext("2d");
    if (context === null) throw new Error("the image could not be drawn");
    context.drawImage(bitmap, 0, 0);
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((blob) => {
        if (blob === null) reject(new Error("the image could not be encoded"));
        else resolve(blob);
      }, "image/png");
    });
  } finally {
    bitmap.close();
  }
}

/**
 * Puts the image of `attachment` on the clipboard as PNG. The clipboard item is handed to the browser as a promise
 * of the PNG, so the write starts inside the click that asked for it.
 */
export function copyAttachmentImage(attachment: Attachment): Promise<void> {
  const png = readAttachmentBytes(attachment.digest).then((bytes) => pngOf(bytes, attachment.media_type));
  return navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
}

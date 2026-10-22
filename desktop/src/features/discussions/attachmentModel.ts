import type { Attachment } from "../../generated/bindings";

/** Whether the core stored `attachment` as an image (it decides the type from the bytes). */
export function isImageAttachment(attachment: Attachment): boolean {
  return attachment.media_type.startsWith("image/");
}

/** What opening one attachment of a message does. */
export type AttachmentOpening =
  | { kind: "preview"; images: readonly Attachment[]; index: number }
  | { kind: "file"; attachment: Attachment };

/**
 * What the transcript's request for attachment `index` of a message means: an image opens the preview at its
 * place among the message's images, any other file opens in its application. `null` for a position the message
 * does not have.
 */
export function attachmentOpening(
  attachments: ReadonlyArray<Attachment>,
  index: number,
): AttachmentOpening | null {
  const attachment = attachments[index];
  if (attachment === undefined) return null;
  if (!isImageAttachment(attachment)) return { kind: "file", attachment };
  const images = attachments.filter(isImageAttachment);
  return { kind: "preview", images, index: images.indexOf(attachment) };
}

import type { Attachment, LookedPicture } from "../../generated/bindings";

/** Whether `attachment` is an image: the core records a pixel size for exactly the files it decoded as one. */
export function isImageAttachment(attachment: Attachment): boolean {
  return attachment.width !== null;
}

/** What opening one attachment of a message does. */
export type AttachmentOpening =
  | { kind: "preview"; images: readonly Attachment[]; index: number }
  | { kind: "file"; attachment: Attachment };

/**
 * What the transcript's request for the attachment with `digest` means: an image opens the preview at its place
 * among the message's images, any other file opens in its application. `null` for a digest the message does not
 * list.
 */
export function attachmentOpening(
  attachments: ReadonlyArray<Attachment>,
  digest: string,
): AttachmentOpening | null {
  const attachment = attachments.find((item) => item.digest === digest);
  if (attachment === undefined) return null;
  if (!isImageAttachment(attachment)) return { kind: "file", attachment };
  const images = attachments.filter(isImageAttachment);
  return { kind: "preview", images, index: images.indexOf(attachment) };
}

/**
 * The pictures an agent looked at in one turn's work (SPEC-035 D7), as the images the preview shows: each named by
 * its screen, in the order the agent looked.
 */
export function lookedPictureImages(
  steps: ReadonlyArray<{ picture: LookedPicture | null }>,
): Attachment[] {
  return steps.flatMap(({ picture }) =>
    picture === null
      ? []
      : [
          {
            id: picture.digest,
            name: `Picture of ${picture.screen_path}`,
            media_type: picture.media_type,
            bytes: picture.bytes,
            width: picture.width,
            height: picture.height,
            digest: picture.digest,
          },
        ],
  );
}

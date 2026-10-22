import { type KeyboardEvent, type ReactElement, useEffect, useRef } from "react";

import { Icon, Tooltip, formatBytes } from "../../components";
import type { Attachment } from "../../generated/bindings";
import { attachmentUrl } from "../../ipc/attachments";
import { isImageAttachment } from "../discussions/attachmentModel";
import { claimedType } from "./attachmentFiles";
import type { PendingAttachment } from "./composerSession";

import "./attachments.css";

/** The short kind of a file for its card: "PDF", "Text" or the extension. */
function fileLabel(name: string, mediaType: string): string {
  if (mediaType === "application/pdf") return "PDF";
  if (mediaType === "text/plain") return "Text";
  const dot = name.lastIndexOf(".");
  return dot > 0 && dot < name.length - 1 ? name.slice(dot + 1).toUpperCase() : "File";
}

/** The cross of the remove control: two 1.5 px strokes about the circle's centre, not a text glyph. */
function Cross(): ReactElement {
  return (
    <svg
      className="composer-attachment-cross"
      width="18"
      height="18"
      viewBox="0 0 18 18"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d="M6.25 6.25 11.75 11.75M11.75 6.25 6.25 11.75" />
    </svg>
  );
}

/** What a tile shows: an attachment the core stored, or a file still being added. */
type TileItem = { stored: Attachment } | { pending: PendingAttachment };

/** What a tile says about its item, whichever kind it is. */
function describe(item: TileItem): { name: string; bytes: number; isImage: boolean; mediaType: string } {
  if ("stored" in item) {
    const { name, bytes, media_type: mediaType } = item.stored;
    return { name, bytes, isImage: isImageAttachment(item.stored), mediaType };
  }
  const { name, bytes, kind } = item.pending;
  return { name, bytes, isImage: kind === "image", mediaType: claimedType({ name, type: "" }) };
}

/**
 * The picture of a stored image tile. While the stored picture loads, the chosen file's local picture
 * stays under it (`preview`); the tile lets it go once the stored one has loaded, and when it goes away.
 */
function StoredPicture({
  attachment,
  preview,
  onPreviewDone,
}: {
  attachment: Attachment;
  preview: string | undefined;
  onPreviewDone: (attachmentId: string) => void;
}): ReactElement {
  const { id, digest } = attachment;
  useEffect(
    () => () => {
      onPreviewDone(id);
    },
    [id, onPreviewDone],
  );
  return (
    <>
      {preview !== undefined && (
        <img className="composer-attachment-preview" src={preview} alt="" draggable={false} />
      )}
      <img
        src={attachmentUrl(digest)}
        alt=""
        draggable={false}
        onLoad={() => {
          onPreviewDone(id);
        }}
      />
    </>
  );
}

function Tile({
  item,
  preview,
  unreadable,
  onRemove,
  onPreviewDone,
}: {
  item: TileItem;
  /** The local picture of a stored image that is still loading, if any. */
  preview: string | undefined;
  /** Why the selected model cannot read this image, or `null`. */
  unreadable: string | null;
  /** Takes the attachment off the draft; absent while it is being added. */
  onRemove: (() => void) | null;
  onPreviewDone: (attachmentId: string) => void;
}): ReactElement {
  const { name, bytes, isImage, mediaType } = describe(item);
  const busy = "pending" in item;
  const size = formatBytes(bytes);
  const warning = isImage ? unreadable : null;
  const onKeyDown = (event: KeyboardEvent<HTMLLIElement>): void => {
    if (onRemove === null || (event.key !== "Delete" && event.key !== "Backspace")) return;
    event.preventDefault();
    onRemove();
  };
  return (
    <Tooltip<HTMLLIElement> label={warning === null ? `${name} · ${size}` : `${name} · ${size} · ${warning}`}>
      {({ ref, describedBy }) => (
        <li
          ref={ref}
          className="composer-attachment"
          data-kind={isImage ? "image" : "file"}
          data-busy={busy || undefined}
          aria-label={`${name}, ${size}${busy ? ", being added" : ""}`}
          aria-describedby={describedBy}
          tabIndex={0}
          onKeyDown={onKeyDown}
        >
          {isImage ? (
            <span className="composer-attachment-picture">
              {"stored" in item ? (
                <StoredPicture attachment={item.stored} preview={preview} onPreviewDone={onPreviewDone} />
              ) : (
                item.pending.previewUrl !== null && (
                  <img src={item.pending.previewUrl} alt="" draggable={false} />
                )
              )}
            </span>
          ) : (
            <>
              <span className="composer-attachment-glyph">
                <Icon name="file" size={14} />
              </span>
              <span className="composer-attachment-text">
                <span className="composer-attachment-name">{name}</span>
                <span className="composer-attachment-meta">
                  {fileLabel(name, mediaType)} · {size}
                </span>
              </span>
            </>
          )}
          {busy && <span className="composer-attachment-busy" role="status" aria-label={`Adding ${name}`} />}
          {warning !== null && (
            // The tile's tooltip carries the warning too: a second tooltip on the badge would overlap it.
            <span className="composer-attachment-badge" role="img" aria-label={warning}>
              <Icon name="warning" size={11} filled />
            </span>
          )}
          {onRemove !== null && (
            <button
              type="button"
              className="composer-attachment-remove"
              aria-label={`Remove ${name}`}
              tabIndex={-1}
              onClick={onRemove}
            >
              <Cross />
            </button>
          )}
        </li>
      )}
    </Tooltip>
  );
}

/**
 * The attachments of a composer as a tray inside its box, above the text: a 48 px picture for an
 * image and a same-height card (glyph, name, kind and size) for another file, in one row that
 * wraps to a second row when the box is narrow and never scrolls sideways. Stored attachments come
 * first, then files still being added, whose tiles show the chosen file at once with a quiet busy
 * state. Each stored tile takes the focus; Delete or Backspace on it, or its remove control (shown
 * on hover and focus), takes the attachment off the draft. `unreadable` names why the selected model
 * cannot read an image, and the image tiles then carry a small warning. Renders nothing without
 * attachments.
 */
export function ComposerAttachments({
  attachments,
  pending,
  previews,
  unreadable,
  onRemove,
  onPreviewDone,
  onEmpty,
}: {
  attachments: readonly Attachment[];
  pending: readonly PendingAttachment[];
  /** The local picture of each stored image that is still loading, by attachment id. */
  previews: ReadonlyMap<string, string>;
  /** Why the selected model cannot read images (the tiles' warning), or `null`. */
  unreadable: string | null;
  onRemove: (attachmentId: string) => void;
  /** A stored image has loaded in its tile, or its tile went away: its local picture is let go. */
  onPreviewDone: (attachmentId: string) => void;
  /** The last tile was removed from the keyboard or the pointer: the focus has nowhere to go. */
  onEmpty: () => void;
}): ReactElement | null {
  const list = useRef<HTMLUListElement>(null);
  if (attachments.length === 0 && pending.length === 0) return null;
  const remove = (index: number, id: string): void => {
    // The focus moves to a neighbouring tile before the removed one leaves.
    const tiles = list.current?.querySelectorAll<HTMLElement>(".composer-attachment") ?? [];
    const neighbour =
      index + 1 < attachments.length ? tiles[index + 1] : index > 0 ? tiles[index - 1] : undefined;
    if (neighbour === undefined) onEmpty();
    else neighbour.focus();
    onRemove(id);
  };
  return (
    <ul className="composer-attachments" ref={list} aria-label="Attachments">
      {attachments.map((attachment, index) => (
        <Tile
          key={attachment.id}
          item={{ stored: attachment }}
          preview={previews.get(attachment.id)}
          unreadable={unreadable}
          onRemove={() => {
            remove(index, attachment.id);
          }}
          onPreviewDone={onPreviewDone}
        />
      ))}
      {pending.map((item) => (
        <Tile
          key={item.key}
          item={{ pending: item }}
          preview={undefined}
          unreadable={unreadable}
          onRemove={null}
          onPreviewDone={onPreviewDone}
        />
      ))}
    </ul>
  );
}

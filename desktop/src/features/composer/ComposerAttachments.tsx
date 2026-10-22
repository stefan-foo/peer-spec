import { type KeyboardEvent, type ReactElement, useRef } from "react";

import { Icon, formatBytes } from "../../components";
import type { Attachment } from "../../generated/bindings";
import { attachmentUrl } from "../../ipc/attachments";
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

interface TileProps {
  name: string;
  /** What the tile's tooltip and spoken name add to the file name. */
  size: string;
  isImage: boolean;
  /** The picture of an image tile. */
  source: string | null;
  mediaType: string;
  /** The file is still being added. */
  busy: boolean;
  /** The selected model cannot read this image. */
  unreadable: string | null;
  /** Takes the attachment off the draft; absent while it is being added. */
  onRemove: (() => void) | null;
}

function Tile({
  name,
  size,
  isImage,
  source,
  mediaType,
  busy,
  unreadable,
  onRemove,
}: TileProps): ReactElement {
  const onKeyDown = (event: KeyboardEvent<HTMLLIElement>): void => {
    if (onRemove === null || (event.key !== "Delete" && event.key !== "Backspace")) return;
    event.preventDefault();
    onRemove();
  };
  return (
    <li
      className="composer-attachment"
      data-kind={isImage ? "image" : "file"}
      data-busy={busy || undefined}
      aria-label={`${name}, ${size}${busy ? ", being added" : ""}`}
      title={`${name} · ${size}`}
      tabIndex={0}
      onKeyDown={onKeyDown}
    >
      {isImage ? (
        <span className="composer-attachment-picture">
          {source !== null && <img src={source} alt="" draggable={false} />}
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
      {unreadable !== null && (
        <span className="composer-attachment-badge" role="img" aria-label={unreadable} title={unreadable}>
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
  unreadable,
  onRemove,
  onEmpty,
}: {
  attachments: readonly Attachment[];
  pending: readonly PendingAttachment[];
  /** Why the selected model cannot read images (the tiles' warning), or `null`. */
  unreadable: string | null;
  onRemove: (attachmentId: string) => void;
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
      {attachments.map((item, index) => (
        <Tile
          key={item.id}
          name={item.name}
          size={formatBytes(item.bytes)}
          isImage={item.width !== null}
          source={item.width === null ? null : attachmentUrl(item.digest)}
          mediaType={item.media_type}
          busy={false}
          unreadable={item.width === null ? null : unreadable}
          onRemove={() => {
            remove(index, item.id);
          }}
        />
      ))}
      {pending.map((item) => (
        <Tile
          key={item.key}
          name={item.name}
          size={formatBytes(item.bytes)}
          isImage={item.kind === "image"}
          source={item.previewUrl}
          mediaType={claimedType({ name: item.name, type: "" })}
          busy
          unreadable={item.kind === "image" ? unreadable : null}
          onRemove={null}
        />
      ))}
    </ul>
  );
}

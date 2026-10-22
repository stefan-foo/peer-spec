import { type KeyboardEvent, type ReactElement, useEffect, useRef, useState } from "react";

import {
  Icon,
  IconButton,
  InlineNotice,
  formatBytes,
  useModalDialog,
  useReturnFocusOnClose,
} from "../../components";
import type { Attachment } from "../../generated/bindings";
import { attachmentUrl, openAttachment } from "../../ipc/attachments";
import { describeFailure } from "../../ipc/host";
import { copyAttachmentImage } from "./copyAttachmentImage";

import "./attachmentPreview.css";

/** How long the check stays on Copy image after the image reached the clipboard. */
const copiedMilliseconds = 1500;

/*
 * Phosphor Copy and ArrowSquareOut (regular weight, 256-unit grid) for Copy image and Open in default app,
 * drawn like `Icon` draws its glyphs; the shared icon set takes them when another screen needs them.
 */
const copyPath =
  "M216,32H88a8,8,0,0,0-8,8V80H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H168a8,8,0,0,0,8-8V176h40a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32ZM160,208H48V96H160Zm48-48H176V88a8,8,0,0,0-8-8H96V48H208Z";
const openPath =
  "M224,104a8,8,0,0,1-16,0V59.32l-66.33,66.34a8,8,0,0,1-11.32-11.32L196.68,48H152a8,8,0,0,1,0-16h64a8,8,0,0,1,8,8Zm-40,24a8,8,0,0,0-8,8v72H48V80h72a8,8,0,0,0,0-16H48A16,16,0,0,0,32,80V208a16,16,0,0,0,16,16H176a16,16,0,0,0,16-16V136A8,8,0,0,0,184,128Z";

function Glyph({ path }: { path: string }): ReactElement {
  return (
    <svg
      className="ps-icon"
      width={16}
      height={16}
      viewBox="0 0 256 256"
      fill="currentColor"
      stroke="currentColor"
      strokeWidth={8}
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d={path} />
    </svg>
  );
}

/** The line beside the name: the place among the images, the pixel size and the file size. */
function metaText(attachment: Attachment, index: number, count: number): string {
  const parts = [`${String(index + 1)} of ${String(count)}`];
  if (attachment.width !== null && attachment.height !== null)
    parts.push(`${String(attachment.width)} × ${String(attachment.height)}`);
  parts.push(formatBytes(attachment.bytes));
  return parts.join(" · ");
}

/**
 * The preview of a message's images: a native modal `<dialog>` over the whole window (top layer, outside the
 * sandboxed transcript frame) with the image fitted to the window, previous and next (arrows and the left and
 * right keys), a filmstrip of every image of the message, the name and size, Copy image, Open in default app and
 * Close (also Escape). Closing gives the focus back to what had it, the transcript. The component owns only which
 * image is shown and what its actions did; the bytes come from the host's attachment route.
 */
export function AttachmentPreview({
  images,
  initialIndex,
  onClose: closed,
}: {
  images: readonly Attachment[];
  initialIndex: number;
  onClose: () => void;
}): ReactElement | null {
  const dialogRef = useRef<HTMLDialogElement>(null);
  // The dialog goes away with its component, which the browser does not treat as closing it, so the focus is given
  // back here (to the transcript frame, where the person opened it from).
  const returnFocus = useReturnFocusOnClose();
  const onClose = (): void => {
    returnFocus();
    closed();
  };
  const handlers = useModalDialog(dialogRef, { onCancel: onClose });
  const [index, setIndex] = useState(() => Math.min(Math.max(initialIndex, 0), images.length - 1));
  const [failedDigests, setFailedDigests] = useState<ReadonlySet<string>>(new Set());
  const [copied, setCopied] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const current = images[index];

  // The dialog itself holds the focus at first, so no button shows a ring or a tooltip before the person uses one.
  useEffect(() => {
    dialogRef.current?.focus({ preventScroll: true });
  }, []);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, copiedMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);
  const filmstripCurrent = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    filmstripCurrent.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [index]);

  if (current === undefined) return null;

  const go = (target: number): void => {
    setIndex(target);
    setCopied(false);
    setFailure(null);
  };
  const previous = index > 0 ? index - 1 : null;
  const next = index < images.length - 1 ? index + 1 : null;

  const onKeyDown = (event: KeyboardEvent<HTMLDialogElement>): void => {
    if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    const target = event.key === "ArrowLeft" ? previous : event.key === "ArrowRight" ? next : null;
    if (target === null) return;
    event.preventDefault();
    go(target);
  };

  const copy = (): void => {
    setFailure(null);
    copyAttachmentImage(current).then(
      () => {
        setCopied(true);
      },
      (error: unknown) => {
        setFailure(`The image could not be copied: ${describeFailure(error)}`);
      },
    );
  };
  const open = (): void => {
    setFailure(null);
    openAttachment(current.digest, current.name).catch((error: unknown) => {
      setFailure(`${current.name} could not be opened: ${describeFailure(error)}`);
    });
  };

  return (
    <dialog
      ref={dialogRef}
      className="attachment-preview"
      aria-label={`Preview of ${current.name}`}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      {...handlers}
    >
      <div className="attachment-preview-bar">
        <span className="attachment-preview-name" title={current.name}>
          {current.name}
        </span>
        <span className="attachment-preview-meta">{metaText(current, index, images.length)}</span>
        <span className="attachment-preview-spacer" />
        <IconButton
          label={copied ? "Copied" : "Copy image"}
          icon={copied ? <Icon name="check" /> : <Glyph path={copyPath} />}
          onClick={copy}
        />
        <IconButton label="Open in default app" icon={<Glyph path={openPath} />} onClick={open} />
        <IconButton label="Close" icon={<Icon name="close" />} onClick={onClose} />
      </div>
      <div
        className="attachment-preview-stage"
        onClick={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
      >
        {failedDigests.has(current.digest) ? (
          <p className="attachment-preview-failed" role="status">
            {current.name} could not be loaded
          </p>
        ) : (
          <img
            key={current.digest}
            className="attachment-preview-image"
            src={attachmentUrl(current.digest)}
            alt={current.name}
            onError={() => {
              setFailedDigests((digests) => new Set(digests).add(current.digest));
            }}
          />
        )}
        {previous !== null && (
          <span className="attachment-preview-step" data-side="previous">
            <IconButton
              label="Previous image"
              icon={<Icon name="back" />}
              onClick={() => {
                go(previous);
              }}
            />
          </span>
        )}
        {next !== null && (
          <span className="attachment-preview-step" data-side="next">
            <IconButton
              label="Next image"
              icon={<Icon name="disclosure" />}
              onClick={() => {
                go(next);
              }}
            />
          </span>
        )}
        {failure !== null && (
          <div className="attachment-preview-notice">
            <InlineNotice
              density="compact"
              onDismiss={() => {
                setFailure(null);
              }}
            >
              {failure}
            </InlineNotice>
          </div>
        )}
      </div>
      <div className="attachment-preview-filmstrip" role="group" aria-label="Images in this message">
        {images.map((image, position) => (
          <button
            key={image.id}
            ref={position === index ? filmstripCurrent : undefined}
            type="button"
            className="attachment-preview-thumbnail"
            aria-label={image.name}
            aria-current={position === index ? "true" : undefined}
            title={image.name}
            onClick={() => {
              go(position);
            }}
          >
            <img src={attachmentUrl(image.digest)} alt="" />
          </button>
        ))}
      </div>
    </dialog>
  );
}

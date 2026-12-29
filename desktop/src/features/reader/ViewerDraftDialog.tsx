import { useEffect, useState } from "react";

import { Button, InlineNotice, LoadingStatus, ModalDialog } from "../../components";
import type { ViewerAskContext } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { maxImageSide, maxImageBytes } from "../composer/attachmentFiles";
import type { ViewerDraft } from "./pluginViewerMessages";
import { decodeDraftImage, maxDraftImagesBytes } from "./viewerDraftImage";

import "./ViewerDraftDialog.css";

export interface ViewerDraftOrigin {
  extension: string;
  path: string;
  passage: string;
}

export interface ViewerDraftOffer {
  origin: ViewerDraftOrigin;
  draft: ViewerDraft;
  context: ViewerAskContext | undefined;
}

// Never relay viewer-selected filenames, metadata or trailing bytes. The exact re-encoded
// pixels shown by this dialog are the attachments given to the ordinary composer.
async function picture(image: Blob, index: number): Promise<File> {
  const bitmap = await decodeDraftImage(image);
  try {
    const scale = Math.min(1, maxImageSide / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Image preview is unavailable.");
    context.fillStyle = "white";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const encoded = await new Promise<Blob | null>((done) => {
      canvas.toBlob(done, "image/jpeg", 0.94);
    });
    if (!encoded || encoded.type !== "image/jpeg" || !encoded.size || encoded.size > maxImageBytes) {
      throw new Error("This picture cannot be prepared. Try a smaller image.");
    }
    return new File([encoded], `image-${String(index + 1)}.jpg`, { type: encoded.type });
  } finally {
    bitmap.close();
  }
}

export function ViewerDraftDialog({
  offer,
  decide,
}: {
  offer: ViewerDraftOffer;
  decide: (files: File[] | null) => void;
}) {
  const { draft, context } = offer;
  const peers = draft.recipient === "peers";
  const [photos, setPhotos] = useState<{ file: File; url: string }[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [shown, setShown] = useState<Set<string>>(() => new Set());
  useEffect(() => {
    let active = true;
    const prepared: { file: File; url: string }[] = [];
    const prepare = async () => {
      let size = 0;
      for (const [index, image] of draft.images.entries()) {
        const file = await picture(image, index);
        if (!active) return;
        size += file.size;
        if (size > maxDraftImagesBytes) throw new Error("Choose fewer or smaller images for this draft.");
        prepared.push({ file, url: URL.createObjectURL(file) });
      }
      if (active) setPhotos(prepared);
    };
    if (draft.images.length)
      void prepare().catch((reason: unknown) => {
        if (active) setError(describeFailure(reason));
      });
    return () => {
      active = false;
      for (const item of prepared) URL.revokeObjectURL(item.url);
    };
  }, [draft]);
  const ready = error === null && shown.size === draft.images.length;
  return (
    <ModalDialog
      title={peers ? "Prepare a group message?" : "Prepare a private question?"}
      className="viewer-draft-dialog"
      onCancel={() => {
        decide(null);
      }}
    >
      <div className="dialog-form">
        <span>
          {peers
            ? "Everyone with access to this shared discussion can read your message after you post it."
            : "Only you will see this discussion. Sending the question will share its contents with your agent."}
        </span>
        <div>
          <span className="dialog-subtitle">
            {offer.origin.extension} · {offer.origin.path}
          </span>
          <div className="viewer-draft-quote">{offer.origin.passage}</div>
        </div>
        <div className="viewer-draft-body">{draft.message}</div>
        {context && (
          <details>
            <summary>Agent context · {context.label}</summary>
            <div className="viewer-draft-body">{context.instructions}</div>
          </details>
        )}
        {error !== null ? (
          <InlineNotice title="Picture unavailable">{error}</InlineNotice>
        ) : !ready ? (
          <LoadingStatus>Preparing pictures…</LoadingStatus>
        ) : null}
        {photos.length > 0 && (
          <div className="viewer-draft-images">
            {photos.map(({ url, file }) => (
              <img
                key={url}
                src={url}
                alt={file.name}
                onLoad={() => {
                  setShown((previous) => new Set(previous).add(url));
                }}
                onError={() => {
                  setError("This picture could not be displayed. Choose another image.");
                }}
              />
            ))}
          </div>
        )}
        <span className="dialog-subtitle">Review and edit in the composer before sending.</span>
        <div className="dialog-actions">
          <Button
            onClick={() => {
              decide(null);
            }}
          >
            Cancel
          </Button>
          <Button
            variant="prominent"
            disabled={!ready}
            onClick={() => {
              decide(photos.map((item) => item.file));
            }}
          >
            Open draft
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}

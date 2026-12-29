import { useCallback, useLayoutEffect, useRef, useState } from "react";

import { Button, ModalDialog } from "../../components";
import type { ViewerAskContext } from "../../generated/bindings";
import { openExternalLink } from "../../ipc/references";
import { ViewerDraftDialog, type ViewerDraftOffer, type ViewerDraftOrigin } from "./ViewerDraftDialog";
import type { ViewerDraft } from "./pluginViewerMessages";

type Offer = {
  scope: string;
  reject: (error: Error) => void;
} & (
  | { kind: "link"; address: string; extension: string; resolve: () => void }
  | ({ kind: "draft"; resolve: (files: File[]) => void } & ViewerDraftOffer)
);

/** The host owns a single confirmation, invalidated as soon as the source or its authority changes. */
export function useViewerReview(scope: string) {
  const [offer, setOffer] = useState<Offer | null>(null);
  const pending = useRef<Offer | null>(null);
  useLayoutEffect(
    () => () => {
      if (pending.current?.scope !== scope) return;
      pending.current.reject(new Error("The document or its permissions changed. Try again."));
      pending.current = null;
      setOffer(null);
    },
    [scope],
  );

  const review = useCallback((next: Offer) => {
    if (pending.current) {
      next.reject(new Error("Finish the open review first."));
      return;
    }
    pending.current = next;
    setOffer(next);
  }, []);
  const reviewDraft = useCallback(
    (draft: ViewerDraft, context: ViewerAskContext | undefined, origin: ViewerDraftOrigin) =>
      new Promise<File[]>((resolve, reject) => {
        review({ kind: "draft", scope, draft, context, origin, resolve, reject });
      }),
    [scope, review],
  );
  const reviewLink = useCallback(
    (address: string, extension: string) =>
      new Promise<void>((resolve, reject) => {
        review({ kind: "link", scope, address, extension, resolve, reject });
      }),
    [scope, review],
  );

  const consume = (current: Offer) => {
    if (current !== pending.current || current.scope !== scope) return false;
    pending.current = null;
    setOffer(null);
    return true;
  };

  let dialog = null;
  if (offer?.scope === scope) {
    if (offer.kind === "draft") {
      dialog = (
        <ViewerDraftDialog
          offer={offer}
          decide={(files) => {
            if (!consume(offer)) return;
            if (files === null) offer.reject(new Error("Draft cancelled. Nothing was sent."));
            else offer.resolve(files);
          }}
        />
      );
    } else {
      const cancel = () => {
        if (consume(offer)) offer.reject(new Error("Link cancelled."));
      };
      dialog = (
        <ModalDialog title="Open in your browser?" onCancel={cancel} className="viewer-link-dialog">
          <div className="dialog-form">
            <span>{offer.extension} wants to open a link from this document.</span>
            <strong dir="ltr">{new URL(offer.address).host}</strong>
            <div className="viewer-draft-body" dir="ltr">
              {offer.address}
            </div>
            <div className="dialog-actions">
              <Button onClick={cancel}>Cancel</Button>
              <Button
                variant="prominent"
                onClick={() => {
                  if (consume(offer)) void openExternalLink(offer.address).then(offer.resolve, offer.reject);
                }}
              >
                Open link
              </Button>
            </div>
          </div>
        </ModalDialog>
      );
    }
  }
  return { reviewDraft, reviewLink, dialog };
}

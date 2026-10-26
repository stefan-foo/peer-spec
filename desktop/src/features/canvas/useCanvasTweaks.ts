import { type RefObject, useCallback, useState } from "react";

import type { CustomProperty, DesignSystem, OwnChangeReceipt } from "../../generated/bindings";
import { applyDesignEdit, postToDesignFrame } from "../../ipc/design";
import { ownChangeFailure } from "../design/ownChangeFailure";
import { galleryFile } from "./componentsSection";
import type { LiveFrames } from "./useScreenMessages";

/** What the canvas bar's Tweaks button and its popover need. */
export interface CanvasTweaks {
  open: boolean;
  /** Why Tweaks cannot be used, or `null`. */
  unavailable: string | null;
  busy: boolean;
  tokens: readonly CustomProperty[];
  /** The values being previewed by token name, which the Tokens frame shows too. */
  previews: ReadonlyMap<string, string>;
  failure: string | null;
  dismissFailure: () => void;
  toggle: () => void;
  close: () => void;
  onPreview: (token: CustomProperty, value: string) => void;
  onRevert: () => void;
  onApply: (token: CustomProperty, value: string) => void;
}

/**
 * Tweaks on a canvas (SPEC-024 REQ-180.5, REQ-235, design §23): the tokens of the design system's
 * `tokens.css`. A change previews in every live screen of the canvas (`applyTweaks`, nothing
 * written) and is applied on release or Enter as an own change of the design system's
 * specification: a token edit through its gallery, which links `tokens.css`. The written file
 * reloads the canvas, and with it the screens, and goes on the canvas's undo stack (`onWritten`,
 * SCN-578). `designSystem` is `null` while the canvas shows no Components section; Tweaks is then
 * not offered.
 */
export function useCanvasTweaks({
  designSystem,
  frames,
  scripts,
  onWritten,
}: {
  designSystem: DesignSystem | null;
  frames: RefObject<LiveFrames>;
  /** The project runs the screens' scripts; previews need the frame's probe. */
  scripts: boolean;
  /** A token was written to the design system's `tokens.css` (named by `written`) as an own change. */
  onWritten: (receipt: OwnChangeReceipt, written: string) => void;
}): CanvasTweaks {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [previews, setPreviews] = useState<{ revision: string | null; values: ReadonlyMap<string, string> }>({
    revision: null,
    values: new Map(),
  });
  // Previews last until the written tokens arrive with a new revision.
  const tokensRevision = designSystem?.tokens_revision ?? null;
  const shownPreviews = previews.revision === tokensRevision ? previews.values : noPreviews;

  const unavailable =
    designSystem === null
      ? null
      : !scripts
        ? "Scripts are off until you trust this project"
        : designSystem.tokens.length === 0
          ? "The design system declares no tokens"
          : designSystem.gallery_revision === null
            ? `The design system has no ${galleryFile}`
            : null;
  if (open && unavailable !== null) setOpen(false);

  const post = useCallback(
    (command: Parameters<typeof postToDesignFrame>[1]) => {
      for (const { frame } of frames.current.values()) {
        const target = frame.contentWindow;
        if (target !== null) postToDesignFrame(target, command);
      }
    },
    [frames],
  );
  const onPreview = useCallback(
    (token: CustomProperty, value: string) => {
      const values = new Map(shownPreviews).set(token.name, value);
      setPreviews({ revision: tokensRevision, values });
      post({
        name: "applyTweaks",
        payload: { tweaks: [...values].map(([name, shown]) => ({ name, value: shown })) },
      });
    },
    [shownPreviews, tokensRevision, post],
  );
  const onRevert = useCallback(() => {
    setPreviews({ revision: tokensRevision, values: new Map() });
    post({ name: "revertPreviews", payload: {} });
  }, [tokensRevision, post]);
  const onApply = useCallback(
    (token: CustomProperty, value: string) => {
      const gallery = designSystem?.gallery_revision ?? null;
      if (designSystem === null || gallery === null || busy) return;
      setBusy(true);
      setFailure(null);
      applyDesignEdit(designSystem.specification_id, galleryFile, gallery, {
        Token: { name: token.name, value },
      })
        .then((receipt) => {
          onWritten(receipt, `${designSystem.specification_id}/tokens.css`);
        })
        .catch((error: unknown) => {
          setFailure(ownChangeFailure(error).message);
          onRevert();
        })
        .finally(() => {
          setBusy(false);
        });
    },
    [designSystem, busy, onRevert, onWritten],
  );
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const toggle = useCallback(() => {
    setOpen((shown) => !shown);
  }, []);
  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);
  return {
    open,
    unavailable,
    busy,
    tokens: designSystem?.tokens ?? noTokens,
    previews: shownPreviews,
    failure,
    dismissFailure,
    toggle,
    close,
    onPreview,
    onRevert,
    onApply,
  };
}

const noPreviews: ReadonlyMap<string, string> = new Map();
const noTokens: CustomProperty[] = [];

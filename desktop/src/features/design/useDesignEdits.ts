import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { CustomProperty, DesignEdit, OwnChangeReceipt } from "../../generated/bindings";
import { type StylePreview, applyDesignEdit, designCustomProperties, postToDesignFrame } from "../../ipc/design";
import { describeFailure, failureCode } from "../../ipc/host";
import { redoOwnChange, undoOwnChange } from "../../ipc/history";
import { useDesignMode } from "./DesignMode";
import { ownChangeFailure } from "./ownChangeFailure";
import {
  type UndoEntry,
  recorded,
  redoTarget,
  redone,
  refusedOn,
  undoTarget,
  undone,
} from "./undoStack";

/** Refusals that leave an undo stack entry unusable: its control stays disabled with the reason. */
const entryRefusals: ReadonlySet<string> = new Set(["changed_since", "no_longer_in_history"]);

/** What Undo or Redo would act on now, and why it cannot when it cannot. */
export interface StackStep {
  entry: UndoEntry | null;
  unavailable: string | null;
}

/**
 * The own changes a person makes from one shown design (SPEC-024 REQ-180, REQ-239.2, design §14,
 * §25): writes direct edits and token values through the core at the revision on screen, keeps the
 * design's undo stack (in `DesignMode`, so it outlives the surface) and walks it with Undo and Redo,
 * shows previews in the frame while a value is being changed, and reads the design's custom
 * properties. A write of another file than the design (a token in a stylesheet) does not change the
 * design's revision, so the view is registered again (`reloadView`). A refused write reverts the
 * previews and reports the reason; "The design changed" also reads the design again. After an edit
 * that keeps the selected element's offset, the reloaded frame is asked to select it again.
 */
export function useDesignEdits({
  specificationId,
  path,
  revision,
  frame,
  reloadView,
}: {
  specificationId: string;
  path: string;
  /** The saved revision on screen, which every write expects. */
  revision: string;
  frame: RefObject<HTMLIFrameElement | null>;
  reloadView: () => void;
}) {
  const { cache } = useWorkbenchData();
  const { undoStack, updateUndoStack } = useDesignMode();
  const [tokens, setTokens] = useState<{ key: string; tokens: CustomProperty[] } | null>(null);
  const [tokensRead, setTokensRead] = useState(0);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  // The element to select again once the frame of `revision` is ready, and the pick that answers it.
  const reselect = useRef<{ offset: number; revision: string } | null>(null);
  const restoring = useRef<number | null>(null);
  const revisionNow = useRef(revision);
  useLayoutEffect(() => {
    revisionNow.current = revision;
  });

  const tokensKey = `${specificationId}\u0000${path}\u0000${revision}`;
  useEffect(() => {
    let active = true;
    designCustomProperties(specificationId, path, revision).then(
      (read) => {
        if (active) setTokens({ key: tokensKey, tokens: read });
      },
      // A design read at another revision meanwhile is read again with it; Tweaks waits until then.
      () => undefined,
    );
    return () => {
      active = false;
    };
  }, [specificationId, path, revision, tokensKey, tokensRead]);

  const post = useCallback(
    (command: Parameters<typeof postToDesignFrame>[1]) => {
      const target = frame.current?.contentWindow;
      if (target !== null && target !== undefined) postToDesignFrame(target, command);
    },
    [frame],
  );
  const preview = useCallback(
    (previews: StylePreview[]) => {
      post({ name: "preview", payload: { previews } });
    },
    [post],
  );
  const tweak = useCallback(
    (tweaks: { name: string; value: string }[]) => {
      post({ name: "applyTweaks", payload: { tweaks } });
    },
    [post],
  );
  const revert = useCallback(() => {
    post({ name: "revertPreviews", payload: {} });
  }, [post]);

  /** A file other than the design was written: the design looks different at the same revision. */
  const otherFileWritten = useCallback(() => {
    setTokensRead((count) => count + 1);
    reloadView();
  }, [reloadView]);

  const failed = useCallback(
    (error: unknown) => {
      const refused = ownChangeFailure(error);
      revert();
      setFailure(refused.message);
      if (refused.designChanged) cache.refresh(entityKeys.document(specificationId, path));
    },
    [revert, cache, specificationId, path],
  );

  const exclusive = useCallback(async (work: () => Promise<void>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setFailure(null);
    try {
      await work();
    } finally {
      working.current = false;
      setBusy(false);
    }
  }, []);

  /** Records a written own change on the design's undo stack; `written` is the file it wrote. */
  const record = useCallback(
    (receipt: OwnChangeReceipt, written: string) => {
      updateUndoStack(specificationId, path, (stack) => recorded(stack, receipt.entry_id, written));
      if (written !== path) otherFileWritten();
    },
    [updateUndoStack, specificationId, path, otherFileWritten],
  );

  /**
   * Writes `edit` at the revision on screen. `written` is the file it changes (a token's declaring
   * stylesheet; the design otherwise); `reselect` is the selected element's offset when the edit
   * keeps it. Resolves whether it was written.
   */
  const apply = useCallback(
    (edit: DesignEdit, options: { written?: string; reselect?: number | undefined } = {}): Promise<boolean> => {
      let written = false;
      return exclusive(async () => {
        try {
          const receipt = await applyDesignEdit(specificationId, path, revision, edit);
          if (options.reselect !== undefined) reselect.current = { offset: options.reselect, revision: receipt.revision };
          record(receipt, options.written ?? path);
          written = true;
        } catch (error: unknown) {
          failed(error);
        }
      }).then(() => written);
    },
    [exclusive, specificationId, path, revision, record, failed],
  );

  const stack = undoStack(specificationId, path);
  const undoEntry = undoTarget(stack);
  const redoEntry = redoTarget(stack);
  const undoStep: StackStep = { entry: undoEntry, unavailable: undoEntry?.refused ?? null };
  const redoStep: StackStep = { entry: redoEntry, unavailable: redoEntry?.refused ?? null };

  // Undo and Redo act on the stack as it is when the key or button acts.
  const steps = useRef({ undo: undoStep, redo: redoStep });
  useLayoutEffect(() => {
    steps.current = { undo: undoStep, redo: redoStep };
  });
  const walk = useCallback(
    (direction: "undo" | "redo") => {
      const step = steps.current[direction];
      const entry = step.entry;
      if (entry === null || step.unavailable !== null) return;
      void exclusive(async () => {
        try {
          await (direction === "undo" ? undoOwnChange(entry.entryId) : redoOwnChange(entry.entryId));
          updateUndoStack(specificationId, path, (current) =>
            direction === "undo" ? undone(current, entry.entryId) : redone(current, entry.entryId),
          );
          if (entry.path !== path) otherFileWritten();
        } catch (error: unknown) {
          const code = failureCode(error);
          if (code !== undefined && entryRefusals.has(code)) {
            const reason = ownChangeFailure(error).message;
            updateUndoStack(specificationId, path, (current) => refusedOn(current, entry.entryId, reason));
            setFailure(reason);
          } else {
            setFailure(describeFailure(error));
          }
        }
      });
    },
    [exclusive, updateUndoStack, specificationId, path, otherFileWritten],
  );
  const undo = useCallback(() => {
    walk("undo");
  }, [walk]);
  const redo = useCallback(() => {
    walk("redo");
  }, [walk]);

  /** A restore from Version history is an own change too: it goes on the stack (design §14). */
  const restored = useCallback(
    (receipt: OwnChangeReceipt) => {
      updateUndoStack(specificationId, path, (current) => recorded(current, receipt.entry_id, path));
    },
    [updateUndoStack, specificationId, path],
  );

  /** The frame of the shown revision is ready: selects the element an edit kept selected. */
  const frameReady = useCallback(() => {
    const pending = reselect.current;
    if (pending === null || pending.revision !== revisionNow.current) return;
    reselect.current = null;
    restoring.current = pending.offset;
    post({ name: "select", payload: { offset: pending.offset } });
  }, [post]);

  /** Whether a pick of `offset` answers {@link frameReady}'s request rather than a click. */
  const restoredPick = useCallback((offset: number) => {
    const answers = restoring.current === offset;
    restoring.current = null;
    return answers;
  }, []);

  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);

  return {
    tokens: tokens?.key === tokensKey ? tokens.tokens : null,
    apply,
    preview,
    tweak,
    revert,
    undo,
    redo,
    undoStep,
    redoStep,
    restored,
    frameReady,
    restoredPick,
    failure,
    dismissFailure,
    busy,
  };
}

/** What the edits hook gives the surface. */
export type DesignEditControls = ReturnType<typeof useDesignEdits>;

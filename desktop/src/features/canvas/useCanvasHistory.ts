import { useCallback, useRef, useState } from "react";

import { useAppCommand } from "../../app/appCommands";
import type { OwnChangeReceipt } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { redoOwnChange, undoOwnChange } from "../../ipc/history";
import { useDesignMode } from "../design/DesignMode";
import { ownChangeFailure } from "../design/ownChangeFailure";
import { recorded, redoTarget, redone, refusedOn, undoTarget, undone } from "../design/undoStack";
import { useVersionHistory } from "../design/useVersionHistory";

/** Refusals that leave an undo stack entry unusable: its control stays disabled with the reason. */
const entryRefusals: ReadonlySet<string> = new Set(["changed_since", "no_longer_in_history"]);

/** An Undo or Redo control of the canvas bar: off with its reason when it cannot act. */
export interface CanvasStackStep {
  disabled: boolean;
  unavailable: string | null;
  onClick: () => void;
}

/**
 * The own changes made from one canvas (SPEC-024 REQ-234.2, REQ-239.2, REQ-240, design §14, §26):
 * the canvas's undo stack (kept in `DesignMode` with the designs' stacks, so it outlives the
 * surface) holding its arrangements and the canvas Tweaks it wrote to the design system's
 * `tokens.css`; Undo and Redo through the core by entry id; and the canvas's Version history panel
 * (Version history… in the canvas bar's menu and Ctrl+Shift+H) with Restore. None of it is offered
 * on a guest's device (D49, D60): `available` is false there.
 */
export function useCanvasHistory({
  specificationId,
  path,
  revision,
}: {
  specificationId: string;
  path: string;
  /** The canvas's saved revision, which a restore expects. */
  revision: string | null;
}) {
  const { undoStack, updateUndoStack, ownChanges } = useDesignMode();
  const available = ownChanges.available;
  const [failure, setFailure] = useState<string | null>(null);
  const [walking, setWalking] = useState(false);
  // Set at once, so a second Ctrl+Z pressed before the next render does not walk the same entry again.
  const walkingNow = useRef(false);

  /** A written own change from this canvas goes on its stack; `written` is the file it changed. */
  const record = useCallback(
    (receipt: OwnChangeReceipt, written: string) => {
      updateUndoStack(specificationId, path, (stack) => recorded(stack, receipt.entry_id, written));
    },
    [updateUndoStack, specificationId, path],
  );

  const stack = undoStack(specificationId, path);
  const walk = useCallback(
    (direction: "undo" | "redo") => {
      const entry = direction === "undo" ? undoTarget(stack) : redoTarget(stack);
      if (entry === null || entry.refused !== null || walkingNow.current) return;
      walkingNow.current = true;
      setWalking(true);
      setFailure(null);
      (direction === "undo" ? undoOwnChange(entry.entryId) : redoOwnChange(entry.entryId))
        .then(
          () => {
            updateUndoStack(specificationId, path, (current) =>
              direction === "undo" ? undone(current, entry.entryId) : redone(current, entry.entryId),
            );
          },
          (error: unknown) => {
            const code = failureCode(error);
            if (code !== undefined && entryRefusals.has(code)) {
              const reason = ownChangeFailure(error).message;
              updateUndoStack(specificationId, path, (current) => refusedOn(current, entry.entryId, reason));
              setFailure(reason);
            } else {
              setFailure(describeFailure(error));
            }
          },
        )
        .finally(() => {
          walkingNow.current = false;
          setWalking(false);
        });
    },
    [stack, updateUndoStack, specificationId, path],
  );
  const undo = useCallback(() => {
    walk("undo");
  }, [walk]);
  const redo = useCallback(() => {
    walk("redo");
  }, [walk]);
  const undoEntry = undoTarget(stack);
  const redoEntry = redoTarget(stack);
  const blocked = (entry: typeof undoEntry) => walking || entry === null || entry.refused !== null;

  // Version history: a panel at the stage's right edge, closed when the canvas changes.
  const [historyOpen, setHistoryOpen] = useState(false);
  const historyShown = available && historyOpen && revision !== null;
  const toggleHistory = useCallback(() => {
    setHistoryOpen((open) => !open);
  }, []);
  const closeHistory = useCallback(() => {
    setHistoryOpen(false);
  }, []);
  useAppCommand("version_history", toggleHistory, available && revision !== null);
  const restored = useCallback(
    (receipt: OwnChangeReceipt) => {
      record(receipt, path);
    },
    [record, path],
  );
  const versions = useVersionHistory({
    specificationId,
    path,
    revision: revision ?? "",
    open: historyShown,
    onRestored: restored,
  });

  return {
    available,
    record,
    undo,
    redo,
    undoControl: available
      ? { disabled: blocked(undoEntry), unavailable: undoEntry?.refused ?? null, onClick: undo }
      : null,
    redoControl: available
      ? { disabled: blocked(redoEntry), unavailable: redoEntry?.refused ?? null, onClick: redo }
      : null,
    failure,
    dismissFailure: () => {
      setFailure(null);
    },
    historyOpen: historyShown,
    toggleHistory,
    closeHistory,
    versions,
  };
}

export type CanvasHistory = ReturnType<typeof useCanvasHistory>;

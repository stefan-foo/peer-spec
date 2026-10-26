import { useCallback, useMemo, useState } from "react";

import type { Box, StageTransform } from "./canvasGeometry";
import type { CanvasModel, DesignScreen } from "./canvasModel";

/** The screen open in focus mode, with the view to go back to and what the bar changed. */
interface OpenScreen {
  node: string;
  /** The canvas's transform before the screen was opened. */
  restore: StageTransform;
  /** The size chosen in the bar, or `null` for the node's own. */
  size: { width: number; height: number } | null;
  /** The state chosen in the bar ("" for Default), or `null` for the node's own. */
  state: string | null;
}

/**
 * Open-screen focus mode (SPEC-024 REQ-232.4, design §20): one screen of the canvas opened large.
 * Opening fits the canvas to the screen and remembers the view; the other screens fade and take
 * no pointer (the stage's `data-focused`). The bar's state and size controls change only how the
 * screen is shown; the size reaches the canvas file only by Save size to canvas (an arrangement
 * edit, written by the caller). Closing returns to the view the canvas had.
 */
export function useCanvasFocus({
  model,
  transform,
  show,
  restore,
}: {
  model: CanvasModel | null;
  transform: StageTransform;
  show: (box: Box) => void;
  restore: (target: StageTransform) => void;
}) {
  const [open, setOpen] = useState<OpenScreen | null>(null);
  const node =
    open !== null && model?.screens.some((screen) => screen.id === open.node) === true ? open.node : null;

  /** The open screen as shown: the node with the chosen size and state. */
  const screen = useMemo((): DesignScreen | null => {
    const found = node === null ? undefined : model?.screens.find((candidate) => candidate.id === node);
    if (found === undefined || open === null) return null;
    return {
      ...found,
      box: open.size === null ? found.box : { ...found.box, ...open.size },
      state: open.state === null ? found.state : open.state === "" ? null : open.state,
    };
  }, [node, model, open]);

  const openScreen = useCallback(
    (id: string) => {
      const found = model?.screens.find((candidate) => candidate.id === id);
      if (found === undefined) return;
      setOpen((current) => ({ node: id, restore: current?.restore ?? transform, size: null, state: null }));
      show(found.box);
    },
    [model, transform, show],
  );

  const close = useCallback(() => {
    if (open === null) return;
    setOpen(null);
    restore(open.restore);
  }, [open, restore]);

  const setSize = useCallback(
    (size: { width: number; height: number } | null) => {
      if (open === null || screen === null) return;
      setOpen({ ...open, size });
      show({ ...screen.box, ...(size ?? model?.boxes.get(open.node) ?? screen.box) });
    },
    [open, screen, model, show],
  );

  const setState = useCallback(
    (state: string) => {
      if (open !== null) setOpen({ ...open, state });
    },
    [open],
  );

  /** The states the canvas names for the open screen's file (its nodes' fragments). */
  const states = useMemo(() => {
    if (screen === null || model === null) return [];
    const named = model.screens.flatMap((candidate) =>
      candidate.file === screen.file && candidate.state !== null ? [candidate.state] : [],
    );
    return [...new Set(named)];
  }, [screen, model]);

  return {
    /** The open screen as shown, or `null` on the canvas. */
    screen,
    /** The open screen's node as the canvas file has it. */
    node: node === null ? null : (model?.screens.find((candidate) => candidate.id === node) ?? null),
    states,
    openScreen,
    close,
    setSize,
    setState,
  };
}

export type CanvasFocus = ReturnType<typeof useCanvasFocus>;

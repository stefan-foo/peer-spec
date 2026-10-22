import { type RefObject, useEffect, useState } from "react";

/** Whether a drag carries files (a dragged selection or link carries none, and is left to the text field). */
function carriesFiles(event: DragEvent): boolean {
  return event.dataTransfer?.types.includes("Files") === true;
}

/** Where a file drag is, as far as a composer shows it. */
export interface AttachmentDrop {
  /** A file drag is over the window: the composer box draws a quiet border saying it takes the drop. */
  ready: boolean;
  /** The drag is over the composer box: the box draws its drop state. */
  over: boolean;
}

/**
 * Follows files dragged over the window and over `box`, the composer's drop target, and gives
 * `onFiles` the files dropped on it. The browser would open a file dropped anywhere else in the
 * window in place of the app, so a file drag is refused everywhere outside a box (the drop does
 * nothing). A drop on the box is taken even when attachments are not available, so the composer
 * can say why (`enabled` only decides whether the box draws its states). Nothing is listened to
 * while the composer is not mounted.
 */
export function useAttachmentDrop(
  box: RefObject<HTMLElement | null>,
  enabled: boolean,
  onFiles: (files: File[]) => void,
): AttachmentDrop {
  const [state, setState] = useState<AttachmentDrop>({ ready: false, over: false });

  useEffect(() => {
    const element = box.current;
    if (element === null) return;
    // dragenter and dragleave fire for every element the drag crosses, so each is counted.
    let windowDepth = 0;
    let boxDepth = 0;
    // Most of those events leave the state as it was, and then nothing renders.
    const settle = (): void => {
      const ready = windowDepth > 0;
      const over = boxDepth > 0;
      setState((current) => (current.ready === ready && current.over === over ? current : { ready, over }));
    };
    const reset = (): void => {
      windowDepth = 0;
      boxDepth = 0;
      settle();
    };
    const onWindowEnter = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      windowDepth += 1;
      settle();
    };
    const onWindowLeave = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      windowDepth = Math.max(0, windowDepth - 1);
      settle();
    };
    const onWindowOver = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      // Outside the box the drop does nothing, instead of the browser opening the file.
      event.preventDefault();
    };
    const onBoxEnter = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      boxDepth += 1;
      settle();
    };
    const onBoxLeave = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      boxDepth = Math.max(0, boxDepth - 1);
      settle();
    };
    const onBoxOver = (event: DragEvent): void => {
      if (!carriesFiles(event) || event.dataTransfer === null) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
    };
    const onDrop = (event: DragEvent): void => {
      if (!carriesFiles(event)) return;
      event.preventDefault();
      const dropped = element.contains(event.target as Node | null);
      const files = dropped ? Array.from(event.dataTransfer?.files ?? []) : [];
      reset();
      if (files.length > 0) onFiles(files);
    };
    window.addEventListener("dragenter", onWindowEnter);
    window.addEventListener("dragleave", onWindowLeave);
    window.addEventListener("dragover", onWindowOver);
    // Capture, so the drop is settled whichever element the drag ends on.
    window.addEventListener("drop", onDrop, true);
    window.addEventListener("dragend", reset);
    element.addEventListener("dragenter", onBoxEnter);
    element.addEventListener("dragleave", onBoxLeave);
    element.addEventListener("dragover", onBoxOver);
    return () => {
      window.removeEventListener("dragenter", onWindowEnter);
      window.removeEventListener("dragleave", onWindowLeave);
      window.removeEventListener("dragover", onWindowOver);
      window.removeEventListener("drop", onDrop, true);
      window.removeEventListener("dragend", reset);
      element.removeEventListener("dragenter", onBoxEnter);
      element.removeEventListener("dragleave", onBoxLeave);
      element.removeEventListener("dragover", onBoxOver);
    };
  }, [box, onFiles]);

  return enabled ? state : { ready: false, over: false };
}

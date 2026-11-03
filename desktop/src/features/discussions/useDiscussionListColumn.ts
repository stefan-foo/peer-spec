import { type RefObject, useCallback, useLayoutEffect, useState } from "react";

/**
 * The panel width under which the expanded browser cannot keep its list column beside a readable thread
 * (the list column's widest size plus the thread's reading column at its minimum); the list then floats
 * over the thread instead.
 */
export const narrowPanelWidth = 880;

const hiddenStorageKey = "peer-spec.discussionListHidden";

function readHidden(): boolean {
  try {
    return window.localStorage.getItem(hiddenStorageKey) === "true";
  } catch {
    // Storage can be unavailable (a private window, blocked site data); the choice then lasts for this window only.
    return false;
  }
}

function writeHidden(hidden: boolean): void {
  try {
    window.localStorage.setItem(hiddenStorageKey, String(hidden));
  } catch {
    // The choice still holds for this window; only its memory across restarts is lost.
  }
}

/** The width of `element` while `active`, or `null` until it was measured. */
function usePanelWidth(element: RefObject<HTMLElement | null>, active: boolean): number | null {
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const target = element.current;
    if (!active || target === null) return;
    const observer = new ResizeObserver(() => {
      setWidth(target.clientWidth);
    });
    observer.observe(target);
    return () => {
      observer.disconnect();
    };
  }, [element, active]);
  return active ? width : null;
}

/** How the discussion list is shown beside the expanded browser's thread. */
export interface DiscussionListColumn {
  /** `column` beside the thread at the end of the panel; `floating` over the thread in a narrow panel. */
  form: "column" | "floating";
  shown: boolean;
  /** Shows or hides the list: the remembered choice for the column, this opening alone for the floating list. */
  toggle: () => void;
  /** The person chose a discussion: a floating list closes, the column stays as it is. */
  chosen: () => void;
  /** Closes a floating list (Escape); returns whether it was open. */
  dismiss: () => boolean;
}

/**
 * Where the discussion list is while the expanded browser has a thread open (`active`). Wide enough, the
 * list is a column at the end of the panel that the person can hide; the choice is remembered on this
 * device. In a narrow panel the list is closed until asked for and then floats over the thread, which
 * leaves the remembered choice alone.
 */
export function useDiscussionListColumn(
  panel: RefObject<HTMLElement | null>,
  active: boolean,
): DiscussionListColumn {
  const [hidden, setHidden] = useState(readHidden);
  const [floatingOpen, setFloatingOpen] = useState(false);
  const width = usePanelWidth(panel, active);
  const form = width !== null && width < narrowPanelWidth ? "floating" : "column";
  // A floating list belongs to a narrow panel with a thread open.
  if (floatingOpen && (form === "column" || !active)) setFloatingOpen(false);

  const toggle = useCallback(() => {
    if (form === "floating") {
      setFloatingOpen((open) => !open);
      return;
    }
    setHidden(!hidden);
    writeHidden(!hidden);
  }, [form, hidden]);
  const dismiss = useCallback(() => {
    if (form !== "floating" || !floatingOpen) return false;
    setFloatingOpen(false);
    return true;
  }, [form, floatingOpen]);
  const chosen = useCallback(() => {
    setFloatingOpen(false);
  }, []);
  return { form, shown: form === "floating" ? floatingOpen : !hidden, toggle, chosen, dismiss };
}

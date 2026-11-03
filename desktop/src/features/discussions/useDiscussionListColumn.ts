import { type RefObject, useCallback, useLayoutEffect, useRef, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { layoutPreferencesOf, updateLayoutPreferences } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";

/**
 * The panel width under which the expanded browser cannot keep its list column beside a readable thread
 * (the list column's widest size plus the thread's reading column at its minimum); the list then floats
 * over the thread instead.
 */
export const narrowPanelWidth = 880;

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

 * list is a column at the end of the panel that the person can hide; the choice is one of the window
 * layout preferences the core keeps (`discussion_list_hidden`), shown until they are read and followed
 * from any window. In a narrow panel the list is closed until asked for and then floats over the
 * thread, which leaves the saved choice alone. A read or save that fails goes to `onFailure`, and the
 * choice shown stays.
 */
export function useDiscussionListColumn(
  panel: RefObject<HTMLElement | null>,
  active: boolean,
  onFailure: (message: string) => void,
): DiscussionListColumn {
  const [hidden, setHidden] = useState(false);
  // A choice being saved, which a read that finishes before the save does not replace.
  const saving = useRef<boolean | null>(null);
  usePresentationPreferences(
    (preferences) => {
      if (saving.current === null) setHidden(layoutPreferencesOf(preferences).discussion_list_hidden);
    },
    (description) => {
      onFailure(`The discussion list choice could not be read, so the list is shown: ${description}`);
    },
  );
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
    const next = !hidden;
    setHidden(next);
    if (!hasHost()) return;
    saving.current = next;
    updateLayoutPreferences({ discussion_list_hidden: next }).then(
      () => {
        if (saving.current === next) saving.current = null;
      },
      (error: unknown) => {
        if (saving.current === next) saving.current = null;
        onFailure(`The discussion list choice could not be saved: ${describeFailure(error)}`);
      },
    );
  }, [form, hidden, onFailure]);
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

import { useEffect, useRef } from "react";

/**
 * Keeps keyboard focus through work that disables the focused control. While `busy` the control
 * (a field, the action button) is disabled and the browser drops focus to the page; when the work
 * ends and the control is enabled again, focus returns to it, unless the user moved it elsewhere
 * meanwhile. Controls that can stay focusable while busy (`readOnly`, `aria-disabled`) do not need
 * it.
 */
export function useFocusAfterBusy(busy: boolean): void {
  const focused = useRef<HTMLElement | null>(null);
  const wasBusy = useRef(false);

  useEffect(() => {
    const remember = (event: FocusEvent): void => {
      if (event.target instanceof HTMLElement && event.target !== document.body) {
        focused.current = event.target;
      }
    };
    document.addEventListener("focusin", remember);
    return () => {
      document.removeEventListener("focusin", remember);
    };
  }, []);

  useEffect(() => {
    if (busy) {
      wasBusy.current = true;
      return;
    }
    if (!wasBusy.current) return;
    wasBusy.current = false;
    const target = focused.current;
    const active = document.activeElement;
    const lost = active === null || active === document.body || active.matches(":disabled");
    if (lost && target !== null && target.isConnected && !target.matches(":disabled")) {
      target.focus({ preventScroll: true });
    }
  }, [busy]);
}

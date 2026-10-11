import { useCallback, useEffect, useRef, useState } from "react";

/**
 * For a transient control that takes focus when it opens (a find bar, an inline editor): remembers
 * what had focus when the control mounted and gives it back when the control is closed on purpose.
 * Without it, closing unmounts the focused control and focus falls to the page. Call the returned
 * function when the user closes the control (Escape, Close, Cancel); an unmount for any other
 * reason, such as navigating away, leaves focus alone. Nothing is restored when focus was on the
 * page itself or the remembered element is gone.
 */
export function useReturnFocusOnClose(): () => void {
  const [previous] = useState<HTMLElement | null>(() =>
    document.activeElement instanceof HTMLElement && document.activeElement !== document.body
      ? document.activeElement
      : null,
  );
  const closing = useRef(false);

  useEffect(
    () => () => {
      if (closing.current && previous?.isConnected === true) {
        previous.focus({ preventScroll: true });
      }
    },
    [previous],
  );

  return useCallback(() => {
    closing.current = true;
  }, []);
}

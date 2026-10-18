import { type ReactNode, type RefObject, useRef } from "react";

import { useTooltip } from "../../components";

/** What {@link useRefusal} gives a button that can be unavailable for a readable reason. */
export interface RefusalWiring {
  /** Goes on the button, so its tooltip anchors there. */
  ref: RefObject<HTMLButtonElement | null>;
  /** Goes on the button as `aria-describedby`; `undefined` while it works. */
  describedBy: string | undefined;
  /** The tooltip, rendered beside the button. */
  bubble: ReactNode;
}

/**
 * The tooltip that says why a button is unavailable (`refusal`, `null` while it works). The button
 * is drawn disabled with `aria-disabled` rather than `disabled`, so it stays focusable and the
 * tooltip stays reachable by pointer and keyboard; the caller decides what the click does.
 */
export function useRefusal(refusal: string | null): RefusalWiring {
  const ref = useRef<HTMLButtonElement>(null);
  const { describedBy, bubble } = useTooltip(ref, refusal === null ? undefined : { label: refusal });
  return { ref, describedBy, bubble };
}

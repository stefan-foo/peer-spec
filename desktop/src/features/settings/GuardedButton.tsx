import type { ReactElement } from "react";

import { Button, type ButtonProps } from "../../components";
import { useRefusal } from "./useRefusal";

/** Props of {@link GuardedButton}. */
export type GuardedButtonProps = ButtonProps & {
  /** Why the action is unavailable, shown as its tooltip; `null` while it works. */
  refusal: string | null;
};

/**
 * A button that can be unavailable for a reason the person can read: drawn disabled and still
 * focusable (`aria-disabled`), so its tooltip stays reachable by pointer and keyboard (the
 * disabled control with a tooltip that Settings uses instead of hint text). A button that is
 * disabled only because it is busy takes `disabled` as usual.
 */
export function GuardedButton({ refusal, onClick, ...rest }: GuardedButtonProps): ReactElement {
  const { ref, describedBy, bubble } = useRefusal(refusal);
  return (
    <>
      <Button
        ref={ref}
        aria-disabled={refusal === null ? undefined : true}
        aria-describedby={describedBy}
        onClick={(event) => {
          if (refusal === null) onClick?.(event);
        }}
        {...rest}
      />
      {bubble}
    </>
  );
}

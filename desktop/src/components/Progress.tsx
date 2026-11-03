import type { ReactElement } from "react";

import { LoadingBar } from "./LoadingBar";
import "./Loading.css";

/**
 * Progress of work with a total (a download, a Git operation): a determinate bar named `label`. Without a
 * known total it is the indeterminate `LoadingBar`, so the wait still reads as a bar. `className` sizes it
 * where it sits.
 */
export function Progress({
  label,
  value,
  total,
  className,
}: {
  label: string;
  /** The work done so far, in the unit of `total`. */
  value: number | null;
  /** The whole work, or `null` while it is not known. */
  total: number | null;
  className?: string;
}): ReactElement {
  if (total === null || value === null) {
    return (
      <span className={className} role="progressbar" aria-label={label}>
        <LoadingBar placement="inline" />
      </span>
    );
  }
  return (
    <progress
      className={className === undefined ? "ps-progress" : `ps-progress ${className}`}
      aria-label={label}
      max={total}
      value={value}
    />
  );
}

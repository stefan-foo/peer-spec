import type { ReactElement } from "react";

import "./Separator.css";

/** Props of {@link Separator}. */
export interface SeparatorProps {
  /** `horizontal` is a line between stacked content, `vertical` between items in a row. */
  orientation?: "horizontal" | "vertical";
}

/** A 1 px hairline in the separator color. */
export function Separator({ orientation = "horizontal" }: SeparatorProps): ReactElement {
  if (orientation === "horizontal") return <hr className="ps-separator" data-orientation="horizontal" />;
  return (
    <div className="ps-separator" data-orientation="vertical" role="separator" aria-orientation="vertical" />
  );
}

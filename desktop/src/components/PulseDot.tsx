import type { ReactElement } from "react";

import "./Loading.css";

/**
 * A small dot with a gentle opacity pulse, for work in a place with no room for text. It is decorative:
 * the place names the state in its tooltip or label. `--pulse-dot-color` sets its colour (secondary text
 * by default). A mark that is already an element of its own takes the `ps-pulse-dot` class instead.
 */
export function PulseDot(): ReactElement {
  return <span className="ps-pulse-dot" aria-hidden="true" />;
}

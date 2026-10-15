import type { ReactElement } from "react";

import { Tooltip } from "../../components";
import { joinDotLabel } from "./joinRequestModel";

import "./collaboration.css";

/** The dot on a specification's sidebar row while people ask to join it (SPEC-018 REQ-111.5). */
export function JoinRequestDot({ count }: { count: number }): ReactElement {
  return (
    <Tooltip<HTMLSpanElement> label={joinDotLabel(count)}>
      {({ ref, describedBy }) => (
        <span ref={ref} className="join-request-dot" aria-describedby={describedBy}>
          <span className="join-request-dot-glyph" aria-hidden="true" />
        </span>
      )}
    </Tooltip>
  );
}

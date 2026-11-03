import { PulseDot, Tooltip } from "../../components";
import type { SpecificationMarks } from "../../generated/bindings";
import { markDescription } from "./specificationMarks";

import "./projects.css";

/**
 * The one trailing state mark of a specification: an amber dot when something needs the person,
 * a blue dot when changes await review, a pulsing dot while the agent works. The core ranks them; the
 * counts and wording are the tooltip. Shared by the navigator, the specification switcher and the
 * project page so every list marks a specification the same way.
 */
export function SpecificationMarkView({ marks }: { marks: SpecificationMarks }) {
  return (
    <Tooltip<HTMLSpanElement> label={markDescription(marks)}>
      {({ ref, describedBy }) => (
        <span ref={ref} className="tree-mark" data-mark={marks.mark} aria-describedby={describedBy}>
          {marks.mark === "AgentWorking" ? (
            <PulseDot />
          ) : (
            <span className="tree-mark-glyph" aria-hidden="true" />
          )}
        </span>
      )}
    </Tooltip>
  );
}

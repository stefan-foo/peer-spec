import type { ViewerContextLabel } from "../../generated/bindings";

import "./viewerContext.css";

/** Readable labels of retained viewer context; source and private instructions never enter the composer text. */
export function ViewerContextChips({ contexts }: { contexts: readonly ViewerContextLabel[] }) {
  if (contexts.length === 0) return null;
  return (
    <span className="viewer-contexts" aria-label="Request context">
      {contexts.map((context, index) => (
        <span
          className="viewer-context-chip"
          key={`${String(index)}:${context.relative_path}`}
          title={context.relative_path}
        >
          {context.label}
        </span>
      ))}
    </span>
  );
}

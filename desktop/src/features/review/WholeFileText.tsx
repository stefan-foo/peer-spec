import type { ReactElement } from "react";

const textLabels = {
  Added: "New text of",
  Deleted: "Removed text of",
  Renamed: "Unchanged text of",
} as const;

/**
 * The whole text of an added, deleted or renamed file, read-only and selectable: the change card's
 * expanded file and the review's whole-file block. `className` adds the caller's layout.
 */
export function WholeFileText({
  change,
  path,
  source,
  className,
  fontSize,
}: {
  change: keyof typeof textLabels;
  path: string;
  source: string;
  className?: string;
  fontSize?: number | undefined;
}): ReactElement {
  return (
    <pre
      className={
        className === undefined
          ? "proposal-source proposal-whole-file"
          : `proposal-source proposal-whole-file ${className}`
      }
      data-change={change}
      tabIndex={0}
      aria-label={`${textLabels[change]} ${path}`}
      style={fontSize === undefined ? undefined : { fontSize }}
    >
      {source}
    </pre>
  );
}

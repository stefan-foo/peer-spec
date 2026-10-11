import type { ReactElement } from "react";

/** Which view the icon stands for: the rendered document or its Markdown source. */
export type ReaderModeIconKind = "rendered" | "source";

/**
 * The two icons of the title bar's presentation toggle, drawn inline as line icons in the current
 * text color on a 16-unit grid (2 px smaller than the toolbar's 16 px glyph box, like the
 * neighbouring glyphs' optical size): the rendered view is a window with a header bar, a block at
 * the lower left and text lines at the right (VS Code's "Open Preview"); the source view is a file
 * with a folded corner and angle brackets (a code file). They are decorative: the button around
 * them carries the accessible name.
 */
export function ReaderModeIcon({ kind }: { kind: ReaderModeIconKind }): ReactElement {
  return (
    <svg
      className="ps-icon"
      width={16}
      height={16}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.25}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {kind === "rendered" ? (
        <>
          <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
          <path d="M2 5.75h12" />
          <rect x="3.75" y="7.75" width="3.5" height="3.75" rx="0.5" />
          <path d="M9 8.25h3M9 10.75h3" />
        </>
      ) : (
        <>
          <path d="M3.5 1.75h6l3 3v9.5h-9z" />
          <path d="M9.5 1.75v3h3" />
          <path d="M6.5 8 5.25 9.5 6.5 11M9.5 8l1.25 1.5L9.5 11" />
        </>
      )}
    </svg>
  );
}

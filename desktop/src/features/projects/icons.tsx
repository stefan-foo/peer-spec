/**
 * Glyphs of the projects sidebar (the native app's SF Symbols: magnifyingglass, ellipsis, plus,
 * folder, doc.text, doc.badge.ellipsis, info.circle, archivebox), as inline SVG in the style of
 * `src/components/icons.tsx`. Decorative: the controls and rows carry the accessible names.
 */
import type { ReactElement } from "react";

function Glyph({
  children,
  size = 16,
}: {
  children: ReactElement | ReactElement[];
  size?: number;
}): ReactElement {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

export function SearchIcon(): ReactElement {
  return (
    <Glyph>
      <circle cx="7" cy="7" r="4.25" />
      <path d="m10.25 10.25 3.25 3.25" />
    </Glyph>
  );
}

export function EllipsisIcon(): ReactElement {
  return (
    <Glyph>
      <circle cx="3.5" cy="8" r="0.6" fill="currentColor" />
      <circle cx="8" cy="8" r="0.6" fill="currentColor" />
      <circle cx="12.5" cy="8" r="0.6" fill="currentColor" />
    </Glyph>
  );
}

export function PlusIcon(): ReactElement {
  return (
    <Glyph>
      <path d="M8 3v10M3 8h10" />
    </Glyph>
  );
}

export function FolderIcon(): ReactElement {
  return (
    <Glyph>
      <path d="M2 4.5c0-.6.4-1 1-1h3l1.5 1.5H13c.6 0 1 .4 1 1v6c0 .6-.4 1-1 1H3c-.6 0-1-.4-1-1z" />
    </Glyph>
  );
}

export function DocumentIcon(): ReactElement {
  return (
    <Glyph>
      <path d="M4 2h5l3 3v9H4z" />
      <path d="M9 2v3h3M6 8h4M6 10.5h4" />
    </Glyph>
  );
}

export function UnavailableDocumentIcon(): ReactElement {
  return (
    <Glyph>
      <path d="M4 2h5l3 3v4M4 2v12h4" />
      <circle cx="10" cy="12.5" r="0.5" fill="currentColor" />
      <circle cx="12" cy="12.5" r="0.5" fill="currentColor" />
      <circle cx="14" cy="12.5" r="0.5" fill="currentColor" />
    </Glyph>
  );
}

export function InfoIcon(): ReactElement {
  return (
    <Glyph>
      <circle cx="8" cy="8" r="5.75" />
      <path d="M8 7.25V11M8 5v.25" />
    </Glyph>
  );
}

export function ArchiveIcon(): ReactElement {
  return (
    <Glyph>
      <path d="M2.5 3.5h11v2.5h-11zM3.5 6v6.5h9V6M6.5 8.5h3" />
    </Glyph>
  );
}

export function DisclosureIcon({ expanded }: { expanded: boolean }): ReactElement {
  return (
    <Glyph size={12}>
      <path d={expanded ? "m4.5 6.5 3.5 3.5 3.5-3.5" : "m6.5 4.5 3.5 3.5-3.5 3.5"} />
    </Glyph>
  );
}

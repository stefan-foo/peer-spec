/**
 * The few glyphs the base controls draw themselves, as inline SVG that follows the text color.
 * They are decorative: the controls carry the accessible names, so every icon is hidden from
 * assistive technology.
 */
import type { ReactElement } from "react";

interface IconProps {
  size?: number;
}

function Glyph({
  size = 16,
  children,
}: IconProps & { children: ReactElement | ReactElement[] }): ReactElement {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

/** Up and down chevrons of a pop-up button. */
export function ChevronsUpDownIcon(props: IconProps): ReactElement {
  return (
    <Glyph {...props}>
      <path d="M5 6.5 8 3.5l3 3" />
      <path d="M5 9.5l3 3 3-3" />
    </Glyph>
  );
}

/** Down chevron of a menu. */
export function ChevronDownIcon(props: IconProps): ReactElement {
  return (
    <Glyph {...props}>
      <path d="M4 6.5l4 4 4-4" />
    </Glyph>
  );
}

/** Dismiss mark. */
export function XmarkIcon(props: IconProps): ReactElement {
  return (
    <Glyph {...props}>
      <path d="M4 4l8 8M12 4l-8 8" />
    </Glyph>
  );
}

/** Outlined information mark of the info button. */
export function InfoCircleIcon(props: IconProps): ReactElement {
  return (
    <Glyph {...props}>
      <circle cx="8" cy="8" r="6.25" />
      <path d="M8 7.25v3.5" />
      <circle cx="8" cy="5" r="0.4" fill="currentColor" />
    </Glyph>
  );
}

/** Filled severity marks of the inline notice. */
export function NoticeIcon({
  severity,
  size = 16,
}: IconProps & { severity: "error" | "warning" | "information" }): ReactElement {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
      fill="currentColor"
    >
      {severity === "warning" ? (
        <path d="M8 1.6c.4 0 .8.2 1 .6l5.6 9.8c.5.8-.1 1.9-1 1.9H2.4c-.9 0-1.5-1-1-1.9L7 2.2c.2-.4.6-.6 1-.6Z" />
      ) : (
        <circle cx="8" cy="8" r="7" />
      )}
      {severity === "information" ? (
        <path
          d="M8 7v4M8 4.6v.1"
          stroke="var(--color-notice-mark, #fff)"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
      ) : (
        <path
          d="M8 4.6v4M8 11v.1"
          stroke="var(--color-notice-mark, #fff)"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
      )}
    </svg>
  );
}

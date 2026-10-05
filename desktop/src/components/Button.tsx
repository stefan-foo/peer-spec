import type { ComponentProps, ReactElement, ReactNode } from "react";

import "./Button.css";

/**
 * Bordered is the default rounded button, prominent the accent-filled default action, borderless
 * a quiet button that shows a fill on hover, and toolbar the borderless title-bar item (a 28 px
 * hit area around a 16 px glyph; 24 px when small).
 */
export type ButtonVariant = "bordered" | "prominent" | "borderless" | "toolbar";

/** macOS control sizes: regular 22 px, small 19 px (dense headers, rows), mini 16 px. */
export type ControlSize = "regular" | "small" | "mini";

interface ButtonOwnProps {
  variant?: ButtonVariant;
  size?: ControlSize;
}

/** Props of {@link Button}: every native button attribute except `type` and `className`. */
export type ButtonProps = ButtonOwnProps & Omit<ComponentProps<"button">, "type" | "className">;

/**
 * A text button. Labels use sentence case. The button never submits a form on its own; it always
 * has `type="button"`.
 */
export function Button({
  variant = "bordered",
  size = "regular",
  children,
  ...rest
}: ButtonProps): ReactElement {
  return (
    <button type="button" className="ps-button" data-variant={variant} data-size={size} {...rest}>
      {children}
    </button>
  );
}

/** Props of {@link IconButton}. */
export type IconButtonProps = ButtonOwnProps &
  Omit<ComponentProps<"button">, "type" | "className" | "children" | "aria-label"> & {
    /** The accessible name, also the tooltip. Icon-only buttons need one. */
    label: string;
    /** The glyph, decorative. */
    icon: ReactNode;
    /** The keyboard shortcut as the platform spells it (`shortcutLabel`), added to the tooltip. */
    shortcut?: string;
  };

/** A square button that shows only an icon; `label` names it for assistive technology and hover. */
export function IconButton({
  label,
  icon,
  shortcut,
  variant = "bordered",
  size = "regular",
  ...rest
}: IconButtonProps): ReactElement {
  return (
    <button
      type="button"
      className="ps-button"
      data-variant={variant}
      data-size={size}
      data-icon-only="true"
      aria-label={label}
      title={shortcut === undefined ? label : `${label} (${shortcut})`}
      {...rest}
    >
      {icon}
    </button>
  );
}

import type { ComponentProps, ReactElement, ReactNode } from "react";

import "./Button.css";

/** Bordered is the default rounded button, prominent the accent-filled default action. */
export type ButtonVariant = "bordered" | "prominent" | "borderless";

/** Regular is the standard control height; small fits dense headers and queue rows. */
export type ControlSize = "regular" | "small";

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
  };

/** A square button that shows only an icon; `label` names it for assistive technology and hover. */
export function IconButton({
  label,
  icon,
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
      title={label}
      {...rest}
    >
      {icon}
    </button>
  );
}

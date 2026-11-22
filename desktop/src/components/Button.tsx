import { type ComponentProps, type ReactElement, type ReactNode, type Ref, useCallback, useRef } from "react";

import { useTooltip } from "./Tooltip";

import "./Button.css";

/**
 * Bordered is the default rounded button, prominent the accent-filled default action, borderless
 * a quiet button that shows a fill on hover, and toolbar the borderless title-bar item (a 28 px
 * hit area around a 16 px glyph; 24 px when small). Destructive is the bordered button in the
 * semantic red, for the confirmation of an action that cannot be undone; it is never the default
 * focus of its dialog.
 */
export type ButtonVariant = "bordered" | "prominent" | "borderless" | "toolbar" | "destructive";

/** Shared control sizes: regular and small 24 px, mini 16 px; toolbar sizes have their own tokens. */
export type ControlSize = "regular" | "small" | "mini";

interface ButtonOwnProps {
  variant?: ButtonVariant;
  size?: ControlSize;
}

/** Props of {@link Button}: every native button attribute except `type` and `className`. */
export type ButtonProps = ButtonOwnProps & {
  /** Makes the button the default action of its form (see {@link Button}). */
  submit?: boolean;
} & Omit<ComponentProps<"button">, "type" | "className">;

/**
 * A text button. Labels use sentence case. A button has `type="button"` and never submits a form
 * on its own, except the default action of a dialog, which is marked `submit`: Return in any field
 * of the form then chooses it (the form's `onSubmit` does the work, so give that button no
 * `onClick`), and while it is disabled Return does nothing, as in the native sheets.
 */
export function Button({
  variant = "bordered",
  size = "regular",
  submit,
  children,
  ...rest
}: ButtonProps): ReactElement {
  return (
    <button
      type={submit === true ? "submit" : "button"}
      className="ps-button"
      data-variant={variant}
      data-size={size}
      {...rest}
    >
      {children}
    </button>
  );
}

/**
 * The styles of an icon button: quiet and borderless (the prototype's `.ib`), the borderless
 * title-bar item, or the accent-filled default action (Send). A border is for text buttons only.
 */
export type IconButtonVariant = Extract<ButtonVariant, "borderless" | "toolbar" | "prominent">;

/** Props of {@link IconButton}. */
export type IconButtonProps = Omit<ButtonOwnProps, "variant"> & {
  variant?: IconButtonVariant;
} & Omit<ComponentProps<"button">, "type" | "className" | "children" | "aria-label"> & {
    /** The accessible name and default tooltip. */
    label: string;
    /** An explanation for the tooltip when the action name alone needs more context. */
    tooltipLabel?: string;
    /** The glyph, decorative. */
    icon: ReactNode;
    /** The keyboard shortcut as the platform spells it (`shortcutLabel`), added to the tooltip. */
    shortcut?: string;
    /** Why the button is disabled: the tooltip says it instead of the label while `disabled`. */
    unavailable?: string | null;
  };

/**
 * A square button that shows only an icon; `label` names it for assistive technology and for its
 * tooltip (see {@link useTooltip}), which replaces the native `title` and adds the `shortcut`. It is
 * borderless by default: transparent at rest, a soft fill on hover, the accent while pressed.
 */
export function IconButton({
  label,
  icon,
  tooltipLabel,
  shortcut,
  unavailable,
  variant = "borderless",
  size = "regular",
  ref,
  "aria-describedby": ariaDescribedBy,
  ...rest
}: IconButtonProps): ReactElement {
  const ownRef = useRef<HTMLButtonElement | null>(null);
  const explained = rest.disabled === true && unavailable !== undefined && unavailable !== null;
  const { describedBy, bubble } = useTooltip(
    ownRef,
    explained ? { label: unavailable, shortcut: undefined } : { label: tooltipLabel ?? label, shortcut },
  );
  const attachRef = useCallback(
    (node: HTMLButtonElement | null): void => {
      ownRef.current = node;
      assignRef(ref, node);
    },
    [ref],
  );
  const description = [ariaDescribedBy, describedBy].filter((id) => id !== undefined).join(" ");
  return (
    <>
      <button
        ref={attachRef}
        type="button"
        className="ps-button"
        data-variant={variant}
        data-size={size}
        data-icon-only="true"
        aria-label={label}
        aria-describedby={description === "" ? undefined : description}
        {...rest}
      >
        {icon}
      </button>
      {bubble}
    </>
  );
}

function assignRef(ref: Ref<HTMLButtonElement> | undefined, node: HTMLButtonElement | null): void {
  if (typeof ref === "function") {
    ref(node);
  } else if (ref !== undefined && ref !== null) {
    ref.current = node;
  }
}

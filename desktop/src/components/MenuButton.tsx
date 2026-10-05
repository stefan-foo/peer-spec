import { type KeyboardEvent, type ReactNode, Fragment, useEffect, useId, useRef } from "react";

import { useAnchoredOverlay } from "./anchoredOverlay";
import { type ButtonVariant, type ControlSize, IconButton } from "./Button";
import { Icon } from "./icons/Icon";

import "./MenuButton.css";

const menuGap = 4;

/** One entry of a {@link MenuButton}. */
export interface MenuAction {
  /** Sentence-case label; a trailing ellipsis when the action asks for more input. */
  label: string;
  onSelect: () => void;
  disabled?: boolean;
  /** Shown as checked (a selected sort order or appearance). */
  checked?: boolean;
  /** Draws a separator above this entry. */
  separated?: boolean;
  /** A heading shown above the first entry of a group, for example "Sort projects". */
  group?: string;
  /** The shortcut as the platform spells it, shown at the end of the entry. */
  shortcut?: string | undefined;
}

/** Props of {@link MenuButton}. */
export interface MenuButtonProps {
  /** Accessible name of the button, also its tooltip, for example "Actions for Peer Spec". */
  label: string;
  /** The button's glyph. */
  icon: ReactNode;
  actions: readonly MenuAction[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The button stays out of the tab order when the menu belongs to a focusable row. */
  excludeFromTabOrder?: boolean;
  /** The button style: borderless in rows and headers (default), toolbar in the title bar. */
  variant?: Extract<ButtonVariant, "borderless" | "toolbar">;
  size?: ControlSize;
  disabled?: boolean;
  /** Which edge of the button the menu lines up with. */
  align?: "start" | "end";
}

/**
 * A compact pop-up menu in the native style: an icon button and a list of actions (menu button
 * pattern). Arrow keys, Home and End move between actions, Return or a click chooses, Escape or
 * Tab closes and returns focus to the button. Checked entries are radio items.
 */
export function MenuButton({
  label,
  icon,
  actions,
  open,
  onOpenChange,
  excludeFromTabOrder,
  variant = "borderless",
  size = "small",
  disabled,
  align = "end",
}: MenuButtonProps) {
  const menuId = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLUListElement>(null);
  useAnchoredOverlay(open, menuRef, buttonRef, align, menuGap);

  useEffect(() => {
    if (!open) {
      return;
    }
    menuRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    const closeOutside = (event: PointerEvent) => {
      const target = event.target as Node;
      if (!menuRef.current?.contains(target) && !buttonRef.current?.contains(target)) {
        onOpenChange(false);
      }
    };
    document.addEventListener("pointerdown", closeOutside);
    return () => {
      document.removeEventListener("pointerdown", closeOutside);
    };
  }, [open, onOpenChange]);

  const close = () => {
    onOpenChange(false);
    buttonRef.current?.focus();
  };

  const onMenuKeyDown = (event: KeyboardEvent) => {
    // The menu owns the keyboard while open; a row or tree around it must not act on these keys.
    event.stopPropagation();
    const items = [...(menuRef.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    const focusAt = (next: number) => items[(next + items.length) % items.length]?.focus();
    switch (event.key) {
      case "ArrowDown":
        focusAt(index + 1);
        break;
      case "ArrowUp":
        focusAt(index - 1);
        break;
      case "Home":
        focusAt(0);
        break;
      case "End":
        focusAt(items.length - 1);
        break;
      case "Escape":
      case "Tab":
        close();
        break;
      default:
        return;
    }
    event.preventDefault();
  };

  return (
    <span className="ps-menu-button">
      <IconButton
        ref={buttonRef}
        variant={variant}
        size={size}
        label={label}
        icon={icon}
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        tabIndex={excludeFromTabOrder === true ? -1 : undefined}
        onClick={(event) => {
          event.stopPropagation();
          onOpenChange(!open);
        }}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      />
      {open && (
        <ul
          ref={menuRef}
          id={menuId}
          className="ps-menu"
          role="menu"
          aria-label={label}
          onKeyDown={onMenuKeyDown}
        >
          {actions.map((action, index) => {
            const heading = action.group !== undefined && action.group !== actions[index - 1]?.group;
            // A separator goes above the group heading when there is one.
            const separatedClass = action.separated === true ? "ps-menu-separated" : "";
            return (
              <Fragment key={`${action.group ?? ""}:${action.label}`}>
                {heading && (
                  <li role="presentation" className={`ps-menu-heading ${separatedClass}`}>
                    {action.group}
                  </li>
                )}
                <li role="none" className={heading ? undefined : separatedClass || undefined}>
                  <button
                    type="button"
                    className="ps-menu-item"
                    role={action.checked === undefined ? "menuitem" : "menuitemradio"}
                    aria-checked={action.checked}
                    disabled={action.disabled}
                    tabIndex={-1}
                    onClick={(event) => {
                      event.stopPropagation();
                      close();
                      action.onSelect();
                    }}
                  >
                    <span className="ps-menu-check" aria-hidden="true">
                      {action.checked === true ? <Icon name="check" size={12} /> : null}
                    </span>
                    <span className="ps-menu-label">{action.label}</span>
                    {action.shortcut === undefined ? null : (
                      <span className="ps-menu-shortcut">{action.shortcut}</span>
                    )}
                  </button>
                </li>
              </Fragment>
            );
          })}
        </ul>
      )}
    </span>
  );
}

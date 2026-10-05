import { type KeyboardEvent, type ReactNode, Fragment, useEffect, useId, useRef } from "react";

import { IconButton } from "../../components";

/** One entry of an {@link ActionMenu}. */
export interface MenuAction {
  label: string;
  onSelect: () => void;
  disabled?: boolean;
  /** Shown as checked (a selected sort order). */
  checked?: boolean;
  /** Draws a separator above this entry. */
  separated?: boolean;
  /** A heading shown above the first entry of a group, for example "Sort projects". */
  group?: string;
}

interface ActionMenuProps {
  /** Accessible name of the button, for example "Actions for Peer Spec". */
  label: string;
  /** The button's glyph. */
  icon: ReactNode;
  actions: readonly MenuAction[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The button stays out of the tab order when the menu belongs to a focusable row. */
  excludeFromTabOrder?: boolean;
}

/**
 * A compact pop-up menu: a button and a list of actions (menu button pattern). Arrow keys move
 * between actions, Escape closes and returns focus to the button. Local to the projects feature
 * until the shared components (T2.6) provide one.
 */
export function ActionMenu({
  label,
  icon,
  actions,
  open,
  onOpenChange,
  excludeFromTabOrder,
}: ActionMenuProps) {
  const menuId = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLUListElement>(null);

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
    <span className="action-menu">
      <IconButton
        ref={buttonRef}
        variant="borderless"
        size="small"
        label={label}
        icon={icon}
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
          className="action-menu-list"
          role="menu"
          aria-label={label}
          onKeyDown={onMenuKeyDown}
        >
          {actions.map((action, index) => {
            const heading = action.group !== undefined && action.group !== actions[index - 1]?.group;
            // A separator goes above the group heading when there is one.
            const separatedClass = action.separated === true ? "action-menu-separated" : "";
            return (
              <Fragment key={`${action.group ?? ""}:${action.label}`}>
                {heading && (
                  <li role="presentation" className={`action-menu-heading ${separatedClass}`}>
                    {action.group}
                  </li>
                )}
                <li role="none" className={heading ? undefined : separatedClass || undefined}>
                  <button
                    type="button"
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
                    <span className="action-menu-check" aria-hidden="true">
                      {action.checked === true ? "✓" : ""}
                    </span>
                    {action.label}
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

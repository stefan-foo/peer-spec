import {
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { type OverlayAlign, useAnchoredOverlay, useDismissOnOutsidePress } from "./anchoredOverlay";
import { type ButtonVariant, type ControlSize, IconButton } from "./Button";
import { Icon, type IconName } from "./icons/Icon";

import "./MenuButton.css";

const menuGap = 4;

/** Padding of a menu panel (MenuButton.css): a submenu rises by it so its first entry lines up. */
const menuPadding = 6;

/** Distance from a parent entry to its submenu: the submenu overlaps the parent panel by 3 px. */
const submenuGap = menuPadding - 3;

/** How long the pointer rests on a submenu entry before it opens, or on another entry before it closes. */
const submenuHoverDelayMilliseconds = 250;

interface MenuEntry {
  /** Sentence-case label; a trailing ellipsis when the action asks for more input. */
  label: string;
  /** A decorative leading icon; the label remains the accessible name. */
  icon?: IconName;
  /** Identifies the entry when another entry of the menu can share its label; defaults to the label. */
  id?: string;
  disabled?: boolean;
  /** Draws a separator above this entry. */
  separated?: boolean;
  /** A quiet second line under the label. */
  description?: string;
  /** The entry's tooltip: why a disabled entry is unavailable, or a caution about an enabled one. */
  title?: string | undefined;
}

/** An entry that does something when chosen. */
export interface MenuItemAction extends MenuEntry {
  onSelect: () => void;
  /** Shown as checked (the current choice of an order or appearance): a radio item. */
  checked?: boolean;
  /** Checked entries are radio choices by default; independent toggles use checkbox semantics. */
  checkKind?: "radio" | "checkbox";
  /** The shortcut as the platform spells it, shown at the end of the entry. */
  shortcut?: string | undefined;
  /** A secondary value shown before the shortcut, for example the current zoom of a "Zoom" row. */
  detail?: string | undefined;
  /** A small status glyph shown after the detail (for example a specification's state mark). */
  trailing?: ReactNode;
  /** The menu stays open after the entry is chosen (a step that is repeated, like Zoom in). */
  keepOpen?: boolean;
  destructive?: boolean;
}

/** A non-interactive section title, excluded from keyboard navigation. */
export interface MenuHeader extends MenuEntry {
  kind: "header";
}

/** An inline control, such as reasoning segments, inside the shared menu. */
export interface MenuControl extends MenuEntry {
  kind: "control";
  content: ReactNode;
}

/** An entry that opens a submenu beside it, for example "Sort projects" with its orders. */
export interface MenuSubmenu extends MenuEntry {
  submenu: readonly MenuItemAction[];
}

/**
 * Entries under a small heading, such as the models of one provider. The heading is not an entry
 * (the arrow keys skip it); assistive technology reads the items as a group named by `label`.
 */
export interface MenuGroup extends MenuEntry {
  kind: "group";
  items: readonly MenuItemAction[];
}

/** One entry of a {@link MenuButton}. */
export type MenuAction = MenuItemAction | MenuSubmenu | MenuHeader | MenuControl | MenuGroup;

function isContent(action: MenuAction): action is MenuHeader | MenuControl {
  return "kind" in action && action.kind !== "group";
}

function isGroup(action: MenuAction): action is MenuGroup {
  return "kind" in action && action.kind === "group";
}

function isSubmenu(action: MenuAction): action is MenuSubmenu {
  return "submenu" in action;
}

/** What identifies an entry among its siblings: its `id`, else its label. */
function entryId(action: MenuAction): string {
  return action.id ?? action.label;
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
  /**
   * The button style: borderless in rows and headers (default), toolbar in the title bar, prominent
   * as the menu half of a split default action.
   */
  variant?: Extract<ButtonVariant, "borderless" | "toolbar" | "prominent">;
  size?: ControlSize;
  disabled?: boolean;
  /** Which edge of the button the menu lines up with. */
  align?: "start" | "end";
}

/**
 * A compact pop-up menu in the native style: an icon button and a list of actions (menu button
 * pattern). Arrow keys, Home and End move between entries, Return or a click chooses, Escape or
 * Tab closes and returns focus to the button. Checked entries are radio items. An entry with a
 * submenu shows a chevron; it opens beside the entry after the pointer rests on it, on a click, and
 * with Right arrow or Return, and Left arrow or Escape closes it again to its entry.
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
  const buttonRef = useRef<HTMLButtonElement>(null);
  const dismiss = useCallback(() => {
    onOpenChange(false);
  }, [onOpenChange]);

  const closeAll = () => {
    onOpenChange(false);
    buttonRef.current?.focus();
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
        tabIndex={excludeFromTabOrder === true ? -1 : undefined}
        onClick={(event) => {
          event.stopPropagation();
          onOpenChange(!open);
        }}
        onKeyDown={(event) => {
          // Row activation stays local; application shortcuts and Escape reach the enclosing view.
          if (event.ctrlKey || event.metaKey || event.key === "Escape") return;
          event.stopPropagation();
          if (event.key === "ArrowDown") {
            event.preventDefault();
            onOpenChange(true);
          }
        }}
      />
      {open && (
        <MenuPopup
          label={label}
          actions={actions}
          anchor={buttonRef}
          align={align}
          onDismiss={dismiss}
          onCloseAll={closeAll}
        />
      )}
    </span>
  );
}

/**
 * A filter field at the top of a long menu. The owner narrows `actions` by `query`; typing anywhere
 * in the menu goes into the field.
 */
export interface MenuFilter {
  /** Accessible name of the field, for example "Filter documents"; also its placeholder unless one is given. */
  label: string;
  /** Placeholder text when it differs from the accessible name, for example "Switch specification…". */
  placeholder?: string;
  query: string;
  onQueryChange: (query: string) => void;
  /** The shortcut that opens the menu, shown as a key cap at the end of the field. */
  shortcut?: string;
}

/** Props of {@link MenuPopup}. */
export interface MenuPopupProps {
  /** Accessible name of the menu. */
  label: string;
  actions: readonly MenuAction[];
  /** A filter field above the entries; the menu then opens on its checked entry so it is in view. */
  filter?: MenuFilter;
  /** The control the menu opens under; a press on it is not outside the menu. */
  anchor: RefObject<HTMLElement | null>;
  /** Which edge of the anchor the menu lines up with. */
  align?: "start" | "end";
  /** A press landed outside the menu and its anchor. */
  onDismiss: () => void;
  /** An entry was chosen or Escape or Tab was pressed; the owner closes the menu and returns focus to its control. */
  onCloseAll: () => void;
}

/**
 * An open menu under an anchor that is not an icon button, for controls that draw their own
 * trigger (the document switcher). It owns the keyboard and the outside-press dismissal exactly as
 * {@link MenuButton}'s menu does; mount it only while the menu is open.
 */
export function MenuPopup({
  label,
  actions,
  filter,
  anchor,
  align = "end",
  onDismiss,
  onCloseAll,
}: MenuPopupProps) {
  // Holds every panel, so a press inside a submenu is not outside the menu.
  const popupRef = useRef<HTMLSpanElement>(null);
  useDismissOnOutsidePress(true, popupRef, anchor, onDismiss);
  return (
    <span ref={popupRef} className="ps-menu-popup">
      <MenuPanel
        label={label}
        actions={actions}
        filter={filter}
        anchor={anchor}
        below={align}
        focusFirst
        onCloseAll={onCloseAll}
      />
    </span>
  );
}

interface MenuPanelProps {
  label: string;
  actions: readonly MenuAction[];
  /** The filter field of the menu itself; a submenu has none. */
  filter?: MenuFilter | undefined;
  /** The element the panel opens next to: the menu button, or the entry of the parent panel. */
  anchor: RefObject<HTMLElement | null>;
  /** Opens the panel under its anchor, lined up with this edge; absent for a submenu, which opens beside it. */
  below?: OverlayAlign;
  /** Moves focus into the panel when it opens (always for the menu, for a submenu only from the keyboard). */
  focusFirst: boolean;
  /** Closes the whole menu and returns focus to its button. */
  onCloseAll: () => void;
  /** Closes this submenu back to its entry; absent for the menu itself. */
  onBack?: () => void;
  /** The pointer entered this panel, so its parent must not close it. */
  onPointerEnterPanel?: () => void;
  id?: string;
}

/** One list of entries, a menu or a submenu, with the submenu that is open from it. */
function MenuPanel({
  label,
  actions,
  filter,
  anchor,
  below,
  focusFirst,
  onCloseAll,
  onBack,
  onPointerEnterPanel,
  id,
}: MenuPanelProps) {
  const submenuId = useId();
  const menuRef = useRef<HTMLUListElement>(null);
  const entryRefs = useRef(new Map<string, HTMLButtonElement>());
  const filterRef = useRef<HTMLInputElement>(null);
  // The entry the open submenu is anchored to.
  const submenuAnchor = useRef<HTMLButtonElement | null>(null);
  const hoverTimer = useRef<number | undefined>(undefined);
  const [openSubmenu, setOpenSubmenu] = useState<{ id: string; focusFirst: boolean } | null>(null);
  // The enabled entry of this panel under the pointer. The entry whose submenu is open stays
  // highlighted only while the pointer is not on another entry, so one entry is highlighted at a time.
  const [pointerEntry, setPointerEntry] = useState<string | null>(null);

  useAnchoredOverlay(
    true,
    menuRef,
    anchor,
    below ?? "start",
    below === undefined ? submenuGap : menuGap,
    below === undefined ? "beside" : "below",
    menuPadding,
  );

  const cancelHover = useCallback(() => {
    window.clearTimeout(hoverTimer.current);
    hoverTimer.current = undefined;
  }, []);
  useEffect(() => cancelHover, [cancelHover]);

  useEffect(() => {
    if (!focusFirst) {
      return;
    }
    const menu = menuRef.current;
    // A long, filterable menu opens on its current choice, which also scrolls it into view.
    const first =
      (filter === undefined
        ? null
        : menu?.querySelector<HTMLButtonElement>('.ps-menu-item[aria-checked="true"]')) ??
      menu?.querySelector<HTMLElement>(
        '.ps-menu-item:not(:disabled), .ps-menu-control [tabindex="0"]:not(:disabled)',
      ) ??
      filterRef.current ??
      menu;
    first?.focus();
    // Only when the menu opens, not when the filtered entries change under the typing.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusFirst]);

  // A submenu closed by the pointer takes the focus with it; keep the focus in the menu.
  useLayoutEffect(() => {
    if (
      openSubmenu === null &&
      (document.activeElement === null || document.activeElement === document.body)
    ) {
      submenuAnchor.current?.focus();
    }
  }, [openSubmenu]);

  const openSubmenuOf = (entry: MenuSubmenu, fromKeyboard: boolean) => {
    cancelHover();
    submenuAnchor.current = entryRefs.current.get(entryId(entry)) ?? null;
    setOpenSubmenu({ id: entryId(entry), focusFirst: fromKeyboard });
  };

  const closeSubmenu = (focusEntry: boolean) => {
    cancelHover();
    setOpenSubmenu(null);
    if (focusEntry) {
      submenuAnchor.current?.focus();
    }
  };

  /** After the hover delay, opens `entry`'s submenu, or closes the open one when `entry` has none. */
  const hoverEntry = (entry: MenuAction) => {
    cancelHover();
    if (entry.disabled === true) {
      return;
    }
    if (isSubmenu(entry)) {
      if (openSubmenu?.id !== entryId(entry)) {
        hoverTimer.current = window.setTimeout(() => {
          openSubmenuOf(entry, false);
        }, submenuHoverDelayMilliseconds);
      }
    } else if (openSubmenu !== null) {
      hoverTimer.current = window.setTimeout(() => {
        closeSubmenu(false);
      }, submenuHoverDelayMilliseconds);
    }
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // The menu owns the keyboard while open; a row or tree around it must not act on these keys.
    event.stopPropagation();
    // The entries, and the tab stop of each inline control (reasoning segments) in their order.
    const items = [
      ...(menuRef.current?.querySelectorAll<HTMLButtonElement>(
        '.ps-menu-item:not(:disabled), .ps-menu-control [tabindex="0"]:not(:disabled)',
      ) ?? []),
    ];
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    const focusAt = (next: number) => items[(next + items.length) % items.length]?.focus();
    const inFilter = filter !== undefined && event.target === filterRef.current;
    switch (event.key) {
      case "ArrowDown":
        focusAt(index + 1);
        break;
      case "ArrowUp":
        if (inFilter) {
          focusAt(items.length - 1);
        } else if (filter !== undefined && index === 0) {
          filterRef.current?.focus();
        } else {
          focusAt(index - 1);
        }
        break;
      case "Home":
      case "End":
        if (inFilter) {
          // The caret keys of the field.
          return;
        }
        focusAt(event.key === "Home" ? 0 : items.length - 1);
        break;
      case "Enter":
        if (!inFilter && !items[index]?.matches(".ps-menu-item")) {
          return;
        }
        // Return activates the focused row, or the first match while typing in the filter.
        (inFilter ? items[0] : items[index])?.click();
        break;
      case "ArrowRight": {
        const entry = actions.find((action) => entryRefs.current.get(entryId(action)) === items[index]);
        if (entry === undefined || !isSubmenu(entry)) {
          return;
        }
        openSubmenuOf(entry, true);
        break;
      }
      case "ArrowLeft":
        if (onBack === undefined) {
          return;
        }
        onBack();
        break;
      case "Escape":
        if (onBack === undefined) {
          onCloseAll();
        } else {
          onBack();
        }
        break;
      case "Tab":
        onCloseAll();
        break;
      default:
        // Typing anywhere in a filterable menu goes into its field.
        if (
          filter !== undefined &&
          !inFilter &&
          event.key.length === 1 &&
          event.key !== " " &&
          !event.ctrlKey &&
          !event.metaKey &&
          !event.altKey
        ) {
          filter.onQueryChange(filter.query + event.key);
          filterRef.current?.focus();
          break;
        }
        return;
    }
    event.preventDefault();
  };

  /** One entry as a list item. `position` keeps the description ids of a group's entries apart. */
  const renderItem = (action: MenuItemAction | MenuSubmenu, position: string) => {
    const submenu = isSubmenu(action);
    return (
      <li
        key={entryId(action)}
        role="none"
        className={action.separated === true ? "ps-menu-separated" : undefined}
      >
        <button
          ref={(element) => {
            if (element === null) {
              entryRefs.current.delete(entryId(action));
            } else {
              entryRefs.current.set(entryId(action), element);
            }
          }}
          type="button"
          className="ps-menu-item"
          data-destructive={(!submenu && action.destructive === true) || undefined}
          // An entry with a second line is named by its label and described by that line.
          aria-label={action.description === undefined ? undefined : action.label}
          aria-describedby={
            action.description === undefined ? undefined : `${submenuId}-description-${position}`
          }
          role={
            submenu || action.checked === undefined
              ? "menuitem"
              : action.checkKind === "checkbox"
                ? "menuitemcheckbox"
                : "menuitemradio"
          }
          aria-checked={submenu ? undefined : action.checked}
          aria-haspopup={submenu ? "menu" : undefined}
          aria-expanded={submenu ? openSubmenu?.id === entryId(action) : undefined}
          aria-controls={submenu && openSubmenu?.id === entryId(action) ? submenuId : undefined}
          data-open={
            submenu &&
            openSubmenu?.id === entryId(action) &&
            (pointerEntry === null || pointerEntry === entryId(action))
              ? ""
              : undefined
          }
          disabled={action.disabled}
          title={action.title}
          tabIndex={-1}
          onPointerEnter={(event) => {
            if (action.disabled !== true) {
              // The highlight follows the pointer, so the entry the menu opened on does not keep it.
              setPointerEntry(entryId(action));
              event.currentTarget.focus({ preventScroll: true });
            }
            hoverEntry(action);
          }}
          onClick={(event) => {
            event.stopPropagation();
            if (isSubmenu(action)) {
              // Return and Space click with no pointer: those go into the submenu.
              openSubmenuOf(action, event.detail === 0);
            } else {
              if (action.keepOpen !== true) {
                onCloseAll();
              }
              action.onSelect();
            }
          }}
        >
          {action.icon !== undefined && (
            <span className="ps-menu-icon" aria-hidden="true">
              <Icon name={action.icon} size={16} />
            </span>
          )}
          <span className="ps-menu-label">
            {action.label}
            {action.description !== undefined && (
              <small id={`${submenuId}-description-${position}`}>{action.description}</small>
            )}
          </span>
          {submenu ? (
            <span className="ps-menu-submenu-indicator" aria-hidden="true">
              <Icon name="disclosure" size={10} />
            </span>
          ) : (
            <>
              {action.detail === undefined ? null : <span className="ps-menu-detail">{action.detail}</span>}
              {action.trailing}
              {action.shortcut === undefined ? null : (
                <span className="ps-menu-shortcut">{action.shortcut}</span>
              )}
              {/* Every choice keeps the room of the mark, so choosing another does not resize the menu. */}
              {action.checked !== undefined &&
                (action.checkKind !== "checkbox" || action.trailing === undefined) && (
                  <span
                    className="ps-menu-check"
                    data-checked={action.checked || undefined}
                    aria-hidden="true"
                  >
                    <Icon name="check" size={16} />
                  </span>
                )}
            </>
          )}
        </button>
      </li>
    );
  };

  const open =
    openSubmenu === null ? undefined : actions.find((action) => entryId(action) === openSubmenu.id);

  return (
    <>
      <ul
        ref={menuRef}
        id={id}
        className="ps-menu"
        popover="manual"
        role="menu"
        tabIndex={-1}
        aria-label={label}
        onKeyDown={onKeyDown}
        // Up and Down leave an inline control for the entries around it; its Left and Right still
        // move between its segments. Handled before the control so it does not take them too.
        onKeyDownCapture={(event) => {
          if (
            (event.key === "ArrowDown" || event.key === "ArrowUp") &&
            event.target instanceof Element &&
            event.target.closest(".ps-menu-control") !== null
          ) {
            event.preventDefault();
            onKeyDown(event);
          }
        }}
        onPointerEnter={onPointerEnterPanel}
        onPointerLeave={() => {
          setPointerEntry(null);
        }}
      >
        {filter !== undefined && (
          <li role="none" className="ps-menu-filter">
            <input
              ref={filterRef}
              type="text"
              className="ps-menu-filter-field"
              aria-label={filter.label}
              placeholder={filter.placeholder ?? filter.label}
              value={filter.query}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                filter.onQueryChange(event.target.value);
              }}
            />
            {filter.shortcut !== undefined && <kbd>{filter.shortcut}</kbd>}
          </li>
        )}
        {actions.map((action, index) => {
          // Headers are skipped; an inline control contributes its own tab stop.
          if (isContent(action)) {
            return (
              <li
                key={entryId(action)}
                role="none"
                className={action.separated ? "ps-menu-separated" : undefined}
              >
                {action.kind === "header" ? (
                  <div className="ps-menu-header">{action.label}</div>
                ) : (
                  <div className="ps-menu-control" role="group" aria-label={action.label}>
                    {action.content}
                  </div>
                )}
              </li>
            );
          }
          if (isGroup(action)) {
            const headingId = `${submenuId}-group-${String(index)}`;
            return (
              <li
                key={entryId(action)}
                role="group"
                aria-labelledby={headingId}
                className={action.separated === true ? "ps-menu-separated" : undefined}
              >
                <div id={headingId} className="ps-menu-header">
                  {action.label}
                </div>
                <ul role="none" className="ps-menu-group">
                  {action.items.map((item, itemIndex) =>
                    renderItem(item, `${String(index)}-${String(itemIndex)}`),
                  )}
                </ul>
              </li>
            );
          }
          return renderItem(action, String(index));
        })}
      </ul>
      {open !== undefined && isSubmenu(open) && openSubmenu !== null && (
        <MenuPanel
          key={openSubmenu.id}
          id={submenuId}
          label={open.label}
          actions={open.submenu}
          anchor={submenuAnchor}
          focusFirst={openSubmenu.focusFirst}
          onCloseAll={onCloseAll}
          onBack={() => {
            closeSubmenu(true);
          }}
          onPointerEnterPanel={cancelHover}
        />
      )}
    </>
  );
}

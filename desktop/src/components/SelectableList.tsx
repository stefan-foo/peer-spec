import {
  Fragment,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  useEffect,
  useId,
  useRef,
} from "react";

import { nextIndexForKey } from "./indexNavigation";

import "./SelectableList.css";

/** Props of {@link SelectableList}. */
export interface SelectableListProps<T> {
  /** The accessible name of the list, for example "Requests". */
  label: string;
  items: ReadonlyArray<T>;
  /** A stable unique id for each item; it is the selection value. */
  getId: (item: T) => string;
  /** The selected item's id, or `undefined` when nothing is selected. */
  selectedId: string | undefined;
  onSelect: (id: string) => void;
  renderItem: (item: T, state: { selected: boolean }) => ReactNode;
  /** Shown instead of the list when `items` is empty. */
  emptyContent?: ReactNode;
  /** Draws a thin separator above an item that starts a new group; navigation ignores it. */
  startsGroup?: (item: T, index: number) => boolean;
  /** A heading above an item that starts a titled section (for example "Local"); `null` for none. Not selectable. */
  groupHeading?: (item: T, index: number) => string | null;
}

/**
 * A single-selection list with macOS behavior: selection follows the keyboard, the list is one tab
 * stop, and the selected row is gray while the list is not focused and tinted while it is. It is an
 * ARIA listbox with `aria-activedescendant`; arrow keys move the selection, Home and End jump to the
 * ends. The focus ring shows for keyboard focus only: a pointer press marks the list
 * `data-pointer-focus` until the next key or blur, because the browser keeps `:focus-visible` on a
 * list that was focused with the keyboard before the click.
 */
export function SelectableList<T>({
  label,
  items,
  getId,
  selectedId,
  onSelect,
  renderItem,
  emptyContent,
  startsGroup,
  groupHeading,
}: SelectableListProps<T>): ReactElement {
  const listId = useId();
  const listRef = useRef<HTMLDivElement>(null);
  const rowId = (id: string): string => `${listId}-${id}`;

  const ids = items.map(getId);
  const selectedIndex = selectedId === undefined ? -1 : ids.indexOf(selectedId);
  const activeRowId = selectedIndex >= 0 && selectedId !== undefined ? rowId(selectedId) : undefined;

  useEffect(() => {
    if (activeRowId === undefined) return;
    document.getElementById(activeRowId)?.scrollIntoView({ block: "nearest" });
  }, [activeRowId]);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    delete listRef.current?.dataset.pointerFocus;
    const next = nextIndexForKey(event.key, selectedIndex, items.length, { axes: "vertical", wrap: false });
    const target = next === undefined ? undefined : ids[next];
    if (target === undefined) return;
    event.preventDefault();
    if (target !== selectedId) onSelect(target);
  };

  if (items.length === 0) {
    return <div className="ps-list ps-list-empty">{emptyContent}</div>;
  }

  return (
    <div
      ref={listRef}
      className="ps-list"
      role="listbox"
      aria-label={label}
      tabIndex={0}
      aria-activedescendant={activeRowId}
      onKeyDown={handleKeyDown}
      onPointerDown={() => {
        if (listRef.current !== null) listRef.current.dataset.pointerFocus = "true";
      }}
      onBlur={() => {
        delete listRef.current?.dataset.pointerFocus;
      }}
    >
      {items.map((item, index) => {
        const id = getId(item);
        const selected = id === selectedId;
        const heading = groupHeading?.(item, index) ?? null;
        return (
          <Fragment key={id}>
            {heading === null ? null : (
              <div role="presentation" className="ps-list-heading">
                {heading}
              </div>
            )}
            {index > 0 && startsGroup?.(item, index) === true ? (
              <div className="ps-list-divider" aria-hidden="true" />
            ) : null}
            <div
              id={rowId(id)}
              role="option"
              aria-selected={selected}
              className="ps-list-row"
              data-selected={selected}
              onClick={() => {
                onSelect(id);
              }}
            >
              {renderItem(item, { selected })}
            </div>
          </Fragment>
        );
      })}
    </div>
  );
}

/** Props of {@link ListRow}. */
export interface ListRowProps {
  /** A short status line above the title, such as "Queued". */
  overline?: string;
  title: string;
  /** A secondary line below the title. */
  subtitle?: string;
  /** Short text at the end of the overline, such as "Queue position 2". */
  trailing?: string;
}

/**
 * The standard two or three line row of the request and discussion lists: a semibold secondary
 * overline, a title that wraps to two lines, and a secondary caption.
 */
export function ListRow({ overline, title, subtitle, trailing }: ListRowProps): ReactElement {
  return (
    <div className="ps-list-row-content">
      {overline !== undefined || trailing !== undefined ? (
        <div className="ps-list-row-overline">
          <span>{overline}</span>
          <span>{trailing}</span>
        </div>
      ) : null}
      <div className="ps-list-row-title">{title}</div>
      {subtitle === undefined ? null : <div className="ps-list-row-subtitle">{subtitle}</div>}
    </div>
  );
}

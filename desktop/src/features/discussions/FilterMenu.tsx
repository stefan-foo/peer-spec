import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, MenuPopup } from "../../components";

/** One choice of a {@link FilterGroup}. */
export interface FilterOption<V extends string> {
  value: V;
  label: string;
}

/** One filter of a {@link FilterMenu}: its choices, the chosen one and what the filter shows by default. */
export interface FilterGroupSpec<V extends string> {
  /** The group's heading in the menu ("Show", "Place", "Order"). */
  label: string;
  options: ReadonlyArray<FilterOption<V>>;
  value: V;
  /** The choice that filters nothing out; any other choice counts as active. */
  initial: V;
  onChange: (value: V) => void;
}

/** A filter as the menu draws it, with its choice type erased; build it with {@link filterGroup}. */
export interface FilterGroup {
  label: string;
  options: ReadonlyArray<FilterOption<string>>;
  value: string;
  initial: string;
  choose: (value: string) => void;
}

/** The menu's view of a typed filter: only a listed option is passed to `onChange`. */
export function filterGroup<V extends string>(spec: FilterGroupSpec<V>): FilterGroup {
  return {
    label: spec.label,
    options: spec.options,
    value: spec.value,
    initial: spec.initial,
    choose: (value) => {
      const option = spec.options.find((candidate) => candidate.value === value);
      if (option !== undefined) spec.onChange(option.value);
    },
  };
}

/**
 * The one filter pop-up of the discussion list (SPEC-035 N13): a borderless text button, "Filter"
 * with the number of active filters, opening a menu with one group per filter and the chosen option
 * of each checked. The menu stays open while a choice is made, so several filters can be set in one
 * visit; Escape or an outside press closes it.
 */
export function FilterMenu({ groups }: { groups: ReadonlyArray<FilterGroup> }): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const active = groups.filter((group) => group.value !== group.initial).length;
  return (
    <span className="discussion-filter">
      <button
        ref={button}
        type="button"
        className="discussion-filter-button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={active === 0 ? "Filter discussions" : `Filter discussions, ${String(active)} active`}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        <span>{active === 0 ? "Filter" : `Filter · ${String(active)}`}</span>
        <Icon name="menu" size={11} />
      </button>
      {open && (
        <MenuPopup
          label="Filter discussions"
          actions={groups.map((group) => ({
            kind: "group" as const,
            label: group.label,
            items: group.options.map((option) => ({
              label: option.label,
              checked: option.value === group.value,
              keepOpen: true,
              onSelect: () => {
                group.choose(option.value);
              },
            })),
          }))}
          anchor={button}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            close();
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}

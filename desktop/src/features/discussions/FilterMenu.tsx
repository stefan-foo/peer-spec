import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, MenuPopup } from "../../components";

/** One choice of a {@link FilterMenu}. */
export interface FilterOption<V extends string> {
  value: V;
  label: string;
}

/**
 * A borderless text pop-up for a list filter: the chosen option's label and a small chevron, filled
 * on hover, opening a menu of the options with the chosen one checked. `label` names the filter for
 * assistive technology ("Status"); the chosen option is its value.
 */
export function FilterMenu<V extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: ReadonlyArray<FilterOption<V>>;
  value: V;
  onChange: (value: V) => void;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const chosen = options.find((option) => option.value === value);
  return (
    <span className="discussion-filter">
      <button
        ref={button}
        type="button"
        className="discussion-filter-button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${label}: ${chosen?.label ?? value}`}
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
        <span>{chosen?.label ?? value}</span>
        <Icon name="menu" size={11} />
      </button>
      {open && (
        <MenuPopup
          label={label}
          actions={options.map((option) => ({
            label: option.label,
            checked: option.value === value,
            onSelect: () => {
              onChange(option.value);
            },
          }))}
          anchor={button}
          align="start"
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

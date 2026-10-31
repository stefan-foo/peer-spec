import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, type MenuAction, MenuPopup } from "../../components";
import type { DiscussionVisibility } from "../../generated/bindings";

const options: ReadonlyArray<{ value: DiscussionVisibility; label: string }> = [
  { value: "Everyone", label: "Everyone" },
  { value: "OnlyMe", label: "Only me" },
];

/**
 * The chat visibility choice of a new discussion (SPEC-018 REQ-116.1), a compact chip with a menu
 * like the To chip. The composer shows it only where the core offers the choice
 * (`offers_visibility_choice`: an unposted discussion of a specification that is shared now or
 * joined); the draft holds the choice and the core applies it.
 */
export function VisibilityChoice({
  value,
  disabled,
  onChange,
}: {
  value: DiscussionVisibility;
  disabled: boolean;
  onChange: (visibility: DiscussionVisibility) => void;
}): ReactElement {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const name = options.find((option) => option.value === value)?.label ?? value;
  const actions: MenuAction[] = [
    { kind: "header", label: "Chat visibility" },
    ...options.map(
      (option): MenuAction => ({
        id: `visibility:${option.value}`,
        label: option.label,
        checked: option.value === value,
        onSelect: () => {
          onChange(option.value);
        },
      }),
    ),
  ];
  return (
    <span className="composer-visibility">
      <button
        ref={button}
        type="button"
        className="composer-chip composer-visibility-chip"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`Chat visibility: ${name}`}
        title="Chat visibility"
        disabled={disabled}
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
        <span className="composer-chip-name">{name}</span>
        <Icon name="menu" size={12} />
      </button>
      {open && (
        <MenuPopup
          label="Chat visibility"
          actions={actions}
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

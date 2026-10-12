import type { ChangeEvent, ReactElement } from "react";

import type { ControlSize } from "./Button";
import { Icon } from "./icons/Icon";

import "./PopUpButton.css";

/** One choice of a pop-up button. */
export interface PopUpOption<V extends string> {
  value: V;
  /** Sentence-case label shown in the closed button and the menu. */
  label: string;
  disabled?: boolean;
}

/** Props of {@link PopUpButton}. */
export interface PopUpButtonProps<V extends string> {
  /** The accessible name; the visible caption beside the control, if any, is separate. */
  label: string;
  options: ReadonlyArray<PopUpOption<V>>;
  value: V;
  onChange: (value: V) => void;
  size?: ControlSize;
  disabled?: boolean;
  id?: string;
}

/**
 * A pop-up button in the prototype's combo look: a raised, bordered control with a quiet chevron
 * at the end that opens a menu of choices. It wraps the native select element, so the menu,
 * type-ahead, arrow keys and screen reader behavior are the operating system's own.
 */
export function PopUpButton<V extends string>({
  label,
  options,
  value,
  onChange,
  size = "regular",
  disabled = false,
  id,
}: PopUpButtonProps<V>): ReactElement {
  const handleChange = (event: ChangeEvent<HTMLSelectElement>): void => {
    const chosen = options.find((option) => option.value === event.target.value);
    // A value outside `options` cannot come from the menu; keep the current choice.
    if (chosen !== undefined) onChange(chosen.value);
  };

  return (
    <span className="ps-popup" data-size={size} data-disabled={disabled}>
      <select
        id={id}
        className="ps-popup-select"
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={handleChange}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value} disabled={option.disabled === true}>
            {option.label}
          </option>
        ))}
      </select>
      <span className="ps-popup-chevrons">
        <Icon name="menu" size={size === "mini" ? 9 : 12} />
      </span>
    </span>
  );
}

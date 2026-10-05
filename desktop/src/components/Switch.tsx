import type { ReactElement } from "react";

import "./Switch.css";

/** Props of {@link Switch}. */
export interface SwitchProps {
  /** The accessible name, which is the label the row shows beside it, for example "Auto-approve". */
  label: string;
  checked: boolean;
  /** Called with the requested state; the caller decides what is saved and what the switch shows. */
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}

/**
 * An on/off setting that takes effect when it is changed (the macOS switch). It is a button with
 * the switch role: Space and Return toggle it, it is one tab stop, and the state is conveyed by
 * `aria-checked` and by the thumb position as well as by color. The control is controlled; a
 * failed save shows the stored value again because the caller passes it back.
 */
export function Switch({ label, checked, onChange, disabled = false }: SwitchProps): ReactElement {
  return (
    <button
      type="button"
      role="switch"
      className="ps-switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => {
        onChange(!checked);
      }}
    >
      <span className="ps-switch-thumb" />
    </button>
  );
}

import { type KeyboardEvent, type ReactElement, useRef } from "react";

import { nextIndexForKey } from "./indexNavigation";

import "./SegmentedControl.css";

/** One segment. */
export interface Segment<V extends string> {
  value: V;
  /** Sentence-case label. */
  label: string;
  disabled?: boolean;
}

/** Props of {@link SegmentedControl}. */
export interface SegmentedControlProps<V extends string> {
  /** The accessible name of the group, for example "Presentation". */
  label: string;
  segments: ReadonlyArray<Segment<V>>;
  value: V;
  onChange: (value: V) => void;
  disabled?: boolean;
}

/**
 * Mutually exclusive choices in one rounded track. It is a radio group: the selected segment is the
 * one tab stop, the arrow keys move and select, Home and End jump to the ends, and disabled
 * segments are skipped.
 */
export function SegmentedControl<V extends string>({
  label,
  segments,
  value,
  onChange,
  disabled = false,
}: SegmentedControlProps<V>): ReactElement {
  const groupRef = useRef<HTMLDivElement>(null);
  const enabled = segments.filter((segment) => segment.disabled !== true);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (disabled) return;
    const current = enabled.findIndex((segment) => segment.value === value);
    const next = nextIndexForKey(event.key, current, enabled.length, { axes: "both", wrap: true });
    const target = next === undefined ? undefined : enabled[next];
    if (target === undefined) return;
    event.preventDefault();
    onChange(target.value);
    // The newly selected radio takes focus, as in the native control.
    const radios = groupRef.current?.querySelectorAll<HTMLElement>("[role='radio']:not(:disabled)");
    radios?.[next ?? 0]?.focus();
  };

  return (
    <div
      ref={groupRef}
      className="ps-segmented"
      role="radiogroup"
      aria-label={label}
      onKeyDown={handleKeyDown}
    >
      {segments.map((segment) => {
        const selected = segment.value === value;
        const isDisabled = disabled || segment.disabled === true;
        return (
          <button
            key={segment.value}
            type="button"
            role="radio"
            aria-checked={selected}
            tabIndex={selected ? 0 : -1}
            disabled={isDisabled}
            className="ps-segment"
            data-selected={selected}
            onClick={() => {
              onChange(segment.value);
            }}
          >
            {segment.label}
          </button>
        );
      })}
    </div>
  );
}

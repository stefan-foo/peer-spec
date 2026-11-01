import { type KeyboardEvent, type ReactElement, useRef } from "react";

import type { ControlSize } from "./Button";
import { nextIndexForKey } from "./indexNavigation";

import "./SegmentedControl.css";

/** One segment. */
export interface Segment<V extends string> {
  value: V;
  /** Sentence-case label. */
  label: string;
  /** The whole name when `label` shortens it ("p2" for "p2-jednopolna-sema"): the accessible name and tooltip. */
  fullLabel?: string;
  disabled?: boolean;
}

/** Props of {@link SegmentedControl}. */
export interface SegmentedControlProps<V extends string> {
  /** The accessible name of the group, for example "Presentation". */
  label: string;
  segments: ReadonlyArray<Segment<V>>;
  /** The selected segment; `null` while a required choice is still unanswered. */
  value: V | null;
  onChange: (value: V) => void;
  disabled?: boolean;
  /**
   * The group shows its selected segment but offers nothing to choose (a lone alternative). It
   * stays a radio group with its checked radio, focusable and not announced as unavailable;
   * clicks and arrow keys change nothing.
   */
  readOnly?: boolean;
  /** Regular or small (24 px); small uses denser type and padding. */
  size?: Exclude<ControlSize, "mini">;
}

/**
 * Mutually exclusive choices in one rounded track. It is a radio group: the selected segment is the
 * one tab stop, the arrow keys move and select, Home and End jump to the ends, and disabled
 * segments are skipped. A read-only group keeps the selection and ignores every choice.
 */
export function SegmentedControl<V extends string>({
  label,
  segments,
  value,
  onChange,
  disabled = false,
  readOnly = false,
  size = "regular",
}: SegmentedControlProps<V>): ReactElement {
  const groupRef = useRef<HTMLDivElement>(null);
  const enabled = segments.filter((segment) => segment.disabled !== true);
  // With nothing selected, the first enabled segment is the tab stop so the group stays reachable.
  const tabStop = enabled.some((segment) => segment.value === value) ? value : enabled[0]?.value;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (disabled || readOnly) return;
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
      data-size={size}
      role="radiogroup"
      aria-disabled={disabled || undefined}
      aria-readonly={readOnly || undefined}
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
            tabIndex={segment.value === tabStop ? 0 : -1}
            disabled={isDisabled}
            className="ps-segment"
            aria-label={segment.fullLabel}
            title={segment.fullLabel}
            data-selected={selected}
            onClick={() => {
              if (!readOnly) onChange(segment.value);
            }}
          >
            {segment.label}
          </button>
        );
      })}
    </div>
  );
}

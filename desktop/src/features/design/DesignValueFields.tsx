import { type RefObject, useEffect, useRef, useState } from "react";

import { PopUpButton } from "../../components";
import type { CustomProperty } from "../../generated/bindings";
import { outsideReason, pickedColour, pickerRgb, stepped, writable } from "./designValues";

/**
 * A value typed as text (SPEC-024 REQ-180.2, REQ-180.5): Enter or leaving the field applies it when
 * it changed, Escape puts the shown value back. In a length field ArrowUp and ArrowDown step its
 * number (by 10 with Shift) and preview each step; the step is applied like a typed value.
 */
export function ValueText({
  label,
  value,
  placeholder,
  steps = false,
  list,
  disabled,
  onPreview,
  onRevert,
  onApply,
}: {
  label: string;
  /** The value shown; a new one replaces what is typed. */
  value: string;
  placeholder?: string | undefined;
  /** ArrowUp and ArrowDown step a length. */
  steps?: boolean;
  /** The id of a `datalist` the field suggests from. */
  list?: string | undefined;
  disabled: boolean;
  onPreview?: (value: string) => void;
  onRevert?: () => void;
  onApply: (value: string) => void;
}) {
  const [typed, setTyped] = useState<{ shown: string; text: string }>({ shown: value, text: value });
  const text = typed.shown === value ? typed.text : value;
  const setText = (next: string) => {
    setTyped({ shown: value, text: next });
  };
  const commit = () => {
    const next = text.trim();
    if (next !== "" && next !== value) onApply(next);
  };
  return (
    <input
      className="design-value-text"
      type="text"
      aria-label={label}
      autoComplete="off"
      spellCheck={false}
      list={list}
      value={text}
      placeholder={placeholder}
      disabled={disabled}
      onChange={(event) => {
        setText(event.target.value);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter" && !event.nativeEvent.isComposing) {
          event.preventDefault();
          commit();
        } else if (event.key === "Escape" && text !== value) {
          event.preventDefault();
          event.stopPropagation();
          setText(value);
          onRevert?.();
        } else if (steps && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
          const next = stepped(text === "" ? "0px" : text, (event.key === "ArrowUp" ? 1 : -1) * (event.shiftKey ? 10 : 1));
          if (next === null) return;
          event.preventDefault();
          setText(next);
          onPreview?.(next);
        }
      }}
      onBlur={commit}
    />
  );
}

/**
 * Calls `onCommit` with the input's value on its native `change` event: the release of a slider or
 * the close of a colour picker. React's `onChange` of these inputs is the `input` event, which fires
 * while the person is still dragging, so `change` is listened to directly.
 */
function useNativeChange(input: RefObject<HTMLInputElement | null>, onCommit: (value: string) => void): void {
  const commit = useRef(onCommit);
  useEffect(() => {
    commit.current = onCommit;
  });
  useEffect(() => {
    const element = input.current;
    if (element === null) return;
    const changed = () => {
      commit.current(element.value);
    };
    element.addEventListener("change", changed);
    return () => {
      element.removeEventListener("change", changed);
    };
  }, [input]);
}

/**
 * The value a control shows while it is being dragged: what the person moved it to until the shown
 * value changes (the change was written, or the design changed), then the shown value again.
 */
function useLiveValue(shown: string): { value: string; set: (value: string) => void } {
  const [moved, setMoved] = useState<{ shown: string; value: string } | null>(null);
  return {
    value: moved?.shown === shown ? moved.value : shown,
    set: (value) => {
      setMoved({ shown, value });
    },
  };
}

/** A colour well: dragging in the system's colour picker previews each colour, and the colour it was closed on is applied. */
export function ColourWell({
  label,
  value,
  disabled,
  onPreview,
  onApply,
}: {
  label: string;
  /** A CSS colour; one the well cannot show (a keyword, `transparent`) shows as black. */
  value: string;
  disabled: boolean;
  onPreview: (value: string) => void;
  onApply: (value: string) => void;
}) {
  const well = useRef<HTMLInputElement>(null);
  const live = useLiveValue(pickerRgb(value));
  useNativeChange(well, (rgb) => {
    onApply(pickedColour(value, rgb));
  });
  return (
    <input
      ref={well}
      className="design-colour-well"
      type="color"
      aria-label={label}
      value={live.value}
      disabled={disabled}
      onChange={(event) => {
        live.set(event.target.value);
        onPreview(pickedColour(value, event.target.value));
      }}
    />
  );
}

/**
 * The design's custom properties that fit a value, first in its row (REQ-180.2): choosing one applies
 * `var(--name)`. Properties declared where no own change can write them are listed read only with
 * the reason (REQ-180.7).
 */
export function TokenPopUp({
  label,
  tokens,
  chosen,
  disabled,
  onChoose,
}: {
  label: string;
  tokens: readonly CustomProperty[];
  /** The token the shown value is, or `null`. */
  chosen: CustomProperty | null;
  disabled: boolean;
  onChoose: (token: CustomProperty) => void;
}) {
  return (
    <PopUpButton
      label={label}
      size="small"
      disabled={disabled}
      value={chosen?.name ?? ""}
      options={[
        { value: "", label: "None", disabled: true },
        ...tokens.map((token) => ({
          value: token.name,
          label: writable(token) ? token.name : `${token.name} · ${outsideReason}`,
          disabled: !writable(token),
        })),
      ]}
      onChange={(name) => {
        const token = tokens.find((candidate) => candidate.name === name);
        if (token !== undefined) onChoose(token);
      }}
    />
  );
}

/** A length as a number and a unit, or `null` for another value (a list, a keyword, a `calc()`). */
export function lengthOf(value: string): { number: number; unit: string } | null {
  const length = /^(-?\d*\.?\d+)([a-z%]*)$/i.exec(value.trim());
  return length === null ? null : { number: Number(length[1]), unit: length[2] ?? "" };
}

/**
 * A slider for a length (Tweaks, REQ-180.5): dragging previews each value in the length's unit, and
 * the value it is released on is applied.
 */
export function LengthSlider({
  label,
  length,
  disabled,
  onPreview,
  onApply,
}: {
  label: string;
  /** The value shown, as {@link lengthOf} reads it. */
  length: { number: number; unit: string };
  disabled: boolean;
  onPreview: (value: string) => void;
  onApply: (value: string) => void;
}) {
  const slider = useRef<HTMLInputElement>(null);
  const { number, unit } = length;
  const live = useLiveValue(String(number));
  const fine = unit === "rem" || unit === "em" || unit === "";
  useNativeChange(slider, (moved) => {
    onApply(`${moved}${unit}`);
  });
  return (
    <input
      ref={slider}
      className="design-length-slider"
      type="range"
      aria-label={label}
      min={0}
      max={Math.max(fine ? 4 : 48, Math.ceil(number * 3))}
      step={fine ? 0.05 : 1}
      value={live.value}
      disabled={disabled}
      onChange={(event) => {
        live.set(event.target.value);
        onPreview(`${event.target.value}${unit}`);
      }}
    />
  );
}

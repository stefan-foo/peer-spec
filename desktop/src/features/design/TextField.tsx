import { useEffect, useRef, useState } from "react";

/**
 * The field the app places over an element to edit its text (SPEC-024 REQ-180.1, design §25): an app
 * input, never the design's own markup, at the element's box in the stage with the element's font
 * size scaled to the frame. Enter or leaving the field applies the text when it changed; Escape
 * cancels. Character references are decoded already (the text is the element's content); the core
 * escapes what it writes.
 */
export function TextField({
  text,
  box,
  fontSize,
  onApply,
  onCancel,
}: {
  /** The element's text now. */
  text: string;
  /** The element's box in the stage, in CSS pixels. */
  box: { left: number; top: number; width: number; height: number };
  /** The element's font size in the stage, in CSS pixels. */
  fontSize: number;
  onApply: (text: string) => void;
  onCancel: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [value, setValue] = useState(text);
  // Enter and Escape end the field before the blur that follows them does.
  const ended = useRef(false);
  useEffect(() => {
    field.current?.focus({ preventScroll: true });
    field.current?.select();
  }, []);
  const end = (apply: boolean) => {
    if (ended.current) return;
    ended.current = true;
    if (apply && value !== text) onApply(value);
    else onCancel();
  };
  return (
    <input
      ref={field}
      className="design-text-field"
      type="text"
      aria-label="Text"
      autoComplete="off"
      spellCheck
      value={value}
      style={{
        left: box.left,
        top: box.top,
        width: Math.max(box.width, 80),
        height: Math.max(box.height, fontSize * 1.5),
        fontSize,
      }}
      onChange={(event) => {
        setValue(event.target.value);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter" && !event.nativeEvent.isComposing) {
          event.preventDefault();
          end(true);
        } else if (event.key === "Escape") {
          // The selection stays: this Escape ends only the field.
          event.preventDefault();
          event.stopPropagation();
          end(false);
        }
      }}
      onBlur={() => {
        end(true);
      }}
    />
  );
}

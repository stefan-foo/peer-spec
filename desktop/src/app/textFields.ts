/** What counts as a text field: it keeps its own editing keys. */
const textFieldSelector =
  "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='textbox']";

/** Whether `target` is in a text field, which keeps its own editing keys (Undo, Delete, letters). */
export function inTextField(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(textFieldSelector) !== null;
}

/** How the person last used the window: the pointer, or the keyboard. */
export type InputModality = "pointer" | "keyboard";

/** Keys that change no focus on their own, so pressing one is not keyboard navigation. */
const modifierKeys = new Set(["Shift", "Control", "Alt", "Meta"]);

/**
 * Keeps `data-input-modality` on `root` (theme/inputModality.css) following the last pointer press
 * or key press anywhere in the window, so focus rings can follow how the person works: browsers
 * keep `:focus-visible` on an element that was focused with the keyboard even when a later click
 * lands on it. Installed once at app start; the window listeners capture, so no component can hide
 * an event from them. Returns the function that removes them.
 */
export function installInputModality(root: HTMLElement, target: Window): () => void {
  const set = (modality: InputModality) => {
    root.dataset["inputModality"] = modality;
  };
  const onPointerDown = () => {
    set("pointer");
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (!modifierKeys.has(event.key)) set("keyboard");
  };
  // Before any input the browser's own heuristic decides, as it does for keyboard focus.
  set("keyboard");
  target.addEventListener("pointerdown", onPointerDown, true);
  target.addEventListener("keydown", onKeyDown, true);
  return () => {
    target.removeEventListener("pointerdown", onPointerDown, true);
    target.removeEventListener("keydown", onKeyDown, true);
  };
}

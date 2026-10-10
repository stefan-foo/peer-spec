/**
 * DOM helpers for the component tests (run under happy-dom). Tests build elements with
 * `createElement` because the Vitest configuration collects `*.test.ts` files only.
 */
import { type ReactElement } from "react";
import { act } from "react";
import { type Root, createRoot } from "react-dom/client";

Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);

/** A mounted element tree attached to the document body. */
export interface Mounted {
  container: HTMLElement;
  rerender: (element: ReactElement) => void;
  unmount: () => void;
}

/** Renders `element` into a fresh container in the document body. */
export function mount(element: ReactElement): Mounted {
  const container = document.createElement("div");
  document.body.append(container);
  const root: Root = createRoot(container);
  act(() => {
    root.render(element);
  });
  return {
    container,
    rerender: (next) => {
      act(() => {
        root.render(next);
      });
    },
    unmount: () => {
      act(() => {
        root.unmount();
      });
      container.remove();
    },
  };
}

/** The first element matching `selector`; fails the test with the selector when there is none. */
export function query(container: ParentNode, selector: string): HTMLElement {
  return queryOf(container, selector, HTMLElement);
}

/** Like {@link query}, narrowed to an element class such as `HTMLSelectElement`. */
export function queryOf<T extends Element>(
  container: ParentNode,
  selector: string,
  type: abstract new () => T,
): T {
  const found = container.querySelector(selector);
  if (found === null) throw new Error(`No element matches ${selector}`);
  if (!(found instanceof type)) throw new Error(`${selector} is not a ${type.name}`);
  return found;
}

/** Dispatches a keydown on `target` the way the browser does, inside React's act. */
export function pressKey(target: Element, key: string, init: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
}

/** Clicks `target` inside act. */
export function click(target: HTMLElement): void {
  act(() => {
    target.click();
  });
}

/** Dispatches a bubbling event of `type` on `target` inside act. */
export function fire(target: Element, type: string): void {
  act(() => {
    target.dispatchEvent(new Event(type, { bubbles: true }));
  });
}

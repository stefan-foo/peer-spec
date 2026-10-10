// @vitest-environment happy-dom
import { createElement, type ReactElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../components/mountForTest";

import { appearanceOptions } from "./appearance";
import { useAppearance } from "./useAppearance";

/** Lets the test choose the system appearance and fire a change, as the OS does. */
function stubSystemAppearance(initiallyDark: boolean): (dark: boolean) => void {
  let dark = initiallyDark;
  const listeners = new Set<() => void>();
  vi.stubGlobal("matchMedia", (mediaQuery: string) => ({
    get matches() {
      return mediaQuery.includes("dark") ? dark : false;
    },
    media: mediaQuery,
    addEventListener: (_type: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_type: string, listener: () => void) => listeners.delete(listener),
  }));
  return (next) => {
    dark = next;
    listeners.forEach((listener) => {
      listener();
    });
  };
}

function Switcher(): ReactElement {
  const { preference, setPreference } = useAppearance();
  return createElement(
    "div",
    null,
    createElement("output", { id: "current" }, preference),
    ...appearanceOptions.map((option) =>
      createElement(
        "button",
        {
          key: option.value,
          id: option.value,
          onClick: () => {
            setPreference(option.value);
          },
        },
        option.label,
      ),
    ),
  );
}

describe("useAppearance", () => {
  beforeEach(() => {
    delete document.documentElement.dataset["theme"];
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("follows the system appearance until a preference is chosen", () => {
    const setSystemDark = stubSystemAppearance(false);
    const view = mount(createElement(Switcher));
    expect(document.documentElement.dataset["theme"]).toBe("light");
    setSystemDark(true);
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    view.unmount();
  });

  it("applies an explicit preference over the system appearance", () => {
    stubSystemAppearance(true);
    const view = mount(createElement(Switcher));
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    click(query(view.container, "#light"));
    expect(document.documentElement.dataset["theme"]).toBe("light");
    click(query(view.container, "#system"));
    expect(document.documentElement.dataset["theme"]).toBe("dark");
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../components/mountForTest";
import type { AppearanceModel } from "../theme/useAppearance";
import { ThemeMenu } from "./ThemeMenu";

function appearance(preference: AppearanceModel["preference"]): AppearanceModel {
  return { preference, setPreference: vi.fn(), reload: vi.fn(), failure: null };
}

describe("ThemeMenu", () => {
  it("checks the saved preference and saves a choice through the same appearance model as Settings", () => {
    const model = appearance("light");
    const view = mount(h(ThemeMenu, { appearance: model }));
    click(query(view.container, 'button[aria-label="Theme"]'));
    const items = [...document.querySelectorAll<HTMLElement>('[role="menuitemradio"]')];
    expect(items.map((item) => [item.textContent, item.getAttribute("aria-checked")])).toEqual([
      ["System", "false"],
      ["Light", "true"],
      ["Dark", "false"],
    ]);
    const dark = items[2];
    if (dark === undefined) throw new Error("No Dark entry.");
    click(dark);
    expect(model.setPreference).toHaveBeenCalledWith("dark");
    view.unmount();
  });
});

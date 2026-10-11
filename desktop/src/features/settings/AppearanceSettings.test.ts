// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey, query } from "../../components/mountForTest";
import { AppearanceSettings } from "./AppearanceSettings";

describe("AppearanceSettings", () => {
  it("is a radio group with one tab stop on the selected segment that the arrow keys move", () => {
    const setPreference = vi.fn();
    const view = mount(
      h(AppearanceSettings, {
        appearance: { preference: "light", setPreference, reload: vi.fn(), failure: null },
      }),
    );
    const radios = [...view.container.querySelectorAll<HTMLElement>("[role=radio]")];
    expect(radios.map((radio) => radio.getAttribute("tabindex"))).toEqual(["-1", "0", "-1"]);

    const light = query(view.container, "[role=radio][aria-checked=true]");
    light.focus();
    pressKey(light, "ArrowRight");
    expect(setPreference).toHaveBeenLastCalledWith("dark");
    expect(document.activeElement).toBe(radios[2]);

    pressKey(light, "Home");
    expect(setPreference).toHaveBeenLastCalledWith("system");
    expect(document.activeElement).toBe(radios[0]);
    view.unmount();
  });
});

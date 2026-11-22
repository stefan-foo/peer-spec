// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, queryOf } from "../../components/mountForTest";
import type { CustomProperty } from "../../generated/bindings";
import { ColourWell } from "./DesignValueFields";
import { shownValue, tokenMatching, unpaintedBackground } from "./designValues";

const token = (name: string, value: string): CustomProperty => ({ name, value, kind: "Colour", source: "Design" });

describe("design colours", () => {
  it("shows translucent text faithfully and chooses the token with the same opacity", () => {
    const ink = token("--ink", "#102030");
    const translucent = "rgba(16, 32, 48, 0.35)";
    const overlay = token("--overlay", "rgb(16 32 48 / 35%)");
    expect(shownValue("colour", translucent)).toBe(translucent);
    expect(tokenMatching(translucent, [ink, overlay])).toBe(overlay);
    expect(tokenMatching(translucent, [ink])).toBeNull();
    expect(tokenMatching("rgb(16, 32, 48)", [overlay, ink])).toBe(ink);
    expect(shownValue("colour", "rgb(16, 32, 48)")).toBe("#102030");
    expect(tokenMatching("rgba(16, 32, 48, 0.999)", [token("--opaque", "#102030ff")])).toBeNull();
    expect(unpaintedBackground("rgba(0, 0, 0, 0)")).toBe(true);
    expect(unpaintedBackground("rgba(16, 32, 48, 0)")).toBe(false);
  });

  it.each([
    ["rgba(16, 32, 48, 0.35)", "#102030", "rgba(171, 205, 239, 0.35)"],
    ["#1238", "#112233", "#abcdef88"],
    ["rgba(16, 32, 48, 0)", "#102030", "rgba(171, 205, 239, 0)"],
    ["#102030", "#102030", "#abcdef"],
  ])("retains the alpha of %s when the shared Properties/Tweaks picker changes RGB", (value, initial, expected) => {
    const onApply = vi.fn();
    const view = mount(h(ColourWell, { label: "Colour", value, disabled: false, onPreview: vi.fn(), onApply }));
    try {
      const input = queryOf(view.container, "input", HTMLInputElement);
      expect(input.value).toBe(initial);
      act(() => {
        input.value = "#abcdef";
        input.dispatchEvent(new Event("change", { bubbles: true }));
      });
      expect(onApply).toHaveBeenCalledWith(expected);
    } finally {
      view.unmount();
    }
  });
});

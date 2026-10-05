// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";

import { mount, queryOf } from "../mountForTest";
import { Icon, iconNames } from "./Icon";

describe("Icon", () => {
  it("draws every meaning as a decorative glyph in the text color", () => {
    for (const name of iconNames) {
      const view = mount(h(Icon, { name, size: 14 }));
      const svg = queryOf(view.container, "svg", SVGSVGElement);
      expect(svg.getAttribute("aria-hidden")).toBe("true");
      expect(svg.getAttribute("width")).toBe("14");
      expect(svg.getAttribute("fill")).toBe("currentColor");
      expect(svg.querySelectorAll("path").length).toBeGreaterThan(0);
      view.unmount();
    }
  });

  it("draws the filled weight on request", () => {
    const regular = mount(h(Icon, { name: "pin" }));
    const filled = mount(h(Icon, { name: "pin", filled: true }));
    expect(queryOf(filled.container, "path", SVGPathElement).getAttribute("d")).not.toBe(
      queryOf(regular.container, "path", SVGPathElement).getAttribute("d"),
    );
    regular.unmount();
    filled.unmount();
  });
});

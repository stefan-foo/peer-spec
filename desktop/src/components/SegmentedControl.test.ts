// @vitest-environment happy-dom
import { createElement as h, type ReactElement, useState } from "react";
import { describe, expect, it } from "vitest";

import { click, mount, pressKey, query } from "./mountForTest";
import { SegmentedControl } from "./SegmentedControl";

const segments = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
  { value: "raw", label: "Raw", disabled: true },
] as const;

function Harness(): ReactElement {
  const [value, setValue] = useState<"read" | "source" | "raw">("read");
  return h(SegmentedControl<"read" | "source" | "raw">, {
    label: "Presentation",
    segments,
    value,
    onChange: setValue,
  });
}

function checked(container: HTMLElement): Array<string | null> {
  return [...container.querySelectorAll("[role=radio]")]
    .filter((radio) => radio.getAttribute("aria-checked") === "true")
    .map((radio) => radio.textContent);
}

describe("SegmentedControl", () => {
  it("is a named radio group with one tab stop on the selected segment", () => {
    const view = mount(h(Harness));
    expect(query(view.container, "[role=radiogroup]").getAttribute("aria-label")).toBe("Presentation");
    const radios = [...view.container.querySelectorAll("[role=radio]")];
    expect(radios.map((radio) => radio.getAttribute("tabindex"))).toEqual(["0", "-1", "-1"]);
    expect(checked(view.container)).toEqual(["Read"]);
    view.unmount();
  });

  it("leaves an unanswered choice unchecked but reachable from the first enabled segment", () => {
    function Unanswered(): ReactElement {
      const [value, setValue] = useState<"read" | "source" | "raw" | null>(null);
      return h(SegmentedControl<"read" | "source" | "raw">, {
        label: "Answer",
        segments,
        value,
        onChange: setValue,
      });
    }
    const view = mount(h(Unanswered));
    const radios = [...view.container.querySelectorAll("[role=radio]")];
    expect(radios.map((radio) => radio.getAttribute("tabindex"))).toEqual(["0", "-1", "-1"]);
    expect(checked(view.container)).toEqual([]);
    click(query(view.container, "[role=radio]:nth-child(2)"));
    expect(checked(view.container)).toEqual(["Source"]);
    view.unmount();
  });

  it("selects and focuses the next enabled segment with the arrow keys, wrapping and skipping disabled ones", () => {
    const view = mount(h(Harness));
    const first = query(view.container, "[role=radio]");
    first.focus();
    pressKey(first, "ArrowRight");
    expect(checked(view.container)).toEqual(["Source"]);
    expect(document.activeElement?.textContent).toBe("Source");
    pressKey(document.activeElement ?? first, "ArrowRight");
    expect(checked(view.container)).toEqual(["Read"]);
    pressKey(document.activeElement ?? first, "ArrowLeft");
    expect(checked(view.container)).toEqual(["Source"]);
    view.unmount();
  });

  it("selects a segment on click", () => {
    const view = mount(h(Harness));
    click(query(view.container, "[role=radio]:nth-child(2)"));
    expect(checked(view.container)).toEqual(["Source"]);
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";
import { mount } from "../../components/mountForTest";
import { ViewerContextChips } from "./ViewerContextChips";

describe("viewer context labels", () => {
  it("shows readable context independently from editable text and escapes labels", () => {
    const view = mount(
      h(ViewerContextChips, {
        contexts: [{ label: "Item <wide> · Stock shelf", relative_path: "main.inventory.json" }],
      }),
    );
    expect(view.container.textContent).toBe("Item <wide> · Stock shelf");
    expect(view.container.querySelector("wide")).toBeNull();
    expect(view.container.querySelector("[title]")?.getAttribute("title")).toBe("main.inventory.json");
    expect(view.container.querySelector("button,input,textarea")).toBeNull();
    view.unmount();
  });
});

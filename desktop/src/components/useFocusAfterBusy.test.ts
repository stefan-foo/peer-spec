// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it } from "vitest";

import { act } from "react";

import { mount, query } from "./mountForTest";
import { useFocusAfterBusy } from "./useFocusAfterBusy";

function Field({ busy }: { busy: boolean }) {
  useFocusAfterBusy(busy);
  return h("div", null, h("input", { id: "name", disabled: busy }), h("button", { id: "other" }, "Other"));
}

describe("useFocusAfterBusy", () => {
  it("returns focus to the control that was disabled while busy", () => {
    const view = mount(h(Field, { busy: false }));
    const input = query(view.container, "#name");
    act(() => {
      input.focus();
    });
    view.rerender(h(Field, { busy: true }));
    act(() => {
      input.blur();
    });
    view.rerender(h(Field, { busy: false }));
    expect(document.activeElement).toBe(input);
    view.unmount();
  });

  it("leaves focus where the user moved it meanwhile", () => {
    const view = mount(h(Field, { busy: false }));
    const input = query(view.container, "#name");
    const other = query(view.container, "#other");
    act(() => {
      input.focus();
    });
    view.rerender(h(Field, { busy: true }));
    act(() => {
      other.focus();
    });
    view.rerender(h(Field, { busy: false }));
    expect(document.activeElement).toBe(other);
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import { SelectionCommentBar } from "./SelectionCommentBar";

/** Reference in message on a document selection (SPEC-018 D19). */
describe("the selection bar's Reference in message", () => {
  const rect = { left: 10, top: 80, width: 40, height: 16, frameWidth: 600 };
  const referenceButton = (container: HTMLElement): HTMLButtonElement => {
    const found = [...container.querySelectorAll("button")].find(
      (button) => button.textContent === "Reference in message",
    );
    if (found === undefined) throw new Error("no Reference in message");
    return found;
  };

  it("references the selection in the open discussion", () => {
    const onReference = vi.fn();
    const view = mount(h(SelectionCommentBar, { rect, onChoose: vi.fn(), onReference }));
    const button = referenceButton(view.container);
    expect(button.getAttribute("aria-disabled")).toBeNull();
    act(() => {
      button.click();
    });
    expect(onReference).toHaveBeenCalledTimes(1);
    view.unmount();
  });

  it("is unavailable without an open discussion and does nothing", () => {
    const onChoose = vi.fn();
    const view = mount(h(SelectionCommentBar, { rect, onChoose, onReference: null }));
    const button = referenceButton(view.container);
    expect(button.getAttribute("aria-disabled")).toBe("true");
    act(() => {
      button.click();
    });
    expect(onChoose).not.toHaveBeenCalled();
    view.unmount();
  });
});

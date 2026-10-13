// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { fire, mount, query } from "../../components/mountForTest";
import { FindBar } from "./FindBar";

afterEach(() => vi.useRealTimers());

describe("Find query lifecycle", () => {
  it("clears the previous query immediately and drops an obsolete result after editing or closing", async () => {
    vi.useFakeTimers();
    let settle: (result: { count: number; current: number }) => void = () => undefined;
    const target = {
      clear: vi.fn(),
      find: vi.fn(
        () =>
          new Promise<{ count: number; current: number }>((resolve) => {
            settle = resolve;
          }),
      ),
    };
    const view = mount(h(FindBar, { target, focusRequest: 1, stepRequest: null, onClose: vi.fn() }));
    const input = query(view.container, "input") as HTMLInputElement;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, "Em");
    fire(input, "input");
    await act(() => vi.advanceTimersByTimeAsync(100));
    expect(target.find).toHaveBeenCalledWith("Em", "first");
    const clearCount = target.clear.mock.calls.length;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, "Embrade");
    fire(input, "input");
    expect(target.clear.mock.calls.length).toBeGreaterThan(clearCount);
    act(() => {
      settle({ count: 2, current: 1 });
    });
    expect(query(view.container, '[role="status"]').textContent).toBe("");
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, "");
    fire(input, "input");
    await act(() => vi.advanceTimersByTimeAsync(100));
    expect(target.find).toHaveBeenCalledTimes(1);
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, "Em");
    fire(input, "input");
    await act(() => vi.advanceTimersByTimeAsync(100));
    const beforeUnmount = target.clear.mock.calls.length;
    view.unmount();
    expect(target.clear.mock.calls.length).toBeGreaterThan(beforeUnmount);
  });
});

// @vitest-environment happy-dom
import { act, createElement as h, type ReactElement, useEffect } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SegmentedControl } from "../../components";
import { click, mount, query } from "../../components/mountForTest";
import { savedStatusMilliseconds, useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

type Layout = "arrows" | "wrap";

const segments = [
  { value: "arrows", label: "Arrows" },
  { value: "wrap", label: "Wrap" },
] as const;

/** A choice row as a page builds it: the stored value is loaded once, then each change is written. */
function Row({ write }: { write: (layout: Layout) => Promise<void> }): ReactElement {
  const choice = useSavedChoice<Layout>(write);
  const { load } = choice;
  useEffect(() => {
    load("arrows");
  }, [load]);
  return h(SettingsRow, {
    label: "When tabs overflow",
    status: choice.status,
    onRetry: choice.retry,
    children: h(SegmentedControl<Layout>, {
      label: "When tabs overflow",
      segments,
      value: choice.value,
      disabled: choice.busy,
      onChange: choice.choose,
    }),
  });
}

function checkedLabel(container: HTMLElement): string | null | undefined {
  return [...container.querySelectorAll("[role=radio]")].find(
    (radio) => radio.getAttribute("aria-checked") === "true",
  )?.textContent;
}

function wrapSegment(container: HTMLElement): HTMLElement {
  return query(container, "[role=radio]:nth-child(2)");
}

describe("a choice row that saves on change", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("is disabled while writing, says Saved for two seconds, then goes quiet", async () => {
    let finish: () => void = () => undefined;
    const write = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    const view = mount(h(Row, { write }));
    click(wrapSegment(view.container));
    expect(write).toHaveBeenCalledExactlyOnceWith("wrap");
    expect(checkedLabel(view.container)).toBe("Wrap");
    expect(query(view.container, "[role=radiogroup]").getAttribute("aria-disabled")).toBe("true");
    expect(query(view.container, "[aria-live=polite]").textContent).toBe("Saving…");

    await act(async () => {
      finish();
      await Promise.resolve();
    });
    const status = query(view.container, "[aria-live=polite]");
    expect(status.textContent).toBe("Saved");
    expect(checkedLabel(view.container)).toBe("Wrap");
    expect(query(view.container, "[role=radiogroup]").getAttribute("aria-disabled")).toBeNull();

    act(() => {
      vi.advanceTimersByTime(savedStatusMilliseconds);
    });
    expect(status.textContent).toBe("");
    view.unmount();
  });

  it("puts the stored value back on failure, shows why, and writes again on Retry", async () => {
    const write = vi
      .fn<(layout: Layout) => Promise<void>>()
      .mockRejectedValueOnce(new Error("The file could not be written."))
      .mockResolvedValue(undefined);
    const view = mount(h(Row, { write }));
    click(wrapSegment(view.container));
    await act(async () => {
      await Promise.resolve();
    });
    expect(checkedLabel(view.container)).toBe("Arrows");
    expect(query(view.container, "[role=alert]").textContent).toContain("The file could not be written.");

    const retry = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Retry",
    );
    expect(retry).toBeDefined();
    click(retry ?? wrapSegment(view.container));
    await act(async () => {
      await Promise.resolve();
    });
    expect(write).toHaveBeenLastCalledWith("wrap");
    expect(checkedLabel(view.container)).toBe("Wrap");
    expect(view.container.querySelector("[role=alert]")).toBeNull();
    expect(query(view.container, "[aria-live=polite]").textContent).toBe("Saved");
    view.unmount();
  });
});

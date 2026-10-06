// @vitest-environment happy-dom
import { createElement as h, act } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import {
  type ReadAcknowledgementState,
  readDwellMilliseconds,
  useReadAcknowledgement,
  versionToAcknowledge,
} from "./useReadAcknowledgement";

const base: ReadAcknowledgementState = {
  shown: true,
  conversationId: "c1",
  readVersion: 1,
  messageVersion: 3,
  endVisible: true,
  windowActive: true,
};

describe("versionToAcknowledge", () => {
  it("acknowledges the newest version once it is seen in a focused window", () => {
    expect(versionToAcknowledge(base)).toBe(3);
  });

  it("acknowledges nothing while the end is out of view, the window is inactive or the thread is not shown", () => {
    expect(versionToAcknowledge({ ...base, endVisible: false })).toBeNull();
    expect(versionToAcknowledge({ ...base, windowActive: false })).toBeNull();
    expect(versionToAcknowledge({ ...base, shown: false })).toBeNull();
  });

  it("acknowledges nothing for a discussion that is not read yet or already read", () => {
    expect(versionToAcknowledge({ ...base, conversationId: null })).toBeNull();
    expect(versionToAcknowledge({ ...base, messageVersion: undefined })).toBeNull();
    expect(versionToAcknowledge({ ...base, readVersion: 3 })).toBeNull();
  });
});

describe("useReadAcknowledgement", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  function Thread({
    conversationId,
    endVisible,
    acknowledge,
  }: {
    conversationId: string;
    endVisible: boolean;
    acknowledge: (id: string, version: number) => Promise<unknown>;
  }) {
    useReadAcknowledgement({
      shown: true,
      conversationId,
      readVersion: 1,
      messageVersion: 3,
      endVisible,
      onAcknowledge: acknowledge,
      onFailure: () => undefined,
    });
    return null;
  }

  const wait = (milliseconds: number) => {
    act(() => {
      vi.advanceTimersByTime(milliseconds);
    });
  };

  it("acknowledges the seen version after the dwell, and not before", () => {
    const acknowledge = vi.fn(() => Promise.resolve());
    const view = mount(h(Thread, { conversationId: "c1", endVisible: false, acknowledge }));
    wait(readDwellMilliseconds * 2);
    expect(acknowledge).not.toHaveBeenCalled();
    view.rerender(h(Thread, { conversationId: "c1", endVisible: true, acknowledge }));
    wait(readDwellMilliseconds - 1);
    expect(acknowledge).not.toHaveBeenCalled();
    wait(1);
    expect(acknowledge).toHaveBeenCalledExactlyOnceWith("c1", 3);
    view.unmount();
  });

  it("does not acknowledge a discussion the selection moved past during the dwell", () => {
    const acknowledge = vi.fn(() => Promise.resolve());
    const view = mount(h(Thread, { conversationId: "c1", endVisible: true, acknowledge }));
    wait(readDwellMilliseconds / 2);
    view.rerender(h(Thread, { conversationId: "c2", endVisible: false, acknowledge }));
    wait(readDwellMilliseconds * 2);
    expect(acknowledge).not.toHaveBeenCalled();
    view.unmount();
  });

  it("does not acknowledge when the end leaves the view during the dwell", () => {
    const acknowledge = vi.fn(() => Promise.resolve());
    const view = mount(h(Thread, { conversationId: "c1", endVisible: true, acknowledge }));
    wait(readDwellMilliseconds / 2);
    view.rerender(h(Thread, { conversationId: "c1", endVisible: false, acknowledge }));
    wait(readDwellMilliseconds * 2);
    expect(acknowledge).not.toHaveBeenCalled();
    view.unmount();
  });
});

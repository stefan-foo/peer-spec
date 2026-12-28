// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, query } from "../../components/mountForTest";
import { retryCapacityRun } from "../../ipc/agentRuns";
import { CapacityRetryNotice } from "./CapacityRetryNotice";

vi.mock("../../ipc/agentRuns", () => ({ retryCapacityRun: vi.fn() }));

let view: Mounted | undefined;
const message = "The selected model is currently at capacity. Please try again later.";
const notice = (seconds: number, attempt = 1) =>
  h(CapacityRetryNotice, { runId: "run", attempt, retry: { message, remaining_seconds: seconds } });

afterEach(() => {
  view?.unmount();
  view = undefined;
  vi.resetAllMocks();
});

describe("capacity retry notice", () => {
  it("shows the exact error and follows the core countdown without submitting a request", () => {
    view = mount(notice(10));
    expect(view.container.textContent).toContain(message);
    expect(query(view.container, '[role="timer"]').textContent).toBe("Retrying in 10s · attempt 1");
    expect(query(view.container, '[data-severity="information"]').textContent).toContain(message);
    view.rerender(notice(9));
    expect(query(view.container, '[role="timer"]').textContent).toBe("Retrying in 9s · attempt 1");
    view.rerender(notice(118, 11));
    expect(query(view.container, '[role="timer"]').textContent).toBe("Retrying in 1m 58s · attempt 11");
    view.rerender(notice(0));
    expect(query(view.container, "button").hasAttribute("disabled")).toBe(true);
    expect(view.container.textContent).toContain("Retrying…");
    expect(retryCapacityRun).not.toHaveBeenCalled();
  });

  it("permits an immediate retry during the countdown and prevents repeated clicks", async () => {
    vi.mocked(retryCapacityRun).mockResolvedValue(null);
    view = mount(notice(7));
    const button = query(view.container, "button");
    await act(async () => {
      click(button);
      click(button);
      await Promise.resolve();
    });
    expect(retryCapacityRun).toHaveBeenCalledExactlyOnceWith("run");
    expect(query(view.container, "button").hasAttribute("disabled")).toBe(true);
    expect(view.container.textContent).toContain("Retrying…");
  });

  it("shows a rejected command and keeps the core countdown available", async () => {
    vi.mocked(retryCapacityRun).mockRejectedValue(new Error("The retry is no longer pending."));
    view = mount(notice(3));
    const button = query(view.container, "button");
    await act(async () => {
      click(button);
      await Promise.resolve();
    });
    expect(query(view.container, '[role="alert"]').textContent).toContain("The retry is no longer pending.");
    expect(query(view.container, "button").hasAttribute("disabled")).toBe(false);
  });
});

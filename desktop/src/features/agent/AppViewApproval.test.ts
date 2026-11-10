// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EntityCache } from "../../app/entityCache";
import { type Mounted, click, mount, query } from "../../components/mountForTest";
import type { AgentRun, PendingAppView } from "../../generated/bindings";
import { answerAppViewPermission, pendingAppViews } from "../../ipc/appViews";
import { AppViewApproval, AppViewApprovals } from "./AppViewApproval";

const context = vi.hoisted(() => ({ cache: {} }));
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ ready: true, cache: context.cache }),
}));
vi.mock("../../ipc/appViews", () => ({ answerAppViewPermission: vi.fn(), pendingAppViews: vi.fn() }));

const request: PendingAppView = {
  request_id: "capture-1",
  run_id: "run-1",
  conversation_id: "chat-1",
  conversation_title: "Review the panel",
  reason: "Check how the panel is laid out.",
  state: "AwaitingApproval",
  can_allow_for_chat: true,
};

let view: Mounted | undefined;
afterEach(() => {
  view?.unmount();
  view = undefined;
  vi.resetAllMocks();
});

function button(label: string): HTMLElement {
  const found = Array.from(view?.container.querySelectorAll<HTMLButtonElement>("button") ?? []).find(
    (el) => el.textContent?.trim() === label,
  );
  if (found === undefined) throw new Error(`No button reads ${label}`);
  return found;
}

describe("optional app screenshot approval", () => {
  it("offers a chat grant only when the core allows it, and sends that decision for this request", async () => {
    const decided = vi.fn();
    vi.mocked(answerAppViewPermission).mockResolvedValue(null);
    view = mount(h(AppViewApproval, { request, onDecided: decided }));
    expect(view.container.textContent).toContain("including its visible sidebar and discussions");
    click(query(view.container, 'button[aria-label="More screenshot options"]'));
    const option = Array.from(document.querySelectorAll<HTMLElement>('[role="menuitem"]')).find((el) =>
      el.textContent?.includes("Allow for this chat"),
    );
    if (option === undefined) throw new Error("The menu did not offer a chat grant.");
    await act(async () => {
      click(option);
    });
    expect(answerAppViewPermission).toHaveBeenCalledExactlyOnceWith(request.request_id, "AllowForChat");
    expect(decided).toHaveBeenCalledOnce();

    view.rerender(
      h(AppViewApproval, { request: { ...request, can_allow_for_chat: false }, onDecided: decided }),
    );
    expect(view.container.querySelector('button[aria-label="More screenshot options"]')).toBeNull();
    expect(button("Allow")).toBeDefined();
    expect(button("Deny")).toBeDefined();
  });

  it("disables decisions while sending and shows a stale-request error", async () => {
    const fail = vi.fn();
    vi.mocked(answerAppViewPermission).mockImplementation(
      () => new Promise<null>((_, reject) => fail.mockImplementation(reject)),
    );
    view = mount(h(AppViewApproval, { request, onDecided: vi.fn() }));
    click(button("Allow"));
    expect(button("Allow").hasAttribute("disabled")).toBe(true);
    expect(button("Deny").hasAttribute("disabled")).toBe(true);
    click(button("Deny"));
    expect(answerAppViewPermission).toHaveBeenCalledExactlyOnceWith(request.request_id, "AllowOnce");
    await act(async () => {
      fail(new Error("This screenshot request has ended."));
    });
    expect(view.container.textContent).toContain("This screenshot request has ended.");
  });

  it("shows only the current run's approvals and removes them on a capture notice", async () => {
    const cache = new EntityCache();
    context.cache = cache;
    const other = { ...request, request_id: "capture-2", run_id: "run-2" };
    vi.mocked(pendingAppViews).mockResolvedValue([request, other]);
    const run = { run_id: request.run_id, status: "Running" } as AgentRun;
    view = mount(h(AppViewApprovals, { run }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(view.container.querySelectorAll(".app-view-approval")).toHaveLength(1);

    vi.mocked(pendingAppViews).mockResolvedValue([{ ...request, state: "ReadyForCapture" }, other]);
    await act(async () => {
      cache.apply([{ sequence: 1, kind: { AppViewRequested: { request_id: request.request_id } } }]);
      await Promise.resolve();
    });
    expect(view.container.querySelector(".app-view-approval")).toBeNull();
    expect(answerAppViewPermission).not.toHaveBeenCalled();
  });

  it("drops the previous run's action on navigation and reports a failed read", async () => {
    context.cache = new EntityCache();
    vi.mocked(pendingAppViews).mockResolvedValueOnce([request]);
    const run = { run_id: request.run_id, status: "Running" } as AgentRun;
    view = mount(h(AppViewApprovals, { run }));
    await act(async () => {
      await Promise.resolve();
    });
    expect(view.container.querySelector(".app-view-approval")).not.toBeNull();

    vi.mocked(pendingAppViews).mockRejectedValueOnce(new Error("Connection ended."));
    view.rerender(h(AppViewApprovals, { run: { ...run, run_id: "different-run" } }));
    expect(view.container.querySelector(".app-view-approval")).toBeNull();
    await act(async () => {
      await Promise.resolve();
    });
    expect(view.container.textContent).toContain("Connection ended.");
    expect(view.container.querySelector(".app-view-approval")).toBeNull();
    expect(answerAppViewPermission).not.toHaveBeenCalled();
  });
});

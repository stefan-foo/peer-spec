// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import { EntityCache } from "../../app/entityCache";
import { noEditing, SpecificationEditing } from "./editingStore";
import { activity, job } from "./editingFixtures";
import { pauseSummary } from "./editingModel";
import { PendingRequests } from "./PendingRequests";
import { EditingPausedNotice, QueuePausedNotice } from "./QueuePausedNotice";

describe("PendingRequests", () => {
  const first = job("first", { instruction: "Tighten the cancellation rules", queue_position: 1 });
  const second = job("second", { instruction: "Reword the retry notice", queue_position: 2 });

  it("lists the waiting requests with their place, and Edit and Remove act on the one chosen", () => {
    const onEdit = vi.fn();
    const onRemove = vi.fn();
    const view = mount(h(PendingRequests, { jobs: [first, second], busy: false, onEdit, onRemove }));
    const items = view.container.querySelectorAll("li");
    expect(items).toHaveLength(2);
    expect(items[0]?.textContent).toContain("Tighten the cancellation rules");
    expect(items[0]?.textContent).toContain("Queued · 1");

    click(query(view.container, "button[aria-label^='Edit queued request “Reword']"));
    expect(onEdit).toHaveBeenCalledWith(second);
    click(query(view.container, "button[aria-label^='Remove queued request “Tighten']"));
    expect(onRemove).toHaveBeenCalledWith(first);
    view.unmount();
  });

  it("offers no Edit without a composer to take the text, and renders nothing without requests", () => {
    const view = mount(h(PendingRequests, { jobs: [first], busy: false, onRemove: vi.fn() }));
    expect(view.container.querySelector("button[aria-label^='Edit']")).toBeNull();
    view.rerender(h(PendingRequests, { jobs: [], busy: false, onRemove: vi.fn() }));
    expect(view.container.querySelector("ul")).toBeNull();
    view.unmount();
  });
});

describe("QueuePausedNotice", () => {
  it("says why a failure paused the queue and offers separate Skip request and Skip and resume actions", () => {
    const failed = job("failed", { state: "Failed", can_retry: true });
    const summary = pauseSummary(
      activity([failed], {
        paused: true,
        pause_reason: "RequestFailed",
        blocker: { job_ids: ["failed"], kind: "NeedsAttention" },
      }),
    );
    if (summary === null) throw new Error("expected a paused queue");
    const onRetry = vi.fn();
    const onResume = vi.fn();
    const onSkip = vi.fn();
    const onShowRequest = vi.fn();
    const view = mount(
      h(QueuePausedNotice, { summary, busy: false, onRetry, onSkip, onResume, onShowRequest }),
    );
    expect(query(view.container, "[role=status]").textContent).toContain("Queue paused: a request failed");
    const buttons = Array.from(view.container.querySelectorAll("button"));
    expect(buttons.map((button) => button.textContent)).toEqual([
      "Show request",
      "Retry",
      "Skip request",
      "Skip and resume",
    ]);
    for (const button of buttons) click(button);
    expect(onShowRequest).toHaveBeenCalledWith("failed");
    expect(onRetry).toHaveBeenCalledOnce();
    expect(onResume).toHaveBeenCalledOnce();
    expect(onSkip).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("cancels only the shown blocker without resuming and disables both skip actions while busy", () => {
    const failed = job("failed", { state: "Failed", version: 7, can_retry: true });
    const another = job("another", { state: "Rejected", can_retry: true });
    const current = activity([failed, another], {
      paused: true,
      pause_reason: "RequestFailed",
      blocker: { job_ids: ["failed", "another"], kind: "NeedsAttention" },
    });
    const actions = new SpecificationEditing("spec", new EntityCache());
    const remove = vi.spyOn(actions, "remove").mockResolvedValue(true);
    const resume = vi.spyOn(actions, "resume").mockResolvedValue(true);
    const retry = vi.spyOn(actions, "retry").mockResolvedValue(true);
    const editing = { ...noEditing, activity: current, actions };
    const view = mount(h(EditingPausedNotice, { editing }));
    try {
      const buttons = [...view.container.querySelectorAll<HTMLButtonElement>("button")];
      const skip = buttons.find((button) => button.textContent === "Skip request");
      const continueQueue = buttons.find((button) => button.textContent === "Skip and resume");
      if (skip === undefined || continueQueue === undefined) throw new Error("Expected both skip choices");
      expect(skip.title).toContain("keep the queue paused");
      expect(continueQueue.title).toContain("start the next eligible request");
      click(skip);
      expect(remove).toHaveBeenCalledExactlyOnceWith(failed);
      expect(resume).not.toHaveBeenCalled();
      expect(retry).not.toHaveBeenCalled();
      click(continueQueue);
      expect(resume).toHaveBeenCalledExactlyOnceWith(true);
      view.rerender(h(EditingPausedNotice, { editing: { ...editing, busy: true } }));
      expect(skip.disabled).toBe(true);
      expect(continueQueue.disabled).toBe(true);
      click(skip);
      click(continueQueue);
      expect(remove).toHaveBeenCalledOnce();
      expect(resume).toHaveBeenCalledOnce();
    } finally {
      view.unmount();
    }
  });

  it("offers only Resume after a restart", () => {
    const summary = pauseSummary(
      activity([job("waiting", { queue_position: 1 })], { paused: true, pause_reason: "Restart" }),
    );
    if (summary === null) throw new Error("expected a paused queue");
    const view = mount(
      h(QueuePausedNotice, { summary, busy: false, onRetry: vi.fn(), onSkip: vi.fn(), onResume: vi.fn() }),
    );
    expect(Array.from(view.container.querySelectorAll("button")).map((button) => button.textContent)).toEqual(
      ["Resume"],
    );
    view.unmount();
  });
});

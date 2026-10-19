// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount } from "../../components/mountForTest";
import { EntityCache } from "../../app/entityCache";
import { noEditing, SpecificationEditing } from "./editingStore";
import { activity, job } from "./editingFixtures";
import { EditingPausedNotice } from "./QueuePausedNotice";

describe("EditingPausedNotice", () => {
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
});

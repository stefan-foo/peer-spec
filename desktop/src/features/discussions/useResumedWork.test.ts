// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { EditingActivity } from "../../generated/bindings";
import { activity, job } from "../editing/editingFixtures";
import { useResumedWork } from "./useResumedWork";

function Probe({
  id = "chat",
  shown = true,
  current,
  workingRunId = null,
  reveal,
}: {
  id?: string;
  shown?: boolean;
  current: EditingActivity | null;
  workingRunId?: string | null;
  reveal: () => void;
}) {
  useResumedWork(id, shown, current, workingRunId, reveal);
  return null;
}

describe("revealing resumed work", () => {
  it("follows resumed work from admission through streaming without repeated scroll requests", () => {
    const reveal = vi.fn();
    const queued = job("request", { conversation_id: "chat", state: "Queued" });
    const paused = activity([queued], { paused: true });
    const view = mount(h(Probe, { current: paused, reveal }));
    expect(reveal).not.toHaveBeenCalled();
    view.rerender(h(Probe, { current: activity([queued]), reveal }));
    expect(reveal).not.toHaveBeenCalled();
    // The dispatcher has claimed the job, but has not admitted its provider run yet.
    view.rerender(h(Probe, { current: activity([job("request", { ...queued, state: "Running" })]), reveal }));
    expect(reveal).not.toHaveBeenCalled();
    view.rerender(
      h(Probe, {
        current: activity([
          job("request", { ...queued, state: "Running", run: { ...queued.run, status: "Running" } }),
        ]),
        workingRunId: "request",
        reveal,
      }),
    );
    expect(reveal).toHaveBeenCalledOnce();
    view.rerender(h(Probe, { current: activity([queued]), workingRunId: "request", reveal }));
    expect(reveal).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("reveals work when dispatch already started before the resume snapshot arrived", () => {
    const reveal = vi.fn();
    const queued = job("request", { conversation_id: "chat" });
    const view = mount(h(Probe, { current: activity([queued], { paused: true }), reveal }));
    view.rerender(
      h(Probe, {
        current: activity([
          job("request", { ...queued, state: "Running", run: { ...queued.run, status: "Preparing" } }),
        ]),
        workingRunId: "request",
        reveal,
      }),
    );
    expect(reveal).toHaveBeenCalledOnce();
    view.unmount();
  });

  it.each(["other chat", "hidden", "navigation", "empty", "settled"])(
    "preserves the reading position for %s",
    (situation) => {
      const reveal = vi.fn();
      const queued = job("request", {
        conversation_id: situation === "other chat" ? "other" : "chat",
        state: "Queued",
      });
      const view = mount(h(Probe, { current: activity([queued], { paused: true }), reveal }));
      view.rerender(h(Probe, { current: activity([queued]), reveal }));
      const jobs =
        situation === "empty"
          ? []
          : situation === "settled"
            ? [job("request", { ...queued, state: "NoChanges", run: { ...queued.run, status: "Completed" } })]
            : [
                job("request", {
                  ...queued,
                  conversation_id: situation === "navigation" ? "new-chat" : queued.conversation_id,
                  state: "Running",
                  run: { ...queued.run, status: "Running" },
                }),
              ];
      view.rerender(
        h(Probe, {
          id: situation === "navigation" ? "new-chat" : "chat",
          shown: situation !== "hidden",
          current: activity(jobs),
          workingRunId: "request",
          reveal,
        }),
      );
      expect(reveal).not.toHaveBeenCalled();
      // A reveal cancelled while hidden or navigating must not return with a later stream update.
      view.rerender(
        h(Probe, {
          id: situation === "navigation" ? "new-chat" : "chat",
          current: activity(jobs),
          workingRunId: "request",
          reveal,
        }),
      );
      expect(reveal).not.toHaveBeenCalled();
      view.unmount();
    },
  );
});

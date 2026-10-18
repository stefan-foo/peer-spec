// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { AgentRun } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { AgentRunArea } from "./AgentRunArea";

const runAppCommand = vi.hoisted(() => vi.fn());
vi.mock("../../app/appCommands", () => ({ runAppCommand }));
vi.mock("./QuestionSessions", () => ({ useQuestionSessions: () => ({ sessions: [], failure: null }) }));

const run: AgentRun = {
  run_id: "run-1",
  conversation_id: "discussion-1",
  specification_id: "spec-1",
  captured_message_version: 1,
  context_id: "context-1",
  status: "Stopped",
  requested_model: { provider: "codex", model_id: "example-model" },
  requested_reasoning_effort: "high",
  effective_model: null,
  effective_reasoning_effort: null,
  provisional_text: "",
  error: null,
  question_request: null,
  capture: "Pending",
};

// No pending actions or questions: the run's presentation does not call the composer session.
const snapshot = {
  state: null,
  pendingAction: null,
  stopFailure: null,
  runFailureActionFailure: null,
  stopping: false,
} as ComposerSnapshot;

describe("composer run area", () => {
  it("keeps Show activity available without instructions or run details above the composer", () => {
    const show = vi.fn();
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        readFailure: null,
        run: { ...run, status: "Completed" },
        activityAction: h("button", { onClick: show }, "Show activity"),
      }),
    );
    expect([...view.container.querySelectorAll("button")].map((button) => button.textContent)).toEqual([
      "Show activity",
    ]);
    click(query(view.container, "button"));
    expect(show).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("adds no caption, instructions or info button for a completed reply", () => {
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        readFailure: null,
        run: { ...run, status: "Completed" },
      }),
    );
    expect(view.container.textContent).toBe("");
    expect(view.container.querySelector("button")).toBeNull();
    view.unmount();
  });

  it("leaves the running indicator to the transcript", () => {
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        readFailure: null,
        run: { ...run, status: "Running" },
      }),
    );
    expect(view.container.querySelector(".agent-run-line")).toBeNull();
    view.unmount();
  });

  it("leaves the active streamed response to the transcript instead of the composer", () => {
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        run: { ...run, status: "Running", provisional_text: "I’ll inspect the workspace." },
        readFailure: null,
      }),
    );
    expect(view.container.querySelector(".agent-run-provisional")).toBeNull();
    expect(view.container.textContent).not.toContain("I’ll inspect the workspace.");
    view.rerender(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        run: { ...run, status: "Stopped", provisional_text: "Partial response retained." },
        readFailure: null,
      }),
    );
    expect(query(view.container, ".agent-run-provisional").textContent).toBe("Partial response retained.");
    // The core's in-progress placeholder is not something the agent wrote: an ended run never shows it.
    for (const status of ["Stopped", "Interrupted", "Failed"] as const) {
      view.rerender(
        h(AgentRunArea, {
          session: {} as ComposerSession,
          snapshot,
          run: { ...run, status, provisional_text: "Preparing response and suggested changes…" },
          readFailure: null,
        }),
      );
      expect(view.container.querySelector(".agent-run-provisional")).toBeNull();
    }
    view.unmount();
  });

  it("leaves a failed run to its transcript work line, without redundant composer details", () => {
    const failure = "Codex could not authenticate. Sign in to Codex again, then retry.";
    for (const status of ["Failed", "Interrupted"] as const) {
      const view = mount(
        h(AgentRunArea, {
          session: {} as ComposerSession,
          snapshot,
          run: { ...run, status, error: failure },
          readFailure: null,
        }),
      );
      expect(view.container.textContent).not.toContain(failure);
      expect(view.container.querySelector(".agent-work-line")).toBeNull();
      expect(view.container.querySelector('[role="alert"]')).toBeNull();
      expect(view.container.querySelector(".agent-run-model")).toBeNull();
      expect(view.container.querySelector(".agent-run-status")).toBeNull();
      expect(view.container.querySelector("button")).toBeNull();
      view.unmount();
    }
  });
});

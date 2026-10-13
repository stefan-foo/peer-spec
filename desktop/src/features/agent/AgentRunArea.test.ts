// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { AgentRun, RunContainmentView } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { AgentRunArea } from "./AgentRunArea";

const containment = vi.hoisted(
  () =>
    ({
      provider: "Codex",
      operating_system: "Macos",
      policy_version: 1,
      probe_version: 1,
      weakest_label: "NotSandboxed",
      properties: [],
      integrations: [],
    }) satisfies RunContainmentView,
);

vi.mock("./useRunData", () => ({
  useRunContainment: () => ({ containment, failure: null }),
  useRunOutcome: () => ({ outcome: null }),
}));
vi.mock("./QuestionSessions", () => ({ useQuestionSessions: () => ({ sessions: [], failure: null }) }));
vi.mock("./WorkLine", () => ({ WorkLine: () => null }));

const run: AgentRun = {
  run_id: "run-1",
  conversation_id: "discussion-1",
  specification_id: "spec-1",
  captured_message_version: 1,
  context_id: "context-1",
  status: "Stopped",
  requested_model: { provider: "Codex", model_id: "example-model" },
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
  steering: null,
  stopFailure: null,
  stopping: false,
} as ComposerSnapshot;

describe("AgentRunArea details", () => {
  it("keeps the model details behind an accessible icon instead of a persistent text label", () => {
    const view = mount(h(AgentRunArea, { session: {} as ComposerSession, snapshot, run, readFailure: null }));
    const button = query(view.container, 'button[aria-label="Run details"]');
    expect(button.textContent).toBe("");
    expect(view.container.textContent).not.toContain("Run details");
    expect(view.container.textContent).not.toContain("Not sandboxed");
    expect(view.container.querySelector(".agent-run-details")).toBeNull();
    click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(view.container.querySelector(".agent-run-details")?.textContent).toContain("example-model");
    expect(view.container.querySelector(".agent-run-details")?.textContent).toContain("Not sandboxed");
    click(button);
    expect(view.container.querySelector(".agent-run-details")).toBeNull();
    view.unmount();
  });
});

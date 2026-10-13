// @vitest-environment happy-dom
import { createElement as h } from "react";
import { act } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { AgentRun, RunContainmentView } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { AgentRunArea } from "./AgentRunArea";

const runAppCommand = vi.hoisted(() => vi.fn());
vi.mock("../../app/appCommands", () => ({ runAppCommand }));

const containment = vi.hoisted(
  () =>
    ({
      provider: "Codex",
      operating_system: "Macos",
      policy_version: 1,
      probe_version: 1,
      weakest_label: "NotSandboxed",
      properties: [
        {
          tool_class: "ShellCommands",
          property: "NoNetwork",
          enforcement: "Partial",
          residual_risk: "LoopbackReachable",
          probed: true,
        },
      ],
      integrations: [{ integration: "McpServers", state: "Enabled", enforcement: "NotSandboxed" }],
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
  it("shows containment on hover and never expands an inline details panel", () => {
    vi.useFakeTimers();
    const view = mount(h(AgentRunArea, { session: {} as ComposerSession, snapshot, run, readFailure: null }));
    const button = query(view.container, 'button[aria-label="Run details"]');
    expect(button.textContent).toBe("");
    expect(button.hasAttribute("aria-expanded")).toBe(false);
    expect(view.container.querySelector(".agent-run-details")).toBeNull();
    act(() => {
      button.dispatchEvent(new Event("pointerenter"));
      vi.advanceTimersByTime(500);
    });
    const tooltip = query(document.body, '[role="tooltip"]');
    expect(tooltip.textContent).toContain("example-model");
    expect(tooltip.textContent).toContain("Not sandboxed");
    expect(tooltip.textContent).toContain("policy 1 · probe 1");
    expect(tooltip.textContent).toContain("Shell commands / No network for commands: Partial (checked)");
    expect(tooltip.textContent).toContain("MCP servers: On · Not sandboxed");
    expect(tooltip.textContent).toContain("127.0.0.1");
    click(button);
    expect(view.container.querySelector(".agent-run-details")).toBeNull();
    view.unmount();
    vi.useRealTimers();
  });

  it("puts the active status before the work that scrolls beneath it", () => {
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        run: { ...run, status: "Running" },
        readFailure: null,
      }),
    );
    expect(query(view.container, ".agent-run-area").firstElementChild?.className).toBe("agent-run-line");
    expect(query(view.container, ".agent-run-line[data-active]").textContent).toContain(
      "The agent is working",
    );
    view.unmount();
  });

  it("keeps the provider’s reason and offers settings without retrying the failed run", () => {
    const failure = "Codex could not authenticate. Sign in to Codex again, then retry.";
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        run: { ...run, status: "Failed", error: failure },
        readFailure: null,
      }),
    );
    expect(query(view.container, '[role="alert"]').textContent).toContain(failure);
    const button = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Open settings",
    );
    if (button === undefined) throw new Error("Missing setup action");
    click(button);
    expect(runAppCommand).toHaveBeenCalledExactlyOnceWith("open_settings");
    view.unmount();
  });
});

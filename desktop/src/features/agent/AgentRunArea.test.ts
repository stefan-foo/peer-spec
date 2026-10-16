// @vitest-environment happy-dom
import { createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { AgentRun, AgentRunInput, RunContainmentView } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { AgentRunArea } from "./AgentRunArea";

const runAppCommand = vi.hoisted(() => vi.fn());
const runInput = vi.hoisted(() => ({ input: null as AgentRunInput | null, failure: null }));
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
  useRunInput: () => runInput,
}));
vi.mock("./QuestionSessions", () => ({ useQuestionSessions: () => ({ sessions: [], failure: null }) }));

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
  stopFailure: null,
  runFailureActionFailure: null,
  stopping: false,
} as ComposerSnapshot;

beforeEach(() => {
  runInput.input = null;
});

describe("AgentRunArea details", () => {
  it("groups Show activity with Instructions sent and Run details, even before a run is read", () => {
    runInput.input = {
      instructions: { text: "Instructions", bytes: 12 },
      prompt: { text: "Prompt", bytes: 6 },
      entries: [],
      output_schema: { text: "{}", bytes: 2 },
    };
    const show = vi.fn();
    const activityAction = h("button", { onClick: show }, "Show activity");
    const props = { session: {} as ComposerSession, snapshot, readFailure: null, activityAction };
    const view = mount(h(AgentRunArea, { ...props, run: { ...run, status: "Completed" } }));
    const line = query(view.container, ".agent-run-line");
    expect(
      [...line.querySelectorAll("button")].map(
        (button) => button.getAttribute("aria-label") ?? button.textContent,
      ),
    ).toEqual(["Show activity", "Instructions sent", "Run details"]);
    click(query(line, "button"));
    expect(show).toHaveBeenCalledOnce();
    view.rerender(h(AgentRunArea, { ...props, run: null }));
    expect(query(view.container, ".agent-run-line").textContent).toBe("Show activity");
    view.unmount();
  });
  it("opens containment from Run details, and a completed run states no status of its own", () => {
    const view = mount(
      h(AgentRunArea, {
        session: {} as ComposerSession,
        snapshot,
        run: { ...run, status: "Completed" },
        readFailure: null,
      }),
    );
    expect(query(view.container, ".agent-run-line").textContent).not.toContain("Completed");
    expect(view.container.querySelector(".agent-run-model")).toBeNull();
    const button = query(view.container, 'button[aria-label="Run details"]');
    expect(button.getAttribute("aria-expanded")).toBe("false");
    click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    const details = query(view.container, ".ps-info-popover");
    expect(details.textContent).toContain("example-model");
    expect(details.textContent).toContain("Not sandboxed");
    expect(details.textContent).toContain("policy 1 · probe 1");
    expect(details.textContent).toContain("Shell commands / No network for commands: Partial (checked)");
    expect(details.textContent).toContain("MCP servers: On · Not sandboxed");
    expect(details.textContent).toContain("127.0.0.1");
    view.unmount();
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
    // The transcript's "Cooking…" line says the turn runs; the composer repeats nothing.
    expect(query(view.container, ".agent-run-line[data-active]").textContent).not.toContain("working");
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

  it("leaves a failed run to its transcript work line, keeping only the run's details", () => {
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
      expect(
        query(view.container, ".agent-run-line").querySelector('button[aria-label="Run details"]'),
      ).not.toBeNull();
      view.unmount();
    }
  });
});

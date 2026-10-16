// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type { AgentRun, ConversationRunWorkSteps, Message } from "../../generated/bindings";
import { conversationWorkSteps } from "../../ipc/agentRuns";
import { useTranscriptWork } from "./useTranscriptWork";

const reads = vi.hoisted(() => ({ run: null as AgentRun | null, failure: null as string | null }));
vi.mock("../../ipc/agentRuns", () => ({ conversationWorkSteps: vi.fn() }));
vi.mock("../agent/useRunData", () => ({
  useAgentRun: (id: string | null) => ({
    run: reads.run?.run_id === id ? reads.run : null,
    failure: id === null ? null : reads.failure,
  }),
}));
const cache = {
  subscribe: () => () => undefined,
  observeNotices: () => () => undefined,
};
vi.mock("../../app/workbenchData", () => ({ useWorkbenchData: () => ({ ready: true, cache }) }));

const steps = [
  {
    kind: "ReasoningSummary" as const,
    label: "Thinking",
    detail: "Checking the workspace.",
    started_at: "2026-10-16T10:00:00Z",
    ended_at: "2026-10-16T10:00:01Z",
  },
];
const batch: ConversationRunWorkSteps = {
  run_id: "r1",
  status: "Running",
  steps,
  reasoning_effort: "high",
};
const run: AgentRun = {
  run_id: "r1",
  conversation_id: "c1",
  specification_id: "s1",
  captured_message_version: 1,
  context_id: "context-1",
  status: "Running",
  requested_model: { provider: "Codex", model_id: "fixture" },
  requested_reasoning_effort: "high",
  effective_model: null,
  effective_reasoning_effort: null,
  provisional_text: "I’ll read the workspace.",
  error: null,
  question_request: null,
  capture: "Pending",
};
const noMessages: Message[] = [];
function Probe({ id = "c1", messages = noMessages }: { id?: string; messages?: Message[] }) {
  const state = useTranscriptWork(id, messages);
  return h(
    "pre",
    null,
    JSON.stringify(
      state === null ? null : { ...state, work: [...state.work], reasoning: [...state.reasoning] },
    ),
  );
}
async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  reads.run = run;
  reads.failure = null;
  vi.mocked(conversationWorkSteps).mockReset().mockResolvedValue([batch]);
});

describe("transcript work and streamed activity", () => {
  it("attaches live interim text to its own turn and replaces it with the completed answer's steps", async () => {
    const view = mount(h(Probe));
    await settle();
    expect(view.container.textContent).toContain('"interim":"I’ll read the workspace."');
    reads.run = { ...run, provisional_text: "I found the relevant rule." };
    view.rerender(h(Probe));
    expect(view.container.textContent).toContain('"interim":"I found the relevant rule."');
    reads.run = { ...run, status: "Completed" };
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Completed" }]);
    const answer: Message = {
      id: "r1",
      conversation_id: "c1",
      ordinal: 2,
      version: 1,
      body: "The relevant rule.",
      html: "<p>The relevant rule.</p>",
      actor: "codex:fixture",
      author: { Provider: { provider: "codex", model: "fixture" } },
      person: { id: "self", label: "", is_self: true, pin: null },
      sync: "Committed",
      addressed: null,
      agent_request: null,
      replies_to: null,
      recorded_at: "2026-10-16T10:00:02Z",
    };
    view.rerender(h(Probe, { messages: [answer] }));
    await settle();
    expect(view.container.textContent).toContain('"working":null');
    expect(view.container.textContent).not.toContain("I found the relevant rule.");
    const state = JSON.parse(view.container.textContent) as {
      work: [string, { active: boolean; steps: { detail: string }[] }][];
      reasoning: [string, string][];
    };
    expect(state.work).toMatchObject([
      ["r1", { active: false, steps: [{ detail: "Checking the workspace." }] }],
    ]);
    expect(state.reasoning).toEqual([["r1", "high"]]);
    view.unmount();
  });

  it("does not leak a previous discussion's streaming text while another one loads", async () => {
    const view = mount(h(Probe));
    await settle();
    vi.mocked(conversationWorkSteps).mockReturnValue(new Promise(() => undefined));
    view.rerender(h(Probe, { id: "c2" }));
    expect(view.container.textContent).toBe("null");
    view.unmount();
  });

  it("reports a failed stream read when no run snapshot is available", async () => {
    reads.run = null;
    reads.failure = "The run could not be read";
    const view = mount(h(Probe));
    await settle();
    expect(view.container.textContent).toContain('"failure":"The run could not be read"');
    view.unmount();
  });

  it("keeps the last streamed text visible while reporting a failed refresh", async () => {
    const view = mount(h(Probe));
    await settle();
    reads.failure = "The run refresh failed";
    view.rerender(h(Probe));
    expect(view.container.textContent).toContain('"interim":"I’ll read the workspace."');
    expect(view.container.textContent).toContain('"failure":"The run refresh failed"');
    view.unmount();
  });
});

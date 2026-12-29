// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import { EntityCache } from "../../app/entityCache";
import type { AgentRun, CompanionState, ConversationRunWorkSteps, Message } from "../../generated/bindings";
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
const cache = new EntityCache();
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
  requested_model: { provider: "codex", model_id: "fixture" },
  requested_reasoning_effort: "high",
  effective_model: null,
  effective_reasoning_effort: null,
  provisional_text: "I’ll read the workspace.",
  error: null,
  question_request: null,
  capture: "Pending",
};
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
  suggested_replies: [],
  attachments: [],
  design_pictures: [],
  second_agent: false,
  excerpt_replies: [],
  viewer_contexts: [],
  side_chats: [],
  recorded_at: "2026-10-16T10:00:02Z",
};
const noMessages: Message[] = [];
function Probe({
  id = "c1",
  messages = noMessages,
  activeRunId = null,
  latestRunId = null,
  second = null,
}: {
  id?: string;
  messages?: Message[];
  activeRunId?: string | null;
  latestRunId?: string | null;
  second?: CompanionState | null;
}) {
  const state = useTranscriptWork(id, messages, activeRunId, latestRunId, second);
  return h(
    "pre",
    null,
    JSON.stringify(
      state === null
        ? null
        : {
            ...state,
            work: [...state.work],
            reasoning: [...state.reasoning],
            steeredMessages: [...state.steeredMessages],
            questionAnswers: [...state.questionAnswers],
          },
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
  it("retains steering positions and question answers independently of the run's reply", async () => {
    const questions = [{ header: "Scope", question: "Which files?", answers: ["README.md"] }];
    vi.mocked(conversationWorkSteps).mockResolvedValue([
      {
        ...batch,
        status: "Completed",
        steered_messages: ["steer-1"],
        question_answers: [{ message_id: "answers-1", questions }],
      },
    ]);
    const view = mount(h(Probe, { messages: [answer] }));
    await settle();
    const state = JSON.parse(view.container.textContent) as {
      questionAnswers: unknown;
      steeredMessages: unknown;
    };
    expect(state.questionAnswers).toEqual([["answers-1", questions]]);
    expect(state.steeredMessages).toEqual([["r1", ["steer-1"]]]);
    view.unmount();
  });

  it("follows an admitted Preparing turn before a work batch or first step arrives", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([]);
    const view = mount(h(Probe));
    await settle();
    vi.mocked(conversationWorkSteps).mockReturnValue(new Promise(() => undefined));
    reads.run = { ...run, status: "Preparing", provisional_text: "" };

    view.rerender(h(Probe, { activeRunId: "r1" }));

    const state = JSON.parse(view.container.textContent) as { working: unknown };
    expect(state.working).toMatchObject({
      runId: "r1",
      work: { active: true, visible: true, startedAt: null, elapsed: null, steps: [], interim: null },
    });
    view.unmount();
  });

  it("attaches live interim text to its own turn and replaces it with the completed answer's steps", async () => {
    const view = mount(h(Probe));
    await settle();
    expect(view.container.textContent).toContain('"interim":"I’ll read the workspace."');
    reads.run = { ...run, provisional_text: "I found the relevant rule." };
    view.rerender(h(Probe));
    expect(view.container.textContent).toContain('"interim":"I found the relevant rule."');
    reads.run = { ...run, status: "Completed" };
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Completed" }]);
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
    vi.mocked(conversationWorkSteps).mockRejectedValue(new Error("The work history refresh failed"));
    act(() => {
      cache.apply([{ sequence: 3, kind: { RunChanged: { run_id: "r1", version: 3 } } }]);
    });
    await settle();
    const retained = JSON.parse(view.container.textContent) as typeof state;
    expect(retained.work).toEqual(state.work);
    expect(retained.reasoning).toEqual(state.reasoning);
    expect(view.container.textContent).toContain("The work history refresh failed");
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

  it("keeps the previous message until the steps that hold it arrive", async () => {
    const place = (id: string, position: number) => ({ id, position, html: null });
    reads.run = { ...run, provisional_text: "First message", provisional_step: place("m1", 0) };
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, steps: [] }]);
    const view = mount(h(Probe));
    await settle();
    expect(view.container.textContent).toContain('"interim":"First message"');
    reads.run = { ...run, provisional_text: "Second message", provisional_step: place("m2", 1) };
    view.rerender(h(Probe));
    expect(view.container.textContent).toContain('"interim":"First message"');
    vi.mocked(conversationWorkSteps).mockResolvedValue([batch]);
    act(() => {
      cache.apply([{ sequence: 1, kind: { RunChanged: { run_id: "r1", version: 1 } } }]);
    });
    await settle();
    expect(view.container.textContent).toContain('"interim":"Second message"');
  });

  it("keeps admitted progress and reported steps when a batch refresh fails", async () => {
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();
    vi.mocked(conversationWorkSteps).mockRejectedValue(new Error("The work batch failed"));
    reads.run = { ...run, provisional_text: "The latest stream still arrives." };
    act(() => {
      cache.apply([{ sequence: 1, kind: { RunChanged: { run_id: "r1", version: 1 } } }]);
    });
    await settle();

    expect(view.container.textContent).toContain('"interim":"The latest stream still arrives."');
    expect(view.container.textContent).toContain("Checking the workspace.");
    expect(view.container.textContent).toContain("The work batch failed");
    view.unmount();
  });

  it("refreshes work for an admitted run absent from the previous batch", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([]);
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();
    expect(view.container.textContent).not.toContain("Checking the workspace.");
    vi.mocked(conversationWorkSteps).mockResolvedValue([batch]);

    act(() => {
      cache.apply([{ sequence: 2, kind: { RunChanged: { run_id: "r1", version: 2 } } }]);
    });
    await settle();

    expect(view.container.textContent).toContain("Checking the workspace.");
    view.unmount();
  });

  it("shows admitted progress on a first batch failure without inventing evidence", async () => {
    vi.mocked(conversationWorkSteps).mockRejectedValue(new Error("Evidence unavailable"));
    reads.run = { ...run, status: "Preparing", provisional_text: "Starting the turn." };
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();

    expect(view.container.textContent).toContain('"interim":"Starting the turn."');
    expect(view.container.textContent).toContain('"startingProvider":"codex"');
    expect(view.container.textContent).toContain('"startedAt":null');
    expect(view.container.textContent).toContain("Evidence unavailable");
    view.unmount();
  });

  it("retains completed work until the posted answer arrives without showing final text twice", async () => {
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();
    reads.run = { ...run, status: "Completed", provisional_text: "The final answer." };
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Completed" }]);

    view.rerender(h(Probe));
    await settle();

    const state = JSON.parse(view.container.textContent) as { working: unknown };
    expect(state.working).toMatchObject({ runId: "r1", work: { active: false, interim: null } });
    expect(view.container.textContent).not.toContain("The final answer.");
    view.rerender(h(Probe, { messages: [answer] }));
    await settle();
    expect(view.container.textContent).toContain('"working":null');
    expect(view.container.textContent).toContain("Checking the workspace.");
    view.unmount();
  });

  it("turns stale Cooking into the failed state when the run failed before its batch caught up", async () => {
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();
    reads.run = { ...run, status: "Failed", error: "The provider stopped" };

    view.rerender(h(Probe, { activeRunId: "r1" }));

    const state = JSON.parse(view.container.textContent) as { working: unknown };
    expect(state.working).toMatchObject({
      runId: "r1",
      work: { active: false, failure: "The provider stopped", open: true, interim: null },
    });
    expect(view.container.textContent).not.toContain("I’ll read the workspace.");
    view.unmount();
  });

  it.each(["Failed", "Interrupted", "Stopped", "Completed"] as const)(
    "replaces a retained Starting line when the work batch records %s",
    async (status) => {
      reads.run = { ...run, status: "Preparing", provisional_text: "" };
      const view = mount(h(Probe, { activeRunId: "r1", latestRunId: "r1" }));
      try {
        await settle();
        reads.failure = "The run refresh failed";
        vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status }]);
        view.rerender(h(Probe, { latestRunId: "r1" }));
        await settle();
        const state = JSON.parse(view.container.textContent) as { working: unknown; failure: string };
        expect(state.working).toMatchObject({ status, work: { active: false, starting: false } });
        expect(state.failure).toBe("The run refresh failed");
        if (status === "Failed" || status === "Interrupted") {
          expect(state.working).toMatchObject({ work: { failure: "Run details are unavailable." } });
          reads.run = { ...run, status, error: "Provider connection lost" };
          reads.failure = null;
          view.rerender(h(Probe, { latestRunId: "r1" }));
          expect(view.container.textContent).toContain("Provider connection lost");
        }
      } finally {
        view.unmount();
      }
    },
  );

  it("lets a newer run supersede the failure of the turn it followed", async () => {
    const view = mount(h(Probe, { activeRunId: "r1", latestRunId: "r1" }));
    await settle();
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Failed" }]);
    reads.run = { ...run, status: "Failed", error: "The provider stopped" };
    view.rerender(h(Probe, { latestRunId: "r1" }));
    await settle();
    expect(view.container.textContent).toContain("The provider stopped");

    // A retry or a follow-up is the discussion's newest run now; it was admitted and ended.
    view.rerender(h(Probe, { latestRunId: "r2" }));
    await settle();
    expect(view.container.textContent).toContain('"working":null');
    view.unmount();
  });

  it("shows the retried turn as soon as its live run reports progress while the work batch lags", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Failed" }]);
    reads.run = { ...run, status: "Failed", error: "The provider stopped" };
    const view = mount(h(Probe, { latestRunId: "r1" }));
    await settle();
    expect(view.container.textContent).toContain("The provider stopped");

    vi.mocked(conversationWorkSteps).mockReturnValue(new Promise(() => undefined));
    reads.run = { ...run, run_id: "retry", status: "Queued", provisional_text: "" };
    view.rerender(h(Probe, { latestRunId: "retry" }));
    expect(view.container.textContent).toContain('"working":null');
    act(() => {
      cache.apply([{ sequence: 4, kind: { RunChanged: { run_id: "retry", version: 2 } } }]);
    });
    await settle();
    expect(vi.mocked(conversationWorkSteps).mock.lastCall).toEqual(["c1"]);
    reads.run = { ...run, run_id: "retry", status: "Preparing", provisional_text: "" };
    view.rerender(h(Probe, { latestRunId: "retry" }));
    expect(view.container.textContent).toContain('"starting":true');
    reads.run = { ...run, run_id: "retry", provisional_text: "Reading on the retry." };
    view.rerender(h(Probe, { latestRunId: "retry" }));
    const state = JSON.parse(view.container.textContent) as { working: unknown };
    expect(state.working).toMatchObject({
      runId: "retry",
      work: { active: true, failure: null, interim: "Reading on the retry." },
    });
    expect(view.container.textContent).not.toContain("The provider stopped");
    view.unmount();
  });

  it("follows the newest run after a restart only to show its failure", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Failed" }]);
    reads.run = { ...run, status: "Failed", error: "The provider stopped" };
    const view = mount(h(Probe, { latestRunId: "r1" }));
    await settle();
    const failed = JSON.parse(view.container.textContent) as { working: unknown };
    expect(failed.working).toMatchObject({ runId: "r1", work: { failure: "The provider stopped" } });

    reads.run = { ...run, status: "Completed", error: null };
    view.rerender(h(Probe, { latestRunId: "r1" }));
    expect(view.container.textContent).toContain('"working":null');
    view.unmount();
  });

  it("follows the replacement when the last work batch still calls the dismissed turn active", async () => {
    const view = mount(h(Probe, { activeRunId: "r1", latestRunId: "r1" }));
    await settle();
    vi.mocked(conversationWorkSteps).mockReturnValue(new Promise(() => undefined));
    reads.run = { ...run, run_id: "replacement", provisional_text: "Continuing the conversation." };
    view.rerender(h(Probe, { latestRunId: "replacement" }));
    expect(view.container.textContent).toContain("Continuing the conversation.");
    view.unmount();
  });

  it("does not show a previous discussion's admitted stream when navigating during a failed read", async () => {
    vi.mocked(conversationWorkSteps).mockRejectedValue(new Error("Evidence unavailable"));
    const view = mount(h(Probe, { activeRunId: "r1" }));
    await settle();
    view.rerender(h(Probe, { id: "c2", activeRunId: "r2" }));
    expect(view.container.textContent).not.toContain("I’ll read the workspace.");
    await settle();
    expect(view.container.textContent).not.toContain("I’ll read the workspace.");
    reads.run = { ...run, run_id: "r2", conversation_id: "c1", provisional_text: "Wrong discussion." };
    view.rerender(h(Probe, { id: "c2", activeRunId: "r2" }));
    expect(view.container.textContent).not.toContain("Wrong discussion.");
    view.unmount();
  });
});

describe("the second agent's work", () => {
  const second: CompanionState = {
    companion: { model: { provider: "claude", model_id: "opus" }, reasoning_effort: "high" },
    may_add: true,
    providers: ["codex", "claude"],
    working_run_id: "r1",
    answering: false,
    failed_run: null,
    can_continue: false,
  };
  const secondBatch: ConversationRunWorkSteps = { ...batch, by_second_agent: true };
  beforeEach(() => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([secondBatch]);
  });
  const shown = (view: ReturnType<typeof mount>) =>
    JSON.parse(view.container.textContent) as Record<
      "working" | "secondWorking" | "secondFailed",
      { runId: string } | null
    >;

  it("is never taken for the main agent's, and a silent reading leaves nothing", async () => {
    const view = mount(h(Probe, { second }));
    await settle();
    expect(shown(view)).toMatchObject({ working: null, secondWorking: { runId: "r1" } });
    vi.mocked(conversationWorkSteps).mockResolvedValue([]);
    reads.run = { ...run, status: "Completed" };
    view.rerender(h(Probe, { second: { ...second, working_run_id: null } }));
    await settle();
    expect(shown(view)).toMatchObject({ working: null, secondWorking: null, secondFailed: null });
    view.unmount();
  });

  it("is told apart before the snapshot names it, and while it ends after its removal", async () => {
    const view = mount(h(Probe, {}));
    await settle();
    expect(shown(view).working).toBeNull();
    view.rerender(h(Probe, { second: { ...second, companion: null, working_run_id: null }, messages: [] }));
    await settle();
    expect(shown(view).working).toBeNull();
    view.unmount();
  });

  it("does not hide a turn of the main agent the snapshot does not name yet", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...secondBatch, run_id: "r2" }, batch]);
    const view = mount(h(Probe, { second: { ...second, working_run_id: "r2" } }));
    await settle();
    expect(shown(view)).toMatchObject({ working: { runId: "r1" }, secondWorking: { runId: "r2" } });
    view.unmount();
  });

  it("shows its failed answer to the person", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...secondBatch, status: "Failed" }]);
    reads.run = { ...run, status: "Failed", error: "Out of credit", context_refused: true };
    const view = mount(
      h(Probe, {
        second: { ...second, working_run_id: null, failed_run: { run_id: "r1", can_retry: true } },
      }),
    );
    await settle();
    expect(shown(view)).toMatchObject({
      working: null,
      secondFailed: { runId: "r1", contextRefused: false },
    });
    view.unmount();
  });

  it("shows its failed reading, which the work steps leave out", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([]);
    reads.run = { ...run, status: "Failed", error: "Out of credit" };
    const failed = { ...second, working_run_id: null, failed_run: { run_id: "r1", can_retry: false } };
    const view = mount(h(Probe, { latestRunId: "r0", second: failed }));
    await settle();
    expect(shown(view)).toMatchObject({ working: null, secondFailed: { runId: "r1" } });
    view.unmount();
  });

  it("shows the main agent's failed automatic answer once, as the main agent's", async () => {
    vi.mocked(conversationWorkSteps).mockResolvedValue([{ ...batch, status: "Failed" }]);
    reads.run = { ...run, status: "Failed", error: "Out of credit" };
    const failed = { ...second, working_run_id: null, failed_run: { run_id: "r1", can_retry: false } };
    const view = mount(h(Probe, { latestRunId: "r1", second: failed }));
    await settle();
    expect(shown(view)).toMatchObject({ working: { runId: "r1" }, secondFailed: null });
    view.unmount();
  });
});

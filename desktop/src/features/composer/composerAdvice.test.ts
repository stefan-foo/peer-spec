import { describe, expect, it } from "vitest";

import type { ComposerState, Draft, Message } from "../../generated/bindings";
import type { ComposerSnapshot } from "./composerSession";
import {
  canSteerNow,
  canResumeConversation,
  hasComposerActiveRun,
  modeLabel,
  offeredModes,
  placeholderFor,
  sendAdvice,
  sendUnavailableMessage,
} from "./composerAdvice";

const draft = (conversationId: string | null): Draft => ({
  composer_preferences: { mode: "comment", model: null },
  scope: "Global",
  id: "d1",
  specification_id: "s1",
  project_id: null,
  conversation_id: conversationId,
  revision: 1,
  title: "",
  body: "",
});

const readyState: ComposerState = {
  mode: "ask",
  editing_action: "Agent",
  next_submission_queued: false,
  waiting_job_id: null,
  selection: { model: { provider: "Codex", model_id: "m" }, reasoning_effort: "high" },
  send_unavailable: null,
  agent_mode_available: true,
  turn_run_id: null,
};

/** The core's answer while the discussion's own turn `r1` runs. */
const duringTurn: ComposerState = { ...readyState, turn_run_id: "r1" };
/** One session: the worker runs the discussion's job `w1`; an Agent message would be new work. */
const duringWorkerTurn: ComposerState = {
  ...readyState,
  editing_action: "SubmitWork",
  next_submission_queued: true,
  turn_run_id: "w1",
};

function snapshot(overrides: Partial<ComposerSnapshot>): ComposerSnapshot {
  return {
    loaded: true,
    draft: draft("c1"),
    projection: { text: "hello", mentions: [] },
    mode: "ask",
    model: null,
    state: readyState,
    stateFailure: null,
    activeRunId: null,
    latestRunId: null,
    messageVersion: 3,
    latestHuman: null,
    pendingAction: null,
    steering: null,
    stopFailure: null,
    stopping: false,
    posting: false,
    submissionPending: false,
    failure: null,
    saveFailure: null,
    refinement: { kind: "idle" },
    refinementFailure: null,
    unsaved: false,
    ...overrides,
  };
}

const comment: Message = {
  id: "m1",
  conversation_id: "c1",
  ordinal: 1,
  version: 1,
  body: "Please look",
  html: "<p>Please look</p>",
  actor: "local-human",
  author: "LocalHuman",
  person: { id: "self", label: "", is_self: true },
  sync: "Committed",
  recorded_at: "2026-10-06T10:00:00Z",
};

const advise = (overrides: Partial<ComposerSnapshot>, discoveringModels = false) =>
  sendAdvice({ snapshot: snapshot(overrides), discoveringModels });

/** Whether the composer offers Steer now for `overrides`, with the core's reason when the turn takes no messages. */
const steerable = (overrides: Partial<ComposerSnapshot>, steerUnavailable: string | null = null) =>
  canSteerNow(advise(overrides), snapshot(overrides), steerUnavailable);

describe("sendAdvice", () => {
  it("lets a comment through whatever the core says about agents", () => {
    const unavailable = { ...readyState, send_unavailable: "ProviderNotConfigured" } as const;
    expect(advise({ mode: "comment", state: unavailable })).toMatchObject({ canSend: true, notice: null });
    expect(advise({ mode: "comment", state: null })).toMatchObject({ canSend: true });
  });

  it("shows the core's reason and holds an Ask back with it", () => {
    const advice = advise({ state: { ...readyState, send_unavailable: "ProviderNotConfigured" } });
    expect(advice.canSend).toBe(false);
    expect(advice.notice).toBe("The agent is not set up. Configure it in Settings before sending.");
    expect(advice.help).toBe(advice.notice);
  });

  it("sends when the core sees nothing in the way", () => {
    expect(advise({})).toMatchObject({ canSend: true, notice: null });
  });

  it("waits for the core's answer on a posted discussion but not on an unposted one", () => {
    expect(advise({ state: null })).toMatchObject({ canSend: false, notice: null });
    expect(advise({ state: null, draft: draft(null) })).toMatchObject({ canSend: true });
    const failed = advise({ state: null, stateFailure: "Send availability could not be read: gone" });
    expect(failed).toMatchObject({ canSend: false, notice: "Send availability could not be read: gone" });
  });

  it("holds Send back for an empty draft, a post in flight and a model discovery", () => {
    expect(advise({ projection: { text: "  \n", mentions: [] } }).canSend).toBe(false);
    expect(advise({ posting: true }).canSend).toBe(false);
    const discovering = advise({}, true);
    expect(discovering).toMatchObject({ canSend: false, notice: "Loading available agent models…" });
  });

  it("queues for the turn in progress in every editing mode, and waits for the answer first", () => {
    expect(advise({ activeRunId: "r1", state: duringTurn })).toMatchObject({ canSend: true });
    expect(advise({ activeRunId: "r1", state: duringTurn }).help).toContain("next turn");
    expect(advise({ activeRunId: "r1", state: null }).canSend).toBe(false);
    const queued = { ...readyState, next_submission_queued: true };
    expect(advise({ mode: "agent", state: queued }).help).toBe("Queue this chat for editing");
    // An ordered edit or One session: a message during the discussion's turn still waits for it (D22).
    expect(
      advise({ activeRunId: "r1", mode: "agent", state: { ...queued, turn_run_id: "r1" } }).help,
    ).toContain("next turn");
    expect(advise({ mode: "agent", state: duringWorkerTurn }).help).toContain("next turn");
  });

  it("replays a submission whose outcome is not known, even for a draft the core would refuse", () => {
    const refused = { ...readyState, send_unavailable: "ModelMissing" } as const;
    expect(advise({ submissionPending: true, state: refused }).canSend).toBe(true);
  });

  it("queues whatever the turn is doing but steers only a working one, and settles a held action or steering comment first", () => {
    expect(steerable({ activeRunId: "r1", state: duringTurn })).toBe(true);
    // A session that takes no messages: the message waits for the next turn instead.
    expect(advise({ activeRunId: "r1", state: duringTurn }).canSend).toBe(true);
    expect(steerable({ activeRunId: "r1", state: duringTurn }, "This session can't take messages.")).toBe(
      false,
    );
    expect(steerable({ activeRunId: "r1", state: duringTurn, mode: "comment" })).toBe(false);
    expect(steerable({ activeRunId: null })).toBe(false);
    // One session: the worker's run of the discussion's job is its turn (D22).
    expect(steerable({ mode: "agent", state: duringWorkerTurn })).toBe(true);
    const steering = { requestId: "s", runId: "r1", comment: null, status: null, failure: null };
    expect(advise({ activeRunId: "r1", steering: { ...steering, following: true } }).canSend).toBe(false);
    expect(advise({ activeRunId: "r1", steering: { ...steering, following: false } }).canSend).toBe(true);
    const pending = {
      runId: "a",
      conversationId: "c1",
      expectedMessageVersion: 3,
      triggerMessageId: "m1",
      intent: "Answer",
      admitting: false,
      mayRetire: false,
      notice: null,
    } as const;
    expect(advise({ pendingAction: pending }).canSend).toBe(false);
    // A comment is only a note: it posts whatever agent action is held.
    expect(advise({ mode: "comment", pendingAction: pending }).canSend).toBe(true);
  });
});

describe("Continue conversation", () => {
  const empty = { projection: { text: "", mentions: [] }, latestHuman: comment };

  it("acts on the newest posted comment when an Ask or Agent composer is empty", () => {
    expect(advise(empty)).toMatchObject({ canSend: true, resume: true });
    expect(advise({ ...empty, mode: "ask" }).help).toBe("Ask the agent about your latest comment");
    expect(advise({ ...empty, mode: "agent" }).help).toBe(
      "Ask the agent to propose changes from your latest comment",
    );
  });

  it("is not offered for a comment, without a comment to act on, or when the worker takes the draft", () => {
    expect(advise({ ...empty, mode: "comment" }).resume).toBe(false);
    expect(advise({ ...empty, latestHuman: null }).resume).toBe(false);
    const worker = { ...readyState, editing_action: "SubmitWork" } as const;
    expect(advise({ ...empty, mode: "agent", state: worker }).resume).toBe(false);
  });

  it("follows the core's answer and holds back for a turn, a retained action or a steering comment", () => {
    const unavailable = { ...readyState, send_unavailable: "ModelMissing" } as const;
    expect(advise({ ...empty, state: unavailable })).toMatchObject({
      canSend: false,
      resume: true,
      notice: "Choose a model before sending.",
    });
    expect(advise({ ...empty, state: null }).canSend).toBe(false);
    expect(advise({ ...empty, activeRunId: "r1" }).canSend).toBe(false);
    expect(canResumeConversation(snapshot(empty))).toBe(true);
    expect(canResumeConversation(snapshot({ ...empty, messageVersion: null }))).toBe(false);
    expect(advise(empty, true).canSend).toBe(false);
  });
});

describe("Stop", () => {
  it("is the discussion's own run in progress; the worker's run has its own Stop", () => {
    expect(hasComposerActiveRun(snapshot({ activeRunId: "r1", state: duringTurn }))).toBe(true);
    expect(
      hasComposerActiveRun(
        snapshot({
          activeRunId: "r1",
          mode: "agent",
          state: { ...duringTurn, next_submission_queued: true },
        }),
      ),
    ).toBe(true);
    expect(hasComposerActiveRun(snapshot({}))).toBe(false);
    expect(hasComposerActiveRun(snapshot({ mode: "agent", state: duringWorkerTurn }))).toBe(false);
  });
});

describe("wording", () => {
  it("names each typed reason and the mode a pending change switches to", () => {
    expect(sendUnavailableMessage({ ProviderUnavailable: { detail: "missing" } })).toBe(
      "The agent is unavailable: missing",
    );
    expect(sendUnavailableMessage({ ModeChangePending: { selected_mode: "SingleWorker" } })).toContain(
      "Switching to One session.",
    );
    expect(sendUnavailableMessage({ EffortUnsupported: { model: "m", effort: "x" } })).toBe(
      "Choose a supported reasoning effort for this model.",
    );
  });

  it("keeps Ask/Edit names independent of the session destination", () => {
    expect(modeLabel("agent")).toBe("Edit");
    expect(modeLabel("comment")).toBe("Comment");
    expect(modeLabel("ask")).toBe("Ask");
  });

  it("asks for a specification in a project discussion's Agent mode", () => {
    expect(placeholderFor("agent", readyState, true)).toBe("Describe the specification you want");
    expect(placeholderFor("agent", readyState)).toBe("Describe the change you want");
  });

  it("words the Ask prompt without a provider name", () => {
    expect(placeholderFor("ask", readyState)).toBe("Ask the agent about this");
  });

  it("offers Agent only where the core offers it, and keeps a saved Agent choice listed", () => {
    const values = (modes: ReturnType<typeof offeredModes>) => modes.map((mode) => mode.value);
    expect(values(offeredModes("comment", readyState))).toEqual(["comment", "ask", "agent"]);
    // Where the core withholds Agent, a saved Agent choice still stays listed.
    const project = { ...readyState, agent_mode_available: false };
    expect(values(offeredModes("comment", project))).toEqual(["comment", "ask"]);
    expect(values(offeredModes("agent", project))).toEqual(["comment", "ask", "agent"]);
    // Before the core answered nothing is withheld.
    expect(values(offeredModes("ask", null))).toEqual(["comment", "ask", "agent"]);
  });
});

import { describe, expect, it } from "vitest";

import type { ComposerState, Draft } from "../../generated/bindings";
import type { ComposerSnapshot } from "./composerSession";
import { modeLabel, sendAdvice, sendUnavailableMessage } from "./composerAdvice";

const draft = (conversationId: string | null): Draft => ({
  composer_preferences: { mode: "comment", model: null },
  scope: "Global",
  id: "d1",
  specification_id: "s1",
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

const advise = (overrides: Partial<ComposerSnapshot>, discoveringModels = false) =>
  sendAdvice({ snapshot: snapshot(overrides), discoveringModels });

describe("sendAdvice", () => {
  it("lets a comment through whatever the core says about agents", () => {
    const unavailable = { ...readyState, send_unavailable: "ProviderNotConfigured" } as const;
    expect(advise({ mode: "comment", state: unavailable })).toMatchObject({ canSend: true, notice: null });
    expect(advise({ mode: "comment", state: null })).toMatchObject({ canSend: true });
  });

  it("shows the core's reason and holds an Ask back with it", () => {
    const advice = advise({ state: { ...readyState, send_unavailable: "ProviderNotConfigured" } });
    expect(advice.canSend).toBe(false);
    expect(advice.notice).toBe("Codex is not set up. Configure it in Settings before sending.");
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
    expect(discovering).toMatchObject({ canSend: false, notice: "Loading available Codex models…" });
  });

  it("steers a turn in progress, and waits for the answer first", () => {
    expect(advise({ activeRunId: "r1" })).toMatchObject({ canSend: true });
    expect(advise({ activeRunId: "r1" }).help).toContain("steer");
    expect(advise({ activeRunId: "r1", state: null }).canSend).toBe(false);
    const queued = { ...readyState, next_submission_queued: true };
    expect(advise({ activeRunId: "r1", mode: "agent", state: queued }).help).toBe(
      "Queue this chat for editing",
    );
  });

  it("replays a submission whose outcome is not known, even for a draft the core would refuse", () => {
    const refused = { ...readyState, send_unavailable: "ModelMissing" } as const;
    expect(advise({ submissionPending: true, state: refused }).canSend).toBe(true);
  });
});

describe("wording", () => {
  it("names each typed reason and the mode a pending change switches to", () => {
    expect(sendUnavailableMessage({ ProviderUnavailable: { detail: "missing" } })).toBe(
      "Codex is unavailable: missing",
    );
    expect(sendUnavailableMessage({ ModeChangePending: { selected_mode: "SingleWorker" } })).toContain(
      "Switching to Single worker.",
    );
    expect(sendUnavailableMessage({ EffortUnsupported: { model: "m", effort: "x" } })).toBe(
      "Choose a supported reasoning effort for this model.",
    );
  });

  it("calls the agent mode Submit work when the worker takes the draft", () => {
    expect(modeLabel("agent", { ...readyState, editing_action: "SubmitWork" })).toBe("Submit work");
    expect(modeLabel("agent", readyState)).toBe("Agent");
    expect(modeLabel("ask", null)).toBe("Ask");
  });
});

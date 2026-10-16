import { describe, expect, it } from "vitest";

import type { ComposerState, Draft, Message } from "../../generated/bindings";
import type { ComposerSnapshot } from "./composerSession";
import {
  canResumeConversation,
  canSteerNow,
  keyHints,
  placeholderFor,
  resumeIntent,
  sendAdvice,
  sendUnavailableMessage,
} from "./composerAdvice";
import { chat, ownAgent } from "./recipient";

const draft = (conversationId: string | null): Draft => ({
  composer_preferences: { to: chat, model: null },
  scope: "Global",
  visibility: "Everyone",
  id: "d1",
  specification_id: "s1",
  project_id: null,
  conversation_id: conversationId,
  revision: 1,
  title: "",
  body: "",
});

const readyState: ComposerState = {
  to: ownAgent,
  editing_action: "Agent",
  next_submission_queued: false,
  waiting_job_id: null,
  selection: { model: { provider: "Codex", model_id: "m" }, reasoning_effort: "high" },
  send_unavailable: null,
  agent_mode_unavailable: null,
  offers_visibility_choice: false,
  audience: "Solo",
  turn_run_id: null,
};

/** The core's answer while the discussion's own turn `r1` runs. */
const duringTurn: ComposerState = { ...readyState, turn_run_id: "r1" };
/** One session: the worker runs the discussion's job `w1`; a message to your agent would be new work. */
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
    to: ownAgent,
    answerOnly: false,
    toNotice: null,
    introducedAgents: [],
    model: null,
    state: readyState,
    stateFailure: null,
    activeRunId: null,
    latestRunId: null,
    messageVersion: 3,
    latestHuman: null,
    pendingAction: null,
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
  person: { id: "self", label: "", is_self: true, pin: null },
  sync: "Committed",
  addressed: null,
  agent_request: null,
  replies_to: null,
  recorded_at: "2026-10-06T10:00:00Z",
};

const anna = { kind: "person_agent", person_id: "anna" } as const;
const empty = { projection: { text: "", mentions: [] } };

const advise = (
  overrides: Partial<ComposerSnapshot>,
  discoveringModels = false,
  recipientUnavailable: string | null = null,
) => sendAdvice({ snapshot: snapshot(overrides), discoveringModels, recipientUnavailable });

/** Whether the composer offers Steer now for `overrides`, with the core's reason when the turn takes no messages. */
const steerable = (overrides: Partial<ComposerSnapshot>, steerUnavailable: string | null = null) =>
  canSteerNow(advise(overrides), snapshot(overrides), steerUnavailable);

describe("sendAdvice", () => {
  it("lets Chat through whatever the core says about agents", () => {
    const unavailable = { ...readyState, send_unavailable: "ProviderNotConfigured" } as const;
    expect(advise({ to: chat, state: unavailable })).toMatchObject({ canSend: true, notice: null });
    expect(advise({ to: chat, state: null })).toMatchObject({ canSend: true });
  });

  it("refuses a message for another person's agent out of reach, with the reason", () => {
    expect(advise({ to: anna }, false, "Anna is offline")).toMatchObject({
      canSend: false,
      notice: "Anna is offline",
    });
    expect(advise({ to: anna })).toMatchObject({ canSend: true, notice: null });
  });

  it("shows the core's reason and holds a message to your agent back with it", () => {
    const advice = advise({ state: { ...readyState, send_unavailable: "ProviderNotConfigured" } });
    expect(advice.canSend).toBe(false);
    expect(advice.notice).toBe("The agent is not set up. Configure it in Settings before sending.");
    expect(advice.help).toBe(advice.notice);
  });

  it("lets /ask pass a pending editing mode change, which holds back changes only", () => {
    const pending: ComposerState = {
      ...readyState,
      send_unavailable: { ModeChangePending: { selected_mode: "SingleWorker" } },
    };
    expect(advise({ state: pending }).canSend).toBe(false);
    expect(advise({ state: pending, answerOnly: true }).canSend).toBe(true);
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
    expect(advise({ state: queued }).help).toBe("Queue this chat for editing");
    // An ordered edit or One session: a message during the discussion's turn still waits for it (D22).
    expect(advise({ activeRunId: "r1", state: { ...queued, turn_run_id: "r1" } }).help).toContain(
      "next turn",
    );
    expect(advise({ state: duringWorkerTurn }).help).toContain("next turn");
  });

  it("replays a submission whose outcome is not known, even for a draft the core would refuse", () => {
    const refused = { ...readyState, send_unavailable: "ModelMissing" } as const;
    expect(advise({ submissionPending: true, state: refused }).canSend).toBe(true);
  });

  it("queues whatever the turn is doing but steers only a working one, and settles a held action first", () => {
    expect(steerable({ activeRunId: "r1", state: duringTurn })).toBe(true);
    // A session that takes no messages: the message waits for the next turn instead.
    expect(advise({ activeRunId: "r1", state: duringTurn }).canSend).toBe(true);
    expect(steerable({ activeRunId: "r1", state: duringTurn }, "This session can't take messages.")).toBe(
      false,
    );
    // Chat never meets the turn: it only posts.
    expect(steerable({ activeRunId: "r1", state: duringTurn, to: chat })).toBe(false);
    expect(steerable({ activeRunId: null })).toBe(false);
    // One session: the worker's run of the discussion's job is its turn (D22).
    expect(steerable({ state: duringWorkerTurn })).toBe(true);
    // An ordered edit queues new work, yet a message for the discussion's own turn still follows it (DD-13a).
    const queuedTurn = { ...readyState, next_submission_queued: true, turn_run_id: "r1" };
    expect(steerable({ activeRunId: "r1", state: queuedTurn })).toBe(true);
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
    // Chat posts whatever agent action is held.
    expect(advise({ to: chat, pendingAction: pending }).canSend).toBe(true);
  });
});

describe("Play", () => {
  const play = { ...empty, latestHuman: comment };

  it("is offered by an empty composer to your agent once a person has written", () => {
    expect(advise(play)).toMatchObject({ canSend: true, resume: true });
    expect(advise(play).help).toContain("Continue conversation");
  });

  it("is not offered for Chat, another person's agent, without a message, or when the worker takes the draft", () => {
    expect(advise({ ...play, to: chat }).resume).toBe(false);
    expect(advise({ ...play, to: anna }).resume).toBe(false);
    expect(advise({ ...play, latestHuman: null }).resume).toBe(false);
    const worker = { ...readyState, editing_action: "SubmitWork" } as const;
    expect(advise({ ...play, state: worker }).resume).toBe(false);
  });

  it("asks for a Request edit turn, or an answer under /ask or where edits are not offered", () => {
    expect(resumeIntent(snapshot({}))).toBe("RequestEdit");
    expect(resumeIntent(snapshot({ answerOnly: true }))).toBe("Answer");
    const askOnly = { ...readyState, agent_mode_unavailable: "SharedDiscussionRequired" } as const;
    expect(resumeIntent(snapshot({ state: askOnly }))).toBe("Answer");
  });

  it("follows the core's answer and holds back for a turn or a retained action", () => {
    const unavailable = { ...readyState, send_unavailable: "ModelMissing" } as const;
    expect(advise({ ...play, state: unavailable })).toMatchObject({
      canSend: false,
      resume: true,
      notice: "Choose a model before sending.",
    });
    expect(advise({ ...play, state: null }).canSend).toBe(false);
    expect(advise({ ...play, activeRunId: "r1" }).canSend).toBe(false);
    expect(canResumeConversation(snapshot(play))).toBe(true);
    expect(canResumeConversation(snapshot({ ...play, messageVersion: null }))).toBe(false);
    expect(advise(play, true).canSend).toBe(false);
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

  it("says in the empty field what the next message does", () => {
    expect(placeholderFor(snapshot({}), "Your agent")).toBe("Message your agent");
    expect(placeholderFor(snapshot({ to: anna }), "Anna's agent")).toBe("Message Anna's agent");
    expect(placeholderFor(snapshot({ to: chat }), "Note")).toBe("Write a note");
    const shared = { ...readyState, audience: "Shared" } as const;
    expect(placeholderFor(snapshot({ to: chat, state: shared }), "Chat")).toBe("Message the discussion");
    expect(placeholderFor(snapshot({ activeRunId: "r1", state: duringTurn }), "Your agent")).toContain(
      "waits for the current turn",
    );
  });

  it("hints at most three keys for the state, and no Alt+1 in a project discussion", () => {
    const keys = { steer: "Ctrl+Enter", toggle: "Alt+1" };
    expect(keyHints(snapshot(empty), advise(empty), keys, false)).toEqual([
      { keys: "Enter", action: "send" },
      { keys: "/ask", action: "answer only" },
      { keys: "Alt+1", action: "to chat" },
    ]);
    const toChat = { ...empty, to: chat };
    expect(keyHints(snapshot(toChat), advise(toChat), keys, false)).toEqual([
      { keys: "Enter", action: "send" },
      { keys: "Alt+1", action: "to your agent" },
    ]);
    const running = { ...empty, activeRunId: "r1", state: duringTurn };
    expect(keyHints(snapshot(running), advise(running), keys, false)).toEqual([
      { keys: "Enter", action: "queue for the next turn" },
      { keys: "Ctrl+Enter", action: "steer now" },
    ]);
    const play = { ...empty, latestHuman: comment };
    expect(keyHints(snapshot(play), advise(play), keys, true)).toEqual([
      { keys: "Enter", action: "continue conversation" },
      { keys: "/ask", action: "answer only" },
    ]);
  });
});

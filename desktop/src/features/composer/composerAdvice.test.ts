import { describe, expect, it } from "vitest";

import type { Attachment, ComposerState, Draft, Message } from "../../generated/bindings";
import type { ComposerSnapshot } from "./composerSession";
import {
  canResumeConversation,
  canSteerNow,
  canSteerTurn,
  hasContent,
  placeholderFor,
  resumeIntent,
  sendAdvice,
  sendTooltip,
  sendUnavailableMessage,
  isStopping,
  stoppableRunId,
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
  attachments: [],
  excerpt_replies: [],
  viewer_contexts: [],
  side_chat_parent: null,
});

const readyState: ComposerState = {
  to: ownAgent,
  editing_action: "Agent",
  next_submission_queued: false,
  waiting_job_id: null,
  selection: { model: { provider: "codex", model_id: "m" }, reasoning_effort: "high" },
  send_unavailable: null,
  agent_mode_unavailable: null,
  offers_visibility_choice: false,
  audience: "Solo",
  turn_run_id: null,
  stop_requested: false,
  ask: null,
  turn_answers_only: false,
  unsandboxed_commands: false,
  mode: "ask",
  mode_overridden: false,
  auto_review_unavailable: null,
  commands_allowed: false,
  app_screenshots_allowed: false,
  to_notice: null,
  to_unavailable: null,
  agents: [],
  attachments_unavailable: null,
  image_input: "Supported",
  compact_command: "CompactsNow",
  send_without_text: false,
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
    screenCanvas: null,
    agents: [],
    model: null,
    mode: null,
    knownAccess: null,
    commandsAllowed: false,
    appScreenshotsAllowed: false,
    state: readyState,
    stateFailure: null,
    activeRunId: null,
    latestRunId: null,
    messageVersion: 3,
    latestHuman: null,
    latestRunFailureDismissed: false,
    runFailureBusy: false,
    runFailureActionFailure: null,
    secondAgent: null,
    continuing: false,
    stopFailure: null,
    stoppingRunId: null,
    posting: false,
    submissionPending: false,
    failure: null,
    steerRefusal: null,
    saveFailure: null,
    refinement: { kind: "idle" },
    refinementFailure: null,
    compactionOperation: null,
    unsaved: false,
    pendingAttachments: [],
    attachmentPreviews: new Map(),
    attachmentFailure: null,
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
  suggested_replies: [],
  recorded_at: "2026-10-06T10:00:00Z",
  attachments: [],
  design_pictures: [],
  second_agent: false,
  excerpt_replies: [],
  viewer_contexts: [],
  side_chats: [],
};

const anna = { kind: "person_agent", person_id: "anna" } as const;
const empty = { projection: { text: "", mentions: [] } };

const advise = (overrides: Partial<ComposerSnapshot>, discoveringModels = false, latestRunFailed = false) =>
  sendAdvice({ snapshot: snapshot(overrides), discoveringModels, modelName: "Fixture", latestRunFailed });

/** Whether the composer offers Steer now for `overrides`, with the core's reason when the turn takes no messages. */
const steerable = (overrides: Partial<ComposerSnapshot>, steerUnavailable: string | null = null) =>
  canSteerNow(advise(overrides), snapshot(overrides), steerUnavailable);

describe("sendAdvice", () => {
  it("lets Chat through whatever the core says about agents", () => {
    const unavailable = { ...readyState, send_unavailable: "ProviderNotConfigured" } as const;
    expect(advise({ to: chat, state: unavailable })).toMatchObject({ canSend: true, notice: null });
    expect(advise({ to: chat, state: null })).toMatchObject({ canSend: true });
  });

  it("refuses a message for another person's agent out of reach, with the core's reason", () => {
    const person = { id: "anna", label: "Anna", is_self: false, pin: "a".repeat(64) };
    const offline = { ...readyState, to: anna, to_unavailable: { Offline: { person } } };
    expect(advise({ to: anna, state: offline })).toMatchObject({
      canSend: false,
      notice: "Anna is offline",
    });
    expect(advise({ to: anna })).toMatchObject({ canSend: true, notice: null });
  });

  it("shows the core's reason and holds a message to your agent back with it", () => {
    const advice = advise({ state: { ...readyState, send_unavailable: "ProviderNotConfigured" } });
    expect(advice.canSend).toBe(false);
    expect(advice.notice).toBe("Choose a model here or set a default in Settings.");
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

  it("queues whatever the turn is doing but steers only a working one, and admits Continue conversation first", () => {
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
    expect(advise({ continuing: true }).canSend).toBe(false);
    // Chat posts while your agent's Continue conversation is admitted.
    expect(advise({ to: chat, continuing: true }).canSend).toBe(true);
  });
});

const screenshot: Attachment = {
  id: "a1",
  name: "image.png",
  media_type: "image/png",
  bytes: 1000,
  width: 100,
  height: 80,
  digest: "a".repeat(64),
};
const notes: Attachment = {
  ...screenshot,
  id: "a2",
  name: "notes.pdf",
  media_type: "application/pdf",
  width: null,
  height: null,
};
const withFiles = (...attachments: Attachment[]) => ({ draft: { ...draft("c1"), attachments } });
const imagesUnsupported = {
  ...readyState,
  image_input: "Unsupported",
} as const;

describe("attachments", () => {
  it("sends a message of only attachments, and not an empty one", () => {
    expect(advise({ ...empty })).toMatchObject({ canSend: false });
    expect(advise({ ...empty, ...withFiles(screenshot) })).toMatchObject({ canSend: true });
  });

  it("holds Send back while a file is still being added", () => {
    const pending = [{ key: "pending-1", name: "a.png", kind: "image", bytes: 5, previewUrl: null }] as const;
    expect(advise({ pendingAttachments: pending })).toMatchObject({ canSend: false, plainHelp: true });
  });

  it("disables Send for an image the selected model cannot read, but not for a file or an unknown answer", () => {
    const blocked = advise({ ...withFiles(screenshot), state: imagesUnsupported });
    expect(blocked).toMatchObject({ canSend: false, help: "Fixture can’t read images", plainHelp: true });
    expect(advise({ ...withFiles(notes), state: imagesUnsupported }).canSend).toBe(true);
    const unknown = { ...readyState, image_input: "Unknown" } as const;
    expect(advise({ ...withFiles(screenshot), state: unknown }).canSend).toBe(true);
    // Chat posts the image for the people reading it; no model reads it.
    expect(advise({ to: chat, ...withFiles(screenshot), state: imagesUnsupported }).canSend).toBe(true);
  });

  it("names what Send does during a turn in the platform's keys, and steers only when the turn can be", () => {
    const keys = { enter: "Return", queue: "⌘Return", lineBreak: "⇧Return" };
    const running = { activeRunId: "r1", state: duringTurn };
    const tooltip = (overrides: Partial<ComposerSnapshot>, steers: boolean) =>
      sendTooltip(advise(overrides), snapshot(overrides), steers, keys);
    expect(tooltip(running, true)).toBe("Steer now (Return)\nQueue for the next turn (⌘Return)");
    // Stopping, or a session that takes no messages: only queueing is named.
    expect(tooltip(running, false)).toBe("Queue for the next turn (Return)");
    expect(tooltip({ ...running, ...withFiles(screenshot) }, false)).toBe("Queue for the next turn (Return)");
    expect(tooltip({ state: readyState }, false)).toContain("⇧Return adds a line");
  });

  it("offers Ask beside a running edit when the provider only answers", () => {
    const waiting = {
      activeRunId: "r1",
      state: {
        ...readyState,
        turn_run_id: "r1",
        agent_mode_unavailable: "ProviderAnswersOnly" as const,
      },
    };
    expect(advise(waiting).help).toBe("Ask now; the turn continues");
    expect(steerable(waiting)).toBe(false);
    expect(advise({ ...waiting, state: { ...waiting.state, turn_answers_only: true } }).help).toBe(
      "Queue for the next turn",
    );
  });

  it("does not offer Play beside attachments, and allows them to steer a turn", () => {
    expect(advise({ ...empty, latestHuman: comment, ...withFiles(screenshot) }).resume).toBe(false);
    const running = { activeRunId: "r1", state: duringTurn };
    expect(steerable(running)).toBe(true);
    expect(steerable({ ...running, ...withFiles(screenshot) })).toBe(true);
  });

  it("leaves image steering to the active model even when a text-only model is selected for later", () => {
    const state = { ...duringTurn, image_input: "Unsupported" as const };
    const attached = { activeRunId: "r1", state, ...withFiles(screenshot) };
    expect(steerable(attached)).toBe(true);
    expect(advise(attached).canSend).toBe(true);
    // An ask beside a work turn uses the newly selected model and still refuses its images.
    expect(advise({ ...attached, answerOnly: true }).canSend).toBe(false);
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

  it("offers no Continue conversation while the transcript's Retry is the way to run a failed turn again", () => {
    expect(advise(play).resume).toBe(true);
    expect(advise(play, false, true)).toMatchObject({ canSend: false, resume: false });
    // A message that is written still sends.
    expect(advise({ latestHuman: comment }, false, true).canSend).toBe(true);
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
    expect(advise({ ...play, runFailureBusy: true }).canSend).toBe(false);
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

  it("prompts with Message, or Note when only people read the message", () => {
    expect(placeholderFor(snapshot({}))).toBe("Message");
    expect(placeholderFor(snapshot({ to: anna }))).toBe("Message");
    expect(placeholderFor(snapshot({ to: chat }))).toBe("Note");
    expect(placeholderFor(snapshot({ activeRunId: "r1", state: duringTurn }))).toBe("Message");
  });

  it("offers steering guidance before typing without enabling an empty send", () => {
    const empty = snapshot({ activeRunId: "r1", state: duringTurn, projection: { text: "", mentions: [] } });
    const advice = sendAdvice({
      snapshot: empty,
      discoveringModels: false,
      modelName: "m",
      latestRunFailed: false,
    });
    expect(advice.canSend).toBe(false);
    expect(canSteerNow(advice, empty, null)).toBe(false);
    expect(canSteerTurn(empty, null)).toBe(true);
    expect(canSteerTurn({ ...empty, to: chat }, null)).toBe(false);
    expect(canSteerTurn({ ...empty, to: anna }, null)).toBe(false);
    expect(canSteerTurn({ ...empty, activeRunId: null, state: readyState }, null)).toBe(false);
    expect(canSteerTurn({ ...empty, answerOnly: true }, null)).toBe(false);
    expect(canSteerTurn(empty, "The agent is stopping")).toBe(false);
    expect(
      canSteerTurn(snapshot({ state: duringWorkerTurn, projection: { text: "", mentions: [] } }), null),
    ).toBe(true);
  });
});

describe("a message of excerpt replies alone", () => {
  it("has content to send, as a message of attachments alone has", () => {
    const quoted = {
      source_message_id: "m1",
      excerpt: "the failure is builds_home_and_demo",
      note: "",
      source_withdrawn: false,
    };
    const snapshot = (excerptReplies: Draft["excerpt_replies"]) =>
      ({
        projection: { text: "  ", mentions: [] },
        draft: { attachments: [], excerpt_replies: excerptReplies },
      }) as unknown as ComposerSnapshot;
    expect(hasContent(snapshot([]))).toBe(false);
    expect(hasContent(snapshot([quoted]))).toBe(true);
  });
});

describe("the run Stop ends", () => {
  const second = {
    companion: null,
    may_add: true,
    providers: [],
    working_run_id: "second",
    answering: false,
    failed_run: null,
    can_continue: false,
  };
  it("is the second agent's when it works alone or the message goes to it, else the turn", () => {
    const idle = snapshot({ secondAgent: second });
    expect(stoppableRunId(idle)).toBe("second");
    expect(stoppableRunId({ ...idle, activeRunId: "main" })).toBe("main");
    expect(stoppableRunId({ ...idle, activeRunId: "main", to: { kind: "second_agent" } })).toBe("second");
    expect(stoppableRunId({ ...idle, secondAgent: null })).toBeNull();
  });

  it("can still be stopped while the other agent's run is stopping", () => {
    const asked = snapshot({
      state: { ...readyState, turn_run_id: "main", stop_requested: true },
      secondAgent: second,
    });
    expect(isStopping(asked, "main")).toBe(true);
    expect(isStopping(asked, "second")).toBe(false);
    const requested = snapshot({ stoppingRunId: "second" });
    expect(isStopping(requested, "second")).toBe(true);
    expect(isStopping(requested, "main")).toBe(false);
    expect(isStopping(requested, null)).toBe(false);
  });
});

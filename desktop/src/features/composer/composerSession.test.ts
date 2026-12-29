import { describe, expect, it, vi } from "vitest";

import type {
  AgentRun,
  ComposerPreferences,
  ComposerState,
  ConversationSnapshot,
  Draft,
  FollowUp,
  FollowUpRequest,
  Message,
  SubmitReceipt,
  SubmitRequest,
} from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { type ComposerApi, ComposerSession } from "./composerSession";
import { chooseOtherAgent, toggleChat } from "./agentAddressing";
import { editProjectionAt } from "./mentionProjection";
import { chat, ownAgent, personAgent } from "./recipient";

const draft: Draft = {
  composer_preferences: {
    to: ownAgent,
    model: null,
    mode: null,
    commands_allowed: false,
  },
  scope: "Global",
  visibility: "Everyone",
  id: "d1",
  specification_id: "s1",
  project_id: null,
  conversation_id: "c1",
  revision: 1,
  title: "",
  body: "",
  attachments: [],
  excerpt_replies: [],
  viewer_contexts: [],
  side_chat_parent: null,
};

const state: ComposerState = {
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

const comment = {
  id: "m1",
  conversation_id: "c1",
  ordinal: 4,
  version: 1,
  body: "Please look",
  html: "",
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
} satisfies Message;

const admittedRun = { run_id: "ignored", status: "Preparing" } as AgentRun;

function failure(code: string, message: string): CommandError {
  return new CommandError({ kind: "workbench", failure: { code, message, store_refusal: null } });
}

const jana = { id: "p-jana", label: "Jana", is_self: false, pin: "b".repeat(64) };

/** A host with a posted discussion whose agent action the test lets fail or succeed. */
function fakeApi() {
  const calls = {
    begin: [] as Array<{ runId: string; trigger: string; intent: string }>,
    retried: [] as Array<{ failedRunId: string; runId: string }>,
    dismissed: [] as string[],
  };
  const behavior = {
    begin: [] as Array<Error | null>,
    retry: [] as Array<Error | null>,
  };
  const never = () => Promise.reject(new Error("not used in this test"));
  const api: ComposerApi = {
    submitAndAct: never,
    submitDesignScreen: never,
    submissionReceipt: () => Promise.resolve(null as SubmitReceipt | null),
    queueFollowUp: never,
    editFollowUp: never,
    takeBackQueuedEdit: never,
    saveDraft: never,
    addDraftAttachment: never,
    removeDraftAttachment: never,
    addDraftExcerptReply: never,
    updateDraftExcerptReplyNote: never,
    removeDraftExcerptReply: never,
    readDraft: never,
    saveComposerPreferences: never,
    setDraftVisibility: never,
    composerStateForDraft: () => Promise.resolve(state),
    conversationSnapshot: () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: null,
        latest_run_id: null,
      } as ConversationSnapshot),
    latestHumanMessage: () => Promise.resolve(comment),
    beginAgentAction: (_conversation, runId, _version, trigger, intent) => {
      calls.begin.push({ runId, trigger, intent });
      const next = behavior.begin.shift();
      return next === undefined || next === null ? Promise.resolve(admittedRun) : Promise.reject(next);
    },
    retryFailedRun: (failedRunId, runId) => {
      calls.retried.push({ failedRunId, runId });
      const next = behavior.retry.shift();
      return next === undefined || next === null ? Promise.resolve(admittedRun) : Promise.reject(next);
    },
    resetAgentContext: () => Promise.resolve(null),
    compactAgentContext: () => Promise.resolve("Compacted"),
    dismissRunFailure: (runId) => {
      calls.dismissed.push(runId);
      return Promise.resolve(null);
    },
    stopAgent: never,
    setSecondAgent: never,
    removeSecondAgent: never,
    locateSkillMentions: () => Promise.resolve([]),
    locateExtensionCommands: () => Promise.resolve([]),
    locatePeerTokens: () => Promise.resolve([]),
    locateReferences: () => Promise.resolve([]),
    prepareSkillMentions: (_operation, _owner, _provider, body) => Promise.resolve(body),
    refinePrompt: never,
    cancelOperation: never,
  };
  return { api, calls, behavior };
}

async function readySession(host: ReturnType<typeof fakeApi>) {
  let counter = 0;
  const session = new ComposerSession(
    draft,
    {
      api: host.api,
      newId: () => `id-${String((counter += 1))}`,
      later: () => () => undefined,
    },
    { Specification: { specification_id: "s1" } },
  );
  await session.load();
  // The state read that `load` started settles on later ticks.
  await new Promise((resolve) => setTimeout(resolve, 0));
  return session;
}

describe("Draft autosave", () => {
  it("restores a selected extension command from saved draft source", async () => {
    const host = fakeApi();
    const source = "[/event-demo:design](peer-command:event-demo/design)";
    host.api.locateExtensionCommands = vi.fn(() =>
      Promise.resolve([
        {
          plugin_id: "event-demo",
          name: "design",
          label: "/event-demo:design",
          start_utf8: 0,
          end_utf8: source.length,
          start_utf16: 0,
          end_utf16: source.length,
        },
      ]),
    );
    const session = new ComposerSession(
      { ...draft, body: `${source} Retry handling` },
      {
        api: host.api,
        newId: () => "id",
        later: () => () => undefined,
      },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    expect(session.getProjection().text).toBe("/event-demo:design Retry handling");
    expect(session.getProjection().mentions[0]?.source).toBe(source);
    expect(host.api.locateExtensionCommands).toHaveBeenCalledOnce();
  });

  it("restarts the wait on every edit and saves once, with the newest text, after typing pauses", async () => {
    const host = fakeApi();
    const saves: string[] = [];
    host.api.saveDraft = (_id, expected, title, body) => {
      saves.push(body);
      return Promise.resolve({ ...draft, revision: expected + 1, title, body });
    };
    const timers: { run: () => void; cancelled: boolean }[] = [];
    const session = new ComposerSession(
      draft,
      {
        api: host.api,
        newId: () => "id",
        later: (run) => {
          const timer = { run, cancelled: false };
          timers.push(timer);
          return () => {
            timer.cancelled = true;
          };
        },
      },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();

    session.setProjection({ text: "H", mentions: [] });
    session.setProjection({ text: "He", mentions: [] });
    session.setProjection({ text: "Hey", mentions: [] });
    const pending = timers.filter((timer) => !timer.cancelled);
    expect(pending).toHaveLength(1);
    pending[0]?.run();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(saves).toEqual(["Hey"]);
  });

  it("discards local input after the core replaces the draft, even when unmount saves it", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    const save = vi.spyOn(host.api, "saveDraft");
    session.setProjection({ text: "Unsent", mentions: [] });

    session.replace();
    await session.save();

    expect(save).not.toHaveBeenCalled();
  });
});

describe("Replacing a saved draft", () => {
  const followUp: FollowUp = {
    id: "f1",
    conversation_id: "c1",
    position: 1,
    body: "Please check the tests",
    mode: "Ask",
    choice: null,
    created_at: "2026-10-06T10:00:00Z",
    version: 1,
    state: "Waiting",
    attachments: [],
    excerpt_replies: [],
    viewer_contexts: [],
  };

  it("cannot undo an old refinement over a newer draft from another window", async () => {
    const host = fakeApi();
    host.api.refinePrompt = () => Promise.resolve("Refined");
    host.api.saveDraft = (_id, revision, title, body) =>
      Promise.resolve({ ...draft, revision: revision + 1, title, body });
    const session = await readySession(host);
    session.setProjection({ text: "Original", mentions: [] });
    session.refine();
    await vi.waitFor(() => expect(session.getSnapshot().refinement.kind).toBe("done"));
    await session.save();

    await session.reopen({ ...draft, revision: 4, body: "New saved text" });
    session.undoRefinement();
    expect(session.getProjection().text).toBe("New saved text");
    expect(session.getSnapshot().unsaved).toBe(false);
  });

  it("holds edits until the returned follow-up is shown, then allows typing again", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    let acceptedEdit: boolean | undefined;
    host.api.editFollowUp = () => {
      acceptedEdit = session.setProjection({ text: "Would be lost", mentions: [] });
      return Promise.resolve({ ...draft, revision: 2, body: followUp.body });
    };

    expect(await session.editFollowUp(followUp)).toBe(true);
    expect(acceptedEdit).toBe(false);
    expect(session.getProjection().text).toBe(followUp.body);
    expect(session.setProjection({ text: "Edited", mentions: [] })).toBe(true);
  });

  it("restores editing if the desktop refuses the take-back", async () => {
    const host = fakeApi();
    host.api.editFollowUp = () => Promise.reject(failure("stale", "Already sent"));
    const session = await readySession(host);
    expect(await session.editFollowUp(followUp)).toBe(false);
    expect(session.getSnapshot().failure).toContain("Already sent");
    expect(session.setProjection({ text: "New draft", mentions: [] })).toBe(true);
  });

  it("cancels refinement of the text a follow-up is being appended to", async () => {
    const host = fakeApi();
    host.api.refinePrompt = () => Promise.resolve("Stale rewrite");
    host.api.cancelOperation = vi.fn(() => Promise.resolve(null));
    const session = await readySession(host);
    await session.reopen({ ...draft, revision: 2, body: "Original" });
    host.api.editFollowUp = () =>
      Promise.resolve({ ...draft, revision: 3, body: `Original\n\n${followUp.body}` });
    session.refine();

    expect(await session.editFollowUp(followUp)).toBe(true);
    expect(host.api.cancelOperation).toHaveBeenCalledOnce();
    expect(session.getSnapshot().refinement.kind).toBe("idle");
    expect(session.getProjection().text).toBe(`Original\n\n${followUp.body}`);
  });
});

describe("Design commands", () => {
  it("opens a newer saved global head and preserves its text when adding a screen", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    const head = { ...draft, conversation_id: null, revision: 4, body: "Another window's saved words" };
    await session.reopen(head);
    session.requestScreen(null, head);
    expect(session.getProjection().text).toBe(head.body);
    expect(session.getSnapshot().draft).toBe(head);
    expect(session.getSnapshot().failure).toContain("existing discussion draft is open");
  });

  it("preserves local unsaved input and pending attachments when adding a screen", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    session.setProjection({ text: "Unsent words", mentions: [] });
    const head = { ...draft, revision: 4, body: "Independent edit" };
    await session.reopen(head);
    session.requestScreen(null, head);
    expect(session.getProjection().text).toBe("Unsent words");
    session.setProjection({ text: "", mentions: [] });
    session.addAttachments([new File(["keep"], "notes.txt")], false);
    session.requestScreen(null);
    expect(session.getProjection().text).toBe("");
    expect(session.getSnapshot().pendingAttachments[0]?.name).toBe("notes.txt");
  });

  it("preserves stored attachments with an empty body and accepts a cleared draft", async () => {
    const session = await readySession(fakeApi());
    const attachment = {
      id: "a1",
      name: "notes.txt",
      media_type: "text/plain",
      bytes: 4,
      width: null,
      height: null,
      digest: "0".repeat(64),
    };
    const head = { ...draft, revision: 2, attachments: [attachment] };
    await session.reopen(head);
    session.requestScreen();
    expect(session.getSnapshot().draft.attachments).toEqual([attachment]);
    expect(session.getProjection().text).toBe("");
    await session.reopen({ ...head, revision: 3, attachments: [] });
    session.requestScreen();
    expect(session.getProjection().text).toBe("/design ");
  });

  it("prefills the canvas command and target as saved text, without a separate composer mode", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    session.setTo(chat);
    session.requestScreen({ canvas_path: "flows/app.canvas", beside: "checkout" });
    expect(session.getSnapshot().to).toEqual(ownAgent);
    expect(session.getProjection().text).toBe(
      '/design Add a screen to the canvas "flows/app.canvas" beside node "checkout". ',
    );
    expect(session.getSnapshot().answerOnly).toBe(false);
  });
});

describe("A design's selection dialog", () => {
  it("never shows the plain answer read before the design was attached", async () => {
    const host = fakeApi();
    let answerPlain: (value: ComposerState) => void = () => undefined;
    host.api.composerStateForDraft = () =>
      new Promise((resolve) => {
        answerPlain = resolve;
      });
    const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
    const session = new ComposerSession(
      { ...draft, scope: "Inline", conversation_id: null },
      { api: host.api, newId: () => "id", later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    // An empty draft loads at once, and its first read is the plain one.
    await session.load();
    let answerDesign: (value: ComposerState) => void = () => undefined;
    session.attachDesign({
      composerState: () =>
        new Promise((resolve) => {
          answerDesign = resolve;
        }),
      submit: () => Promise.reject(new Error("not used in this test")),
      digestContext: "0",
    });
    answerPlain(state);
    await settle();
    // An Enter now must not meet the plain answer, which offers no empty send.
    expect(session.getSnapshot().state).toBeNull();
    answerDesign({ ...state, send_without_text: true });
    await settle();
    expect(session.getSnapshot().state?.send_without_text).toBe(true);
  });

  it("shows the cleared draft after a send, so the posted discussion's reply field starts empty", async () => {
    const host = fakeApi();
    const sent = {
      ...draft,
      scope: "Inline" as const,
      conversation_id: null,
      revision: 2,
      body: "Make the table compact",
    };
    host.api.readDraft = vi.fn(() =>
      Promise.resolve({ ...sent, conversation_id: "c9", revision: 3, body: "" }),
    );
    const session = new ComposerSession(
      sent,
      { api: host.api, newId: () => "id", later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    session.attachDesign({
      composerState: () => Promise.resolve(state),
      submit: (request) =>
        Promise.resolve({
          submission_id: request.submission_id,
          draft_id: "d1",
          draft_revision: 3,
          conversation_id: "c9",
          message_id: "m9",
          action: "None",
        } satisfies SubmitReceipt),
      digestContext: "0",
    });
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));
    await session.submit();
    expect(host.api.readDraft).toHaveBeenCalledWith("d1");
    expect(session.getProjection().text).toBe("");
    expect(session.getSnapshot().draft.revision).toBe(3);
    expect(session.getSnapshot().failure).toBeNull();
  });

  it("says so when the sent draft could not be read again, and does not send it again", async () => {
    const host = fakeApi();
    host.api.readDraft = vi.fn(() => Promise.reject(new Error("Disk unavailable")));
    const submit = vi.fn((request: SubmitRequest) =>
      Promise.resolve({
        submission_id: request.submission_id,
        draft_id: "d1",
        draft_revision: 3,
        conversation_id: "c9",
        message_id: "m9",
        action: "None",
      } satisfies SubmitReceipt),
    );
    const session = new ComposerSession(
      { ...draft, scope: "Inline", conversation_id: null, revision: 2, body: "Make the table compact" },
      { api: host.api, newId: () => "id", later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    session.attachDesign({ composerState: () => Promise.resolve(state), submit, digestContext: "0" });
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));
    await session.submit();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().failure).toContain("Request sent, but the draft could not be refreshed");
    expect(session.getSnapshot().submissionPending).toBe(false);
    expect(submit).toHaveBeenCalledTimes(1);
  });
});

describe("Continue conversation", () => {
  it("captures the displayed discussion revision and the newest comment, and admits once", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    expect(session.getSnapshot().latestHuman?.id).toBe("m1");
    expect(session.getSnapshot().messageVersion).toBe(7);

    session.continueConversation();
    // A second press while the first is admitted sends nothing.
    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(host.calls.begin.map((call) => call.runId)).toEqual(["id-1"]);
    expect(session.getSnapshot().continuing).toBe(false);
  });

  it("holds nothing when the core refuses: it says why, and a new press is a new action", async () => {
    const host = fakeApi();
    host.behavior.begin.push(failure("provider_setup_required", "Codex needs its elevated sandbox."));
    const session = await readySession(host);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().runFailureActionFailure).toContain("Codex needs its elevated sandbox.");
    expect(session.getSnapshot().continuing).toBe(false);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(host.calls.begin.map((call) => call.runId)).toEqual(["id-1", "id-2"]);
    expect(session.getSnapshot().runFailureActionFailure).toBeNull();
  });
});

describe("A failed run", () => {
  it("asks the core to retry the failed run under a new run identity, posting nothing", async () => {
    const host = fakeApi();
    const session = await readySession(host);

    await session.retryFailedRun("r-failed");

    expect(host.calls.retried).toEqual([{ failedRunId: "r-failed", runId: "id-1" }]);
    expect(host.calls.begin).toEqual([]);
    expect(session.getSnapshot().runFailureActionFailure).toBeNull();
  });

  it("shows why the core refused a retry and holds nothing", async () => {
    const host = fakeApi();
    host.behavior.retry.push(
      failure("conflict", "The discussion went on after this turn failed, so it is not retried."),
    );
    const session = await readySession(host);

    await session.retryFailedRun("r-failed");

    expect(session.getSnapshot().runFailureActionFailure).toContain("The discussion went on");
    expect(session.getSnapshot().runFailureBusy).toBe(false);
  });

  it("dismisses the failure through the core and reads the discussion again", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    host.api.conversationSnapshot = () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: null,
        latest_run_id: "r-failed",
        latest_run_failure_dismissed: true,
      } as ConversationSnapshot);

    await session.dismissRunFailure("r-failed");
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(host.calls.dismissed).toEqual(["r-failed"]);
    expect(session.getSnapshot().latestRunFailureDismissed).toBe(true);
    expect(session.getSnapshot().runFailureBusy).toBe(false);
  });

  it("shows why a dismissal was refused", async () => {
    const host = fakeApi();
    host.api.dismissRunFailure = () =>
      Promise.reject(failure("conflict", "Only a failed run can be dismissed."));
    const session = await readySession(host);

    await session.dismissRunFailure("r1");

    expect(session.getSnapshot().runFailureActionFailure).toContain("Only a failed run can be dismissed.");
  });
});

describe("Edit on a queued request", () => {
  it("puts the withdrawn request's text into the draft, before anything already typed", async () => {
    const session = await readySession(fakeApi());
    await session.restoreQueued("Tighten the cancellation rules");
    expect(session.getSnapshot().projection.text).toBe("Tighten the cancellation rules");

    session.setProjection({ text: "And the retry wording", mentions: [] });
    await session.restoreQueued("Queued earlier");
    expect(session.getSnapshot().projection.text).toBe("Queued earlier\n\nAnd the retry wording");
  });
});

describe("Stopping the discussion's turn", () => {
  it("drops why a Stop failed once that turn has ended", async () => {
    const host = fakeApi();
    const running = (activeRunId: string | null) =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: activeRunId,
        latest_run_id: "r1",
      } as ConversationSnapshot);
    host.api.conversationSnapshot = () => running("r1");
    host.api.stopAgent = () => Promise.reject(failure("conflict", "The provider did not answer."));
    const session = await readySession(host);

    await session.stopRun();
    expect(session.getSnapshot().stopFailure).toContain("The provider did not answer.");

    host.api.conversationSnapshot = () => running(null);
    session.requestState();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().stopFailure).toBeNull();
  });

  it("stops the second agent too while the turn's stop is still in flight", async () => {
    const host = fakeApi();
    host.api.conversationSnapshot = () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: "main",
        latest_run_id: "main",
        companion: {
          companion: { model: { provider: "claude", model_id: "opus" }, reasoning_effort: null },
          may_add: true,
          providers: ["claude"],
          working_run_id: "second",
          failed_run: null,
          can_continue: false,
        },
      } as unknown as ConversationSnapshot);
    const stopped: string[] = [];
    host.api.stopAgent = (runId) => {
      stopped.push(runId);
      return new Promise(() => undefined);
    };
    const session = await readySession(host);
    void session.stopRun();
    void session.stopRun();
    session.setTo({ kind: "second_agent" });
    void session.stopRun();
    expect(stopped).toEqual(["main", "second"]);
  });
});

describe("Sending while the discussion's turn runs", () => {
  /** A discussion whose own turn `r1` is running; records what each send asked the core. */
  async function runningSession() {
    const host = fakeApi();
    const queued: FollowUpRequest[] = [];
    const submitted: SubmitRequest[] = [];
    let saved = draft;
    host.api.conversationSnapshot = () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: "r1",
        latest_run_id: "r1",
      } as ConversationSnapshot);
    host.api.saveDraft = (_id, expected, title, body) => {
      saved = { ...draft, revision: expected + 1, title, body };
      return Promise.resolve(saved);
    };
    host.api.readDraft = () => Promise.resolve({ ...saved, revision: saved.revision + 1, body: "" });
    host.api.queueFollowUp = (request) => {
      queued.push(request);
      return Promise.resolve({
        Queued: {
          submission_id: request.submission_id,
          draft_id: request.draft_id,
          draft_revision: request.draft_revision,
          conversation_id: "c1",
          follow_up_id: "f1",
        },
      });
    };
    host.api.submitAndAct = (request) => {
      submitted.push(request);
      return Promise.resolve({
        submission_id: request.submission_id,
        draft_id: request.draft_id,
        draft_revision: request.draft_revision,
        conversation_id: "c1",
        message_id: "m2",
        action: { Steered: { run_id: "r1" } },
      });
    };
    host.api.composerStateForDraft = () => Promise.resolve({ ...state, turn_run_id: "r1" });
    const session = await readySession(host);
    expect(session.getSnapshot().activeRunId).toBe("r1");
    return { session, queued, submitted };
  }

  it("keeps the message for the next turn by default and clears the draft", async () => {
    const { session, queued, submitted } = await runningSession();
    session.setProjection({ text: "Then check the README", mentions: [] });
    await session.submit();

    expect(submitted).toEqual([]);
    expect(queued).toHaveLength(1);
    // A message to your agent is a Request edit follow-up (SPEC-020 D2).
    expect(queued[0]).toMatchObject({ answer_only: false, draft_revision: 2, choice: null, steer: false });
    expect(session.getSnapshot().projection.text).toBe("");
    expect(session.getSnapshot().submissionPending).toBe(false);
  });

  it("steers the running turn when asked with a follow-up handed to it at once", async () => {
    const { session, queued, submitted } = await runningSession();
    session.setProjection({ text: "Stop editing the rules", mentions: [] });
    await session.submit("steer");

    expect(submitted).toEqual([]);
    expect(queued).toHaveLength(1);
    expect(queued[0]).toMatchObject({ answer_only: false, steer: true });
  });
});

describe("diagram repair composer", () => {
  const model = { model: { provider: "codex" as const, model_id: "repair-model" }, reasoning_effort: "high" };
  const inline = { ...draft, scope: "Inline" as const, conversation_id: null };
  function repairSession() {
    const host = fakeApi();
    let saved = inline;
    const save = vi.fn((_id: string, revision: number, title: string, body: string) => {
      saved = { ...saved, revision: revision + 1, title, body };
      return Promise.resolve(saved);
    });
    host.api.saveDraft = save;
    host.api.saveComposerPreferences = vi.fn().mockResolvedValue(null);
    host.api.readDraft = () => Promise.resolve(saved);
    host.api.composerStateForDraft = () => Promise.resolve(state);
    const submit = vi.fn().mockRejectedValue(failure("outcome_unknown", "Reply lost"));
    host.api.submitAndAct = submit;
    let count = 0;
    const session = new ComposerSession(
      inline,
      { api: host.api, newId: () => `repair-${String(++count)}`, later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    return { session, host, save, submit };
  }
  it("saves the repair title, source-safe prompt and agent choices, and retries an unknown submission with its original identity", async () => {
    const { session, host, save, submit } = repairSession();
    await session.load();
    expect(session.prepareDiagramRepair("Unexpected token", model)).toBe(true);
    await session.submit();
    expect(save).toHaveBeenCalledWith(
      "d1",
      1,
      "Fix Mermaid diagram",
      "Fix the anchored Mermaid diagram so it renders. Preserve its intended meaning and propose the smallest source change for review. The renderer reported this error:\n\nUnexpected token",
    );
    expect(host.api.saveComposerPreferences).toHaveBeenCalledWith(
      "d1",
      expect.objectContaining({ to: ownAgent, model }),
    );
    expect(submit).toHaveBeenCalledWith(
      expect.objectContaining({
        to: ownAgent,
        answer_only: false,
        choice: { ...model, integrations: null },
      }),
    );
    expect(session.getSnapshot().submissionPending).toBe(true);
    expect(session.getSnapshot().projection.text).toContain("Unexpected token");
    expect(session.prepareDiagramRepair("Second error", model)).toBe(false);
    const original = submit.mock.calls[0]?.[0] as SubmitRequest;
    await session.submit();
    expect(submit.mock.calls[1]?.[0]).toEqual(original);
  });
  it("keeps the generated input after a save failure and does not submit it", async () => {
    const { session, host, submit } = repairSession();
    host.api.saveDraft = vi.fn().mockRejectedValue(new Error("Disk unavailable"));
    await session.load();
    session.prepareDiagramRepair("Parse failed", model);
    await session.submit();
    expect(submit).not.toHaveBeenCalled();
    expect(session.getSnapshot().unsaved).toBe(true);
    expect(session.getSnapshot().projection.text).toContain("Parse failed");
    expect(session.getSnapshot().failure).toContain("draft could not be saved");
  });
  it("never replaces a person's existing text or converts a posted/global composer into repair", async () => {
    const { session } = repairSession();
    await session.load();
    session.setProjection({ text: "My draft", mentions: [] });
    expect(session.prepareDiagramRepair("Error", model)).toBe(false);
    expect(session.getProjection().text).toBe("My draft");
    const posted = await readySession(fakeApi());
    expect(posted.prepareDiagramRepair("Error", model)).toBe(false);
  });
});

describe("the Access chip", () => {
  /** A posted discussion whose core says it runs at `state.access`; records every saved choice. */
  async function accessSession(answer: ComposerState = state) {
    const host = fakeApi();
    const preferences: ComposerPreferences[] = [];
    // The core stores what a save says, so its next answer describes it.
    let stored = answer;
    host.api.saveComposerPreferences = (_id, chosen) => {
      preferences.push(chosen);
      stored = {
        ...stored,
        commands_allowed: chosen.commands_allowed ?? false,
        app_screenshots_allowed: chosen.app_screenshots_allowed ?? false,
      };
      return Promise.resolve(null);
    };
    host.api.composerStateForDraft = () => Promise.resolve(stored);
    let counter = 0;
    const session = new ComposerSession(
      draft,
      { api: host.api, newId: () => `id-${String((counter += 1))}`, later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));
    return { session, preferences };
  }

  it("shows what the core says the next turn runs in until the discussion chooses its own, and saves the choice", async () => {
    const { session, preferences } = await accessSession({ ...state, mode: "auto_review" });
    expect(session.getSnapshot().mode).toBeNull();
    expect(session.getSnapshot().knownAccess).toMatchObject({
      mode: "auto_review",
    });
    session.setMode("full_access");
    expect(session.getSnapshot()).toMatchObject({
      mode: "full_access",
    });
    await session.save();
    expect(preferences.at(-1)).toMatchObject({
      mode: "full_access",
      commands_allowed: false,
    });
    session.followDefaults();
    await session.save();
    expect(preferences.at(-1)).toMatchObject({ mode: null });
  });

  it("takes the commands allowance from the core's answer and can only turn it off", async () => {
    const { session, preferences } = await accessSession({ ...state, commands_allowed: true });
    expect(session.getSnapshot().commandsAllowed).toBe(true);
    // An allowance an approval card set is stored already: nothing is saved to learn about it.
    await session.save();
    expect(preferences).toEqual([]);
    session.turnOffCommandsAllowed();
    expect(session.getSnapshot().commandsAllowed).toBe(false);
    await session.save();
    expect(preferences.at(-1)).toMatchObject({ commands_allowed: false });
    // The state read that follows the save describes the stored choice: the allowance stays off.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().commandsAllowed).toBe(false);
  });

  it("learns the app screenshot grant from the core and revokes it without altering Full access", async () => {
    const { session, preferences } = await accessSession({
      ...state,
      mode: "full_access",
      app_screenshots_allowed: true,
    });
    expect(session.getSnapshot().appScreenshotsAllowed).toBe(true);
    await session.save();
    expect(preferences).toEqual([]);
    session.turnOffAppScreenshotsAllowed();
    expect(session.getSnapshot().appScreenshotsAllowed).toBe(false);
    expect(session.getSnapshot().knownAccess?.app_screenshots_allowed).toBe(true);
    await session.save();
    expect(preferences.at(-1)).toMatchObject({ app_screenshots_allowed: false });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().appScreenshotsAllowed).toBe(false);
    expect(session.getSnapshot().knownAccess?.app_screenshots_allowed).toBe(false);
    expect(session.getSnapshot().knownAccess?.mode).toBe("full_access");
  });
});

describe("the To chip", () => {
  /** A posted discussion with no turn running; records each submission and saved choice, and clears the draft after a send. */
  async function postingSession(start: Draft = draft) {
    const host = fakeApi();
    const submitted: SubmitRequest[] = [];
    const preferences: ComposerPreferences[] = [];
    let saved = start;
    host.api.saveDraft = (_id, expected, title, body) => {
      saved = { ...saved, revision: expected + 1, title, body };
      return Promise.resolve(saved);
    };
    host.api.saveComposerPreferences = (_id, chosen) => {
      preferences.push(chosen);
      return Promise.resolve(null);
    };
    host.api.readDraft = () => Promise.resolve({ ...saved, revision: saved.revision + 1, body: "" });
    host.api.composerStateForDraft = () => Promise.resolve(state);
    host.api.submitAndAct = (request) => {
      submitted.push(request);
      return Promise.resolve({
        submission_id: request.submission_id,
        draft_id: request.draft_id,
        draft_revision: request.draft_revision,
        conversation_id: "c1",
        message_id: "m2",
        action: { TurnStarted: { run_id: "r2" } },
      });
    };
    let counter = 0;
    const session = new ComposerSession(
      start,
      { api: host.api, newId: () => `id-${String((counter += 1))}`, later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));
    return { session, host, submitted, preferences };
  }

  it("posts the first message as an Answer when its chosen provider's capability read is still pending", async () => {
    const { session, host, submitted } = await postingSession({ ...draft, conversation_id: null });
    const model = { model: { provider: "antigravity", model_id: "gemini" }, reasoning_effort: "default" } as const;
    let finish!: (result: ComposerState) => void;
    const reading = new Promise<ComposerState>((resolve) => { finish = resolve; });
    host.api.composerStateForDraft = () => reading;
    session.setModel(model);
    session.setProjection({ text: "Why does the retry stop?", mentions: [] });
    expect(session.getSnapshot().state).toBeNull();
    const sending = session.submit();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(submitted).toHaveLength(0);
    finish({ ...state, selection: model, agent_mode_unavailable: "ProviderAnswersOnly" });
    await sending;
    expect(submitted).toHaveLength(1);
    expect(submitted[0]).toMatchObject({ choice: model, answer_only: true });
  });

  it("pins typed extension commands before submitting and retains the draft when validation fails", async () => {
    const { session, host, submitted } = await postingSession();
    const source = "[/event-demo:design](peer-command:event-demo/design)";
    const bodies: string[] = [];
    const save = host.api.saveDraft;
    host.api.saveDraft = (id, revision, title, body) => {
      bodies.push(body);
      return save(id, revision, title, body);
    };
    host.api.prepareSkillMentions = vi.fn(() => Promise.resolve(`${source} Retries`));
    host.api.locateExtensionCommands = () =>
      Promise.resolve([
        {
          plugin_id: "event-demo",
          name: "design",
          label: "/event-demo:design",
          start_utf8: 0,
          end_utf8: source.length,
          start_utf16: 0,
          end_utf16: source.length,
        },
      ]);
    session.setProjection({ text: "/event-demo:design Retries", mentions: [] });
    await session.submit();
    expect(bodies).toEqual(["/event-demo:design Retries", `${source} Retries`]);
    expect(submitted).toHaveLength(1);
    host.api.prepareSkillMentions = vi.fn().mockRejectedValue(new Error("Event demo viewer is disabled"));
    session.setProjection({ text: "/event-demo:design Failures", mentions: [] });
    await session.submit();
    expect(submitted).toHaveLength(1);
    expect(session.getProjection().text).toBe("/event-demo:design Failures");
    expect(session.getSnapshot().failure).toContain("Event demo viewer is disabled");
  });

  it("stays where it was put: every message goes to your agent as a Request edit until Chat is chosen (SCN-392)", async () => {
    const { session, submitted } = await postingSession();
    session.setProjection({ text: "Add a rule that retries stop on a hard failure", mentions: [] });
    await session.submit();
    session.setProjection({ text: "What about timeouts?", mentions: [] });
    await session.submit();
    expect(session.getSnapshot().to).toEqual(ownAgent);
    session.address(toggleChat);
    session.setProjection({ text: "Jana, agreed.", mentions: [] });
    await session.submit();
    expect(submitted.map((request) => request.to)).toEqual([ownAgent, ownAgent, chat]);
    // Chat runs no agent (REQ-128.2).
    expect(submitted[2]).toMatchObject({ choice: null, answer_only: false });
  });

  it("saves the canvas command as message text and uses its target only for the first send", async () => {
    const { session, host, submitted } = await postingSession();
    const savedBodies: string[] = [];
    const save = host.api.saveDraft;
    host.api.saveDraft = (id, revision, title, body) => {
      savedBodies.push(body);
      return save(id, revision, title, body);
    };
    const canvasSend = vi.fn((request: SubmitRequest) => host.api.submitAndAct(request));
    host.api.submitDesignScreen = canvasSend;
    const canvas = { canvas_path: "app.canvas", beside: "checkout" };
    session.requestScreen(canvas);
    await session.submit();
    session.setProjection({ text: "/design Refine the confirmation screen", mentions: [] });
    await session.submit();
    expect(canvasSend).toHaveBeenCalledExactlyOnceWith(submitted[0], canvas);
    expect(submitted).toHaveLength(2);
    expect(savedBodies).toEqual([
      '/design Add a screen to the canvas "app.canvas" beside node "checkout". ',
      "/design Refine the confirmation screen",
    ]);
    expect(session.getSnapshot().failure).toBeNull();
  });

  it("sends a message under /ask as an Answer turn, once, with /ask kept in its text", async () => {
    const { session, submitted } = await postingSession({
      ...draft,
      composer_preferences: { to: chat, model: null },
    });
    session.setProjection({ text: "/ask ", mentions: [] });
    expect(session.getSnapshot()).toMatchObject({ to: ownAgent, answerOnly: true });
    session.setProjection(
      editProjectionAt(session.getProjection(), `${session.getProjection().text}what changed?`).projection,
    );
    expect(session.getProjection().text).toBe("/ask what changed?");
    await session.submit();
    session.setProjection({ text: "Then change it", mentions: [] });
    await session.submit();
    expect(submitted.map((request) => [request.to, request.answer_only])).toEqual([
      [ownAgent, true],
      [ownAgent, false],
    ]);
    expect(session.getSnapshot().answerOnly).toBe(false);
    // Removing the word from the text, or the menu's Answer only, ends it.
    session.setProjection({ text: "/ask why", mentions: [] });
    session.setAnswerOnly(false);
    expect(session.getSnapshot()).toMatchObject({ answerOnly: false, projection: { text: "why" } });
  });

  it("sets To from /chat, /agent and a typed @agent, and saves it with the discussion (REQ-128.3)", async () => {
    const { session, preferences } = await postingSession();
    session.setProjection({ text: "/chat ", mentions: [] });
    expect(session.getSnapshot().to).toEqual(chat);
    expect(session.getProjection().text).toBe("");
    session.setProjection({ text: "/agent ", mentions: [] });
    expect(session.getSnapshot().to).toEqual(ownAgent);
    session.address(toggleChat);
    session.setProjection({ text: "@agent look", mentions: [] });
    expect(session.getSnapshot().to).toEqual(ownAgent);
    expect(session.getProjection()).toEqual({ text: "look", mentions: [] });
    session.setTo(chat);
    await session.save();
    expect(preferences.at(-1)).toEqual({
      to: chat,
      model: null,
      mode: null,
      commands_allowed: false,
      app_screenshots_allowed: false,
    });
  });

  it("takes your agent silently when the core moved To from an unreachable person's agent (D10, SPEC-035 A12)", async () => {
    const { session, host, preferences } = await postingSession({
      ...draft,
      composer_preferences: { to: personAgent(jana), model: null },
    });
    const notice = { Offline: { person: jana } };
    host.api.composerStateForDraft = () => Promise.resolve({ ...state, to: ownAgent, to_notice: notice });
    session.requestState();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(session.getSnapshot().to).toEqual(ownAgent);
    await session.save();
    expect(preferences.at(-1)).toMatchObject({ to: ownAgent });
  });
});

describe("a request for another person's agent (REQ-115.2)", () => {
  it("posts the message marked for that agent as a Request edit, runs nothing here, and stays on it", async () => {
    const host = fakeApi();
    const submitted: SubmitRequest[] = [];
    let saved = draft;
    host.api.saveDraft = (_id, expected, title, body) => {
      saved = { ...saved, revision: expected + 1, title, body };
      return Promise.resolve(saved);
    };
    host.api.saveComposerPreferences = () => Promise.resolve(null);
    host.api.readDraft = () => Promise.resolve({ ...saved, revision: saved.revision + 1, body: "" });
    host.api.submitAndAct = (request) => {
      submitted.push(request);
      return Promise.resolve({
        submission_id: request.submission_id,
        draft_id: request.draft_id,
        draft_revision: request.draft_revision,
        conversation_id: "c1",
        message_id: "m2",
        action: "Posted",
      } as unknown as SubmitReceipt);
    };
    let counter = 0;
    const session = new ComposerSession(
      draft,
      { api: host.api, newId: () => `id-${String((counter += 1))}`, later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));

    session.setProjection({ text: "@Ja", mentions: [] });
    session.address((current) => chooseOtherAgent(current, 0, 3, jana));
    expect(session.getSnapshot().to).toEqual(personAgent(jana));
    session.setProjection(editProjectionAt(session.getProjection(), "check REQ-012").projection);
    await session.submit();
    expect(submitted[0]).toMatchObject({ to: personAgent(jana), answer_only: false, choice: null });
    session.setProjection({ text: "/ask why?", mentions: [] });
    await session.submit();
    expect(submitted[1]).toMatchObject({ to: personAgent(jana), answer_only: true });
    expect(session.getSnapshot().to).toEqual(personAgent(jana));
  });
});

describe("Visible to", () => {
  it("applies the core's choice and the default recipient of the new audience, and keeps a refusal visible", async () => {
    const host = fakeApi();
    const unposted: Draft = {
      ...draft,
      conversation_id: null,
      composer_preferences: { ...draft.composer_preferences, to: chat },
    };
    const chosen: string[] = [];
    let refuse = false;
    host.api.saveDraft = (_id, _revision, title, body) => Promise.resolve({ ...unposted, title, body });
    host.api.composerStateForDraft = () => Promise.resolve({ ...state, offers_visibility_choice: true });
    host.api.setDraftVisibility = (_id, visibility) => {
      chosen.push(visibility);
      if (refuse) return Promise.reject(failure("invalid_input", "Not shared"));
      return Promise.resolve({
        ...unposted,
        visibility,
        composer_preferences: { ...unposted.composer_preferences, to: ownAgent },
      });
    };
    const session = new ComposerSession(
      unposted,
      { api: host.api, newId: () => "id", later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));

    await session.setVisibility("OnlyMe");
    expect(chosen).toEqual(["OnlyMe"]);
    expect(session.getSnapshot().draft.visibility).toBe("OnlyMe");
    expect(session.getSnapshot().to).toEqual(ownAgent);
    expect(session.getSnapshot().failure).toBeNull();

    refuse = true;
    await session.setVisibility("Everyone");
    expect(session.getSnapshot().draft.visibility).toBe("OnlyMe");
    expect(session.getSnapshot().failure).toBe("Visibility not changed: Not shared");
  });
});

describe("Attachments", () => {
  const stored = (id: string, name: string) => ({
    id,
    name,
    media_type: "application/pdf",
    bytes: 3,
    width: null,
    height: null,
    digest: id.repeat(64).slice(0, 64),
  });
  const released: string[] = [];
  const files = {
    prepare: (file: File) => Promise.resolve(file),
    previewUrl: (file: Blob) => `blob:${file instanceof File ? file.name : "preview"}`,
    releasePreview: (url: string) => {
      released.push(url);
    },
  };

  it("adds files and saves typed text one after another from the revision each leaves, losing no text", async () => {
    const host = fakeApi();
    const calls: string[] = [];
    // The core's draft: each call must name the revision the one before it returned.
    let head = { ...draft, revision: 1 };
    const next = (change: Partial<Draft>): Draft => {
      head = { ...head, ...change, revision: head.revision + 1 };
      return head;
    };
    host.api.saveDraft = (_id, expected, title, body) => {
      calls.push(`save@${String(expected)}`);
      if (expected !== head.revision) return Promise.reject(failure("conflict", "stale"));
      return Promise.resolve(next({ title, body }));
    };
    host.api.addDraftAttachment = async (_id, expected, name) => {
      calls.push(`add ${name}@${String(expected)}`);
      await new Promise((resolve) => setTimeout(resolve, 5));
      if (expected !== head.revision) throw failure("conflict", "stale");
      return next({ attachments: [...head.attachments, stored(String(head.attachments.length + 1), name)] });
    };
    let counter = 0;
    const session = new ComposerSession(
      draft,
      {
        api: host.api,
        newId: () => `id-${String((counter += 1))}`,
        later: () => () => undefined,
        attachmentFiles: files,
      },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();

    session.addAttachments([new File(["a"], "a.pdf"), new File(["b"], "b.pdf")], false);
    expect(session.getSnapshot().pendingAttachments.map((item) => item.name)).toEqual(["a.pdf", "b.pdf"]);
    session.setProjection({ text: "Look at these", mentions: [] });
    await session.save();

    expect(calls).toEqual(["add a.pdf@1", "add b.pdf@2", "save@3"]);
    const snapshot = session.getSnapshot();
    expect(snapshot.pendingAttachments).toEqual([]);
    expect(snapshot.draft.attachments.map((item) => item.name)).toEqual(["a.pdf", "b.pdf"]);
    expect(snapshot.draft.body).toBe("Look at these");
    expect(snapshot.projection.text).toBe("Look at these");
    expect(snapshot.attachmentFailure).toBeNull();
  });

  it("keeps a stored image's local picture until its tile has loaded the stored one, and lets go of a removed one's", async () => {
    released.length = 0;
    const host = fakeApi();
    let head = { ...draft, revision: 1 };
    host.api.addDraftAttachment = (_id, _expected, name) => {
      head = {
        ...head,
        revision: head.revision + 1,
        attachments: [
          ...head.attachments,
          { ...stored(String(head.attachments.length + 1), name), width: 4, height: 4 },
        ],
      };
      return Promise.resolve(head);
    };
    host.api.removeDraftAttachment = (_id, _expected, attachmentId) => {
      head = {
        ...head,
        revision: head.revision + 1,
        attachments: head.attachments.filter((item) => item.id !== attachmentId),
      };
      return Promise.resolve(head);
    };
    const session = new ComposerSession(
      draft,
      { api: host.api, newId: () => "id", later: () => () => undefined, attachmentFiles: files },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    session.addAttachments(
      [new File(["x"], "a.png", { type: "image/png" }), new File(["y"], "b.png", { type: "image/png" })],
      false,
    );
    await session.save();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect([...session.getSnapshot().attachmentPreviews]).toEqual([
      ["1", "blob:a.png"],
      ["2", "blob:b.png"],
    ]);
    expect(released).toEqual([]);

    session.releaseAttachmentPreview("1");
    expect(released).toEqual(["blob:a.png"]);
    session.removeAttachment("2");
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(released).toEqual(["blob:a.png", "blob:b.png"]);
    expect(session.getSnapshot().attachmentPreviews.size).toBe(0);
  });

  it("names a pasted screenshot image.png, image-1.png and refuses what the limits or the discussion do not take", async () => {
    const host = fakeApi();
    const added: string[] = [];
    host.api.addDraftAttachment = (_id, expected, name) => {
      added.push(name);
      return Promise.resolve({ ...draft, revision: expected + 1, attachments: [stored("a", name)] });
    };
    const session = new ComposerSession(
      draft,
      { api: host.api, newId: () => "id", later: () => () => undefined, attachmentFiles: files },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));

    session.addAttachments(
      [
        new File(["x"], "image.png", { type: "image/png" }),
        new File(["y"], "image.png", { type: "image/png" }),
        new File([], "empty.txt"),
      ],
      true,
    );
    expect(session.getSnapshot().pendingAttachments.map((item) => item.name)).toEqual([
      "image.png",
      "image-1.png",
    ]);
    expect(session.getSnapshot().attachmentFailure).toBe("empty.txt wasn’t added: it is empty.");
    await session.save();
    expect(added).toEqual(["image.png", "image-1.png"]);

    // A guest in a shared discussion adds nothing and is told why.
    host.api.composerStateForDraft = () =>
      Promise.resolve({ ...state, attachments_unavailable: "JoinedSharedDiscussion" });
    session.requestState();
    await new Promise((resolve) => setTimeout(resolve, 0));
    session.addAttachments([new File(["z"], "z.pdf")], false);
    expect(added).toHaveLength(2);
    expect(session.getSnapshot().attachmentFailure).toMatch(/shared discussion you joined/);
  });
});

describe("Excerpt reply chips", () => {
  const reply = (excerpt: string, note = "") => ({
    source_message_id: "m1",
    excerpt,
    note,
    source_withdrawn: false,
  });

  /** A host that keeps the draft's chips as the core does: added last, edited and removed by position. */
  function chipHost() {
    const host = fakeApi();
    let head: Draft = { ...draft, revision: 1 };
    host.api.addDraftExcerptReply = (_id, expected, source, excerpt, note) => {
      if (expected !== head.revision) return Promise.reject(failure("conflict", "stale"));
      head = {
        ...head,
        revision: head.revision + 1,
        excerpt_replies: [
          ...head.excerpt_replies,
          { source_message_id: source, excerpt, note, source_withdrawn: false },
        ],
      };
      return Promise.resolve(head);
    };
    host.api.updateDraftExcerptReplyNote = (_id, _expected, index, note) => {
      head = {
        ...head,
        revision: head.revision + 1,
        excerpt_replies: head.excerpt_replies.map((item, at) => (at === index ? { ...item, note } : item)),
      };
      return Promise.resolve(head);
    };
    host.api.removeDraftExcerptReply = (_id, _expected, index) => {
      head = {
        ...head,
        revision: head.revision + 1,
        excerpt_replies: head.excerpt_replies.filter((_item, at) => at !== index),
      };
      return Promise.resolve(head);
    };
    const session = new ComposerSession(
      draft,
      { api: host.api, newId: () => "id", later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    return { session, host, head: () => head };
  }

  it("keeps chips in the order they were added, edits a note and removes one by position", async () => {
    const { session } = chipHost();
    await session.load();
    await session.addExcerptReply("m1", "first", "why?");
    await session.addExcerptReply("m1", "second", "");
    await session.updateExcerptReplyNote(1, "and this?");
    expect(session.getSnapshot().draft.excerpt_replies.map(({ excerpt, note }) => [excerpt, note])).toEqual([
      ["first", "why?"],
      ["second", "and this?"],
    ]);

    await session.removeExcerptReply(0);
    expect(session.getSnapshot().draft.excerpt_replies).toEqual([reply("second", "and this?")]);
  });

  it("continues from the draft's head when another editor saved first, and shows a refusal", async () => {
    const { session, host, head } = chipHost();
    await session.load();
    const add = host.api.addDraftExcerptReply;
    let refused = 0;
    host.api.addDraftExcerptReply = (id, _expected, source, excerpt, note) => {
      refused += 1;
      return refused === 1
        ? Promise.reject(failure("conflict", "stale"))
        : add(id, head().revision, source, excerpt, note);
    };
    host.api.readDraft = () => Promise.resolve(head());
    await session.addExcerptReply("m1", "kept", "");
    expect(session.getSnapshot().draft.excerpt_replies).toHaveLength(1);

    host.api.addDraftExcerptReply = () =>
      Promise.reject(failure("limit", "A message can quote at most 20 excerpts."));
    await session.addExcerptReply("m1", "one too many", "");
    expect(session.getSnapshot().draft.excerpt_replies).toHaveLength(1);
    expect(session.getSnapshot().attachmentFailure).toMatch(/at most 20/);
  });
});

describe("the second agent of a discussion", () => {
  const second = {
    companion: { model: { provider: "claude", model_id: "opus" }, reasoning_effort: "high" },
    may_add: true,
    working_run_id: "second",
    failed_run: null,
    can_continue: false,
  };
  function secondHost() {
    const host = fakeApi();
    host.api.conversationSnapshot = () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: null,
        latest_run_id: null,
        companion: second,
      } as ConversationSnapshot);
    return host;
  }

  it("is stopped by its own run and says why it could not be removed", async () => {
    const host = secondHost();
    const stopped: string[] = [];
    host.api.stopAgent = (runId) => {
      stopped.push(runId);
      return Promise.resolve(null);
    };
    host.api.removeSecondAgent = () => Promise.reject(failure("conflict", "The discussion changed."));
    const session = await readySession(host);
    expect(session.getSnapshot().secondAgent).toEqual(second);
    await session.stopRun();
    expect(stopped).toEqual(["second"]);
    await session.removeSecondAgent();
    expect(session.getSnapshot().failure).toBe("The second agent was not removed: The discussion changed.");
  });

  it("leaves To to your agent when it is gone, but not a recipient chosen meanwhile", async () => {
    for (const [chosen, expected] of [
      [null, "own_agent"],
      ["chat", "chat"],
    ] as const) {
      const host = secondHost();
      host.api.saveDraft = (_id, revision, title, body) =>
        Promise.resolve({ ...draft, revision: revision + 1, title, body });
      const saved: string[] = [];
      host.api.saveComposerPreferences = (_id, preferences) => {
        saved.push(preferences.to.kind);
        return Promise.resolve(null);
      };
      const session = await readySession(host);
      session.setTo({ kind: "second_agent" });
      session.setProjection({ text: "What do you think?", mentions: [] });
      await session.save();
      host.api.conversationSnapshot = () =>
        Promise.resolve({
          conversation: { message_version: 7 },
          active_run_id: null,
          latest_run_id: null,
          companion: { ...second, companion: null, working_run_id: null },
        } as unknown as ConversationSnapshot);
      session.requestState();
      if (chosen !== null) session.setTo({ kind: chosen });
      await vi.waitFor(() => {
        expect(session.getSnapshot().secondAgent?.companion).toBeNull();
      });
      expect(session.getSnapshot().to.kind).toBe(expected);
      expect(session.getSnapshot().projection.text).toBe("What do you think?");
      await session.save();
      expect(saved.at(-1)).toBe(expected);
    }
  });

  it("keeps the draft when a message to it is refused", async () => {
    const host = secondHost();
    host.api.saveDraft = (_id, revision, title, body) =>
      Promise.resolve({ ...draft, revision: revision + 1, title, body });
    host.api.saveComposerPreferences = () => Promise.resolve(null);
    host.api.submitAndAct = () => Promise.reject(failure("conflict", "It still answers another message."));
    const session = await readySession(host);
    session.setTo({ kind: "second_agent" });
    session.setProjection({ text: "What do you think?", mentions: [] });
    void session.submit();
    await vi.waitFor(() => {
      expect(session.getSnapshot().failure).toContain("It still answers another message.");
    });
    expect(session.getSnapshot().projection.text).toBe("What do you think?");
  });
});

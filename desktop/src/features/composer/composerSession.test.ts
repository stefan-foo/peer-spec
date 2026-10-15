import { describe, expect, it, vi } from "vitest";

import type {
  AgentRun,
  ComposerPreferences,
  ComposerState,
  ConversationSnapshot,
  Draft,
  FollowUpRequest,
  Message,
  SubmitReceipt,
  SubmitRequest,
} from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { type ComposerApi, ComposerSession } from "./composerSession";
import { chooseOtherAgent, selectAction, toggleTag } from "./agentAddressing";
import { editProjection } from "./mentionProjection";

const draft: Draft = {
  composer_preferences: { mode: "ask", model: null, automatically_apply_edits: null },
  scope: "Global",
  visibility: "Everyone",
  id: "d1",
  specification_id: "s1",
  project_id: null,
  conversation_id: "c1",
  revision: 1,
  title: "",
  body: "",
};

const state: ComposerState = {
  mode: "ask",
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
  recorded_at: "2026-10-06T10:00:00Z",
} satisfies Message;

/** Your agent's token as the core encodes it. */
const ownAgentPin = "a".repeat(64);
const ownAgentToken = {
  source: `[@agent](peer-agent:${ownAgentPin})`,
  label: "@agent",
  kind: "agent",
  pin: ownAgentPin,
} as const;

const admittedRun = { run_id: "ignored", status: "Preparing" } as AgentRun;

function failure(code: string, message: string): CommandError {
  return new CommandError({ kind: "workbench", failure: { code, message, store_refusal: null } });
}

const janaPin = "b".repeat(64);
const jana = { id: "p-jana", label: "Jana", is_self: false, pin: janaPin };
/** Jana's agent's token as the core encodes it. */
const janaAgentToken = {
  source: `[@Jana's agent](peer-agent:${janaPin})`,
  label: "@Jana's agent",
  kind: "agent",
  pin: janaPin,
} as const;

/** A host with a posted discussion whose agent action the test lets fail or succeed. */
function fakeApi() {
  const calls = { begin: [] as string[], find: 0 };
  const behavior = {
    begin: [] as Array<Error | null>,
    found: null as AgentRun | null,
    findFails: false,
  };
  const never = () => Promise.reject(new Error("not used in this test"));
  const api: ComposerApi = {
    submitAndAct: never,
    submissionReceipt: () => Promise.resolve(null as SubmitReceipt | null),
    queueFollowUp: never,
    editFollowUp: never,
    saveDraft: never,
    readDraft: never,
    saveComposerPreferences: never,
    setDraftVisibility: never,
    composerState: () => Promise.resolve(state),
    composerStateForDraft: never,
    conversationSnapshot: () =>
      Promise.resolve({
        conversation: { message_version: 7 },
        active_run_id: null,
        latest_run_id: null,
      } as ConversationSnapshot),
    latestHumanMessage: () => Promise.resolve(comment),
    beginAgentAction: (_conversation, runId) => {
      calls.begin.push(runId);
      const next = behavior.begin.shift();
      return next === undefined || next === null ? Promise.resolve(admittedRun) : Promise.reject(next);
    },
    findAgentRun: () => {
      calls.find += 1;
      return behavior.findFails ? Promise.reject(new Error("read failed")) : Promise.resolve(behavior.found);
    },
    stopAgent: never,
    locateSkillMentions: () => Promise.resolve([]),
    locatePeerTokens: () => Promise.resolve([]),
    locateReferences: () => Promise.resolve([]),
    encodePeerToken: () => Promise.resolve(ownAgentToken),
    validateSkillMentions: never,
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

describe("Continue conversation", () => {
  it("captures the displayed discussion revision and the newest comment, and admits once", async () => {
    const host = fakeApi();
    const session = await readySession(host);
    expect(session.getSnapshot().latestHuman?.id).toBe("m1");
    expect(session.getSnapshot().messageVersion).toBe(7);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(host.calls.begin).toEqual(["id-1"]);
    expect(session.getSnapshot().pendingAction).toBeNull();
  });

  it("retries a call whose outcome is unknown under the same identity and never as a new run", async () => {
    const host = fakeApi();
    host.behavior.begin.push(failure("outcome_unknown", "The reply was lost."));
    // The core has the run: the identity may be the exact admission.
    host.behavior.found = admittedRun;
    const session = await readySession(host);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));
    const held = session.getSnapshot().pendingAction;
    expect(held?.mayRetire).toBe(false);
    expect(held?.notice?.text).toContain("Agent action was not confirmed: The reply was lost.");

    session.retireAgentAction();
    expect(session.getSnapshot().pendingAction).not.toBeNull();
    session.retryAgentAction();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(host.calls.begin).toEqual(["id-1", "id-1"]);
    expect(session.getSnapshot().pendingAction).toBeNull();
  });

  it("lets an action the core confirmed it never saw be retired, then chosen again with a new identity", async () => {
    const host = fakeApi();
    host.behavior.begin.push(failure("provider_setup_required", "Codex needs its elevated sandbox."));
    const session = await readySession(host);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));
    const held = session.getSnapshot().pendingAction;
    expect(held?.mayRetire).toBe(true);
    expect(held?.notice?.text).toContain("Codex needs its elevated sandbox.");
    // A held action blocks another one until it is retired.
    session.continueConversation();
    expect(host.calls.begin).toEqual(["id-1"]);

    session.retireAgentAction();
    expect(session.getSnapshot().pendingAction).toBeNull();
    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(host.calls.begin).toEqual(["id-1", "id-2"]);
  });

  it("treats an absence it could not confirm as uncertain, not refused", async () => {
    const host = fakeApi();
    host.behavior.begin.push(failure("unavailable", "The core is busy."));
    host.behavior.findFails = true;
    const session = await readySession(host);

    session.continueConversation();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(session.getSnapshot().pendingAction?.mayRetire).toBe(false);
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
          appended: false,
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
    host.api.composerState = () => Promise.resolve({ ...state, turn_run_id: "r1" });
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
    expect(queued[0]).toMatchObject({ mode: "Ask", draft_revision: 2, choice: null, steer: false });
    expect(session.getSnapshot().projection.text).toBe("");
    expect(session.getSnapshot().submissionPending).toBe(false);
  });

  it("steers the running turn when asked with a follow-up handed to it at once", async () => {
    const { session, queued, submitted } = await runningSession();
    session.setProjection({ text: "Stop editing the rules", mentions: [] });
    await session.submit("steer");

    expect(submitted).toEqual([]);
    expect(queued).toHaveLength(1);
    expect(queued[0]).toMatchObject({ mode: "Ask", steer: true });
  });
});

describe("diagram repair composer", () => {
  const model = { model: { provider: "Codex" as const, model_id: "repair-model" }, reasoning_effort: "high" };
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
    host.api.composerStateForDraft = () => Promise.resolve({ ...state, mode: "agent" });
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
      expect.objectContaining({ mode: "agent", model }),
    );
    expect(submit).toHaveBeenCalledWith(
      expect.objectContaining({
        mode: "Agent",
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

describe("the agent tag", () => {
  /** A posted discussion with no turn running; records each submission and clears the draft after it. */
  async function postingSession(start: Draft = draft) {
    const host = fakeApi();
    const submitted: SubmitRequest[] = [];
    const bodies: string[] = [];
    let saved = start;
    host.api.saveDraft = (_id, expected, title, body) => {
      bodies.push(body);
      saved = { ...saved, revision: expected + 1, title, body };
      return Promise.resolve(saved);
    };
    host.api.saveComposerPreferences = () => Promise.resolve(null);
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
    return { session, submitted, bodies };
  }

  it("keeps the tag on for the follow-up and sends a removed tag as a plain message (SCN-344)", async () => {
    const { session, submitted } = await postingSession();
    session.setProjection({ text: "Why?", mentions: [] });
    await session.submit();
    expect(session.tag).toEqual({ tagged: true, action: "ask" });
    session.setProjection({ text: "And this?", mentions: [] });
    await session.submit();
    session.address((current) => ({ ...current, tag: { ...current.tag, tagged: false } }));
    session.setProjection({ text: "Jana, agreed.", mentions: [] });
    await session.submit();
    expect(submitted.map((request) => request.mode)).toEqual(["Ask", "Ask", "Post"]);
    expect(submitted[2]?.choice).toBeNull();
  });

  it("turns a typed /edit into an Edit turn whose text starts with the agent token (SCN-345)", async () => {
    const { session, submitted } = await postingSession();
    // The first `/` reads your agent's token, ready before the command is typed out.
    session.setProjection({ text: "/", mentions: [] });
    await new Promise((resolve) => setTimeout(resolve, 0));
    session.setProjection({ text: "/edit ", mentions: [] });
    session.setProjection(
      editProjection(session.getProjection(), `${session.getProjection().text}tighten REQ-012`),
    );
    expect(session.getProjection().text).toBe("@agent tighten REQ-012");
    await session.submit();
    expect(submitted[0]).toMatchObject({ mode: "Agent" });
    expect(session.getSnapshot().draft.body).toBe("");
  });

  it("turns the tag off when the agent token is deleted from the text (SCN-367)", async () => {
    const { session } = await postingSession();
    session.setProjection({ text: "@", mentions: [] });
    await new Promise((resolve) => setTimeout(resolve, 0));
    session.setProjection(editProjection(session.getProjection(), "@agent "));
    expect(session.getProjection().mentions).toHaveLength(1);
    expect(session.tag.tagged).toBe(true);
    session.setProjection(editProjection(session.getProjection(), "@agen", 5));
    expect(session.getProjection().text).toBe("");
    expect(session.tag.tagged).toBe(false);
  });

  it("leads the message that brings your agent in with its token, once (SCN-369)", async () => {
    const { session, bodies } = await postingSession();
    session.setProjection({ text: "What changed?", mentions: [] });
    await session.submit("default", true);
    session.setProjection({ text: "And then?", mentions: [] });
    await session.submit("default", false);
    expect(bodies).toEqual([`${ownAgentToken.source} What changed?`, "And then?"]);
  });
});

describe("a request for another person's agent (REQ-115.2)", () => {
  /** A posted discussion with no turn running; records each submission and clears the draft after it. */
  async function requestingSession(
    start: Draft = draft,
    locate: ComposerApi["locatePeerTokens"] | null = null,
  ) {
    const host = fakeApi();
    const submitted: SubmitRequest[] = [];
    let saved = start;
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
    if (locate !== null) host.api.locatePeerTokens = locate;
    let counter = 0;
    const session = new ComposerSession(
      start,
      { api: host.api, newId: () => `id-${String((counter += 1))}`, later: () => () => undefined },
      { Specification: { specification_id: "s1" } },
    );
    await session.load();
    await new Promise((resolve) => setTimeout(resolve, 0));
    return { session, submitted, host };
  }

  it("posts the message marked for that person's agent with the chosen action, runs nothing here, and stays tagged for the follow-up", async () => {
    const { session, submitted } = await requestingSession();
    session.setProjection({ text: "@", mentions: [] });
    session.address((current) => chooseOtherAgent(current, 0, 1, janaAgentToken, jana));
    // The stored mode is a plain post: nothing runs on this device.
    expect(session.getSnapshot().mode).toBe("comment");
    expect(session.tag).toEqual({ tagged: true, action: "ask", owner: jana });
    session.address((current) => selectAction(current, "edit"));
    session.setProjection(
      editProjection(session.getProjection(), `${session.getProjection().text}check REQ-012`),
    );
    await session.submit();
    expect(submitted[0]).toMatchObject({
      mode: "Post",
      choice: null,
      request_for: { person_id: "p-jana", action: "edit" },
    });
    expect(session.getSnapshot().draft.body).toBe("");
    expect(session.tag).toEqual({ tagged: true, action: "edit", owner: jana });

    session.setProjection({ text: "And REQ-013?", mentions: [] });
    await session.submit();
    expect(submitted[1]).toMatchObject({
      mode: "Post",
      request_for: { person_id: "p-jana", action: "edit" },
    });

    // Removing the tag makes the next message plain.
    session.address(toggleTag);
    session.setProjection({ text: "Jana, agreed.", mentions: [] });
    await session.submit();
    expect(submitted[2]).toMatchObject({ mode: "Post", request_for: null });
  });

  it("keeps the tag when a saved draft is shown again, because its text holds the agent's token", async () => {
    const body = `${janaAgentToken.source} check REQ-012`;
    const length = janaAgentToken.source.length;
    const { session } = await requestingSession(
      {
        ...draft,
        body,
        composer_preferences: { mode: "comment", model: null, automatically_apply_edits: null },
      },
      () =>
        Promise.resolve([
          {
            kind: "agent",
            pin: janaPin,
            label: "@Jana's agent",
            names_reader: false,
            person: jana,
            start_utf8: 0,
            end_utf8: length,
            start_utf16: 0,
            end_utf16: length,
          },
        ]),
    );
    expect(session.getProjection().text).toBe("@Jana's agent check REQ-012");
    expect(session.tag).toEqual({ tagged: true, action: "ask", owner: jana });
  });

  it("saves the Edit chosen for another person's agent and shows it again with the saved draft", async () => {
    const { session, host } = await requestingSession();
    const saved: ComposerPreferences[] = [];
    host.api.saveComposerPreferences = (_id, preferences) => {
      saved.push(preferences);
      return Promise.resolve(null);
    };
    session.setProjection({ text: "@", mentions: [] });
    session.address((current) => chooseOtherAgent(current, 0, 1, janaAgentToken, jana));
    session.address((current) => selectAction(current, "edit"));
    await session.save();
    expect(saved.at(-1)).toMatchObject({ mode: "comment", request_action: "edit" });

    session.address((current) => selectAction(current, "ask"));
    await session.save();
    expect(saved.at(-1)).toMatchObject({ mode: "comment", request_action: null });
  });

  it("shows Edit again for a saved draft whose preferences carry it", async () => {
    const length = janaAgentToken.source.length;
    const { session } = await requestingSession(
      {
        ...draft,
        body: `${janaAgentToken.source} check REQ-012`,
        composer_preferences: { mode: "comment", model: null, request_action: "edit" },
      },
      () =>
        Promise.resolve([
          {
            kind: "agent",
            pin: janaPin,
            label: "@Jana's agent",
            names_reader: false,
            person: jana,
            start_utf8: 0,
            end_utf8: length,
            start_utf16: 0,
            end_utf16: length,
          },
        ]),
    );
    expect(session.tag).toEqual({ tagged: true, action: "edit", owner: jana });
    expect(session.getSnapshot().unsaved).toBe(false);
  });

  it("sends a plain message and your own agent's tag without a request", async () => {
    const { session, submitted } = await requestingSession();
    session.setProjection({ text: "Why?", mentions: [] });
    await session.submit();
    expect(submitted[0]).toMatchObject({ mode: "Ask", request_for: null });
  });
});

describe("Visible to", () => {
  it("applies the core's choice and the default mode of the new audience, and keeps a refusal visible", async () => {
    const host = fakeApi();
    const unposted: Draft = {
      ...draft,
      conversation_id: null,
      composer_preferences: { ...draft.composer_preferences, mode: "comment" },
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
        composer_preferences: { ...unposted.composer_preferences, mode: "ask" },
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
    expect(session.getSnapshot().mode).toBe("ask");
    expect(session.getSnapshot().failure).toBeNull();

    refuse = true;
    await session.setVisibility("Everyone");
    expect(session.getSnapshot().draft.visibility).toBe("OnlyMe");
    expect(session.getSnapshot().failure).toBe("Visibility not changed: Not shared");
  });
});

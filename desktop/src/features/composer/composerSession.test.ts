import { describe, expect, it } from "vitest";

import type {
  AgentRun,
  ComposerState,
  ConversationSnapshot,
  Draft,
  Message,
  SubmitReceipt,
} from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { type ComposerApi, ComposerSession } from "./composerSession";

const draft: Draft = {
  composer_preferences: { mode: "ask", model: null, automatically_apply_edits: null },
  scope: "Global",
  id: "d1",
  specification_id: "s1",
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
  recorded_at: "2026-10-06T10:00:00Z",
} satisfies Message;

const admittedRun = { run_id: "ignored", status: "Preparing" } as AgentRun;

function failure(code: string, message: string): CommandError {
  return new CommandError({ kind: "workbench", failure: { code, message, store_refusal: null } });
}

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
    saveDraft: never,
    readDraft: never,
    saveComposerPreferences: never,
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
    agentSteering: never,
    messagePageContaining: never,
    locateSkillMentions: () => Promise.resolve([]),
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
    "s1",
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

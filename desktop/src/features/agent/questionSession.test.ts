import { describe, expect, it } from "vitest";

import type { AgentAnswer, AgentQuestionDraft } from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import { type QuestionApi, QuestionSession, answerSaveMilliseconds } from "./questionSession";

function draft(overrides: Partial<AgentQuestionDraft> = {}): AgentQuestionDraft {
  return {
    run_id: "r1",
    request: {
      request_id: "q1",
      is_blocking: true,
      is_async_message: false,
      questions: [
        {
          id: "a",
          header: "Scope",
          question: "Which scope?",
          options: [
            { label: "Narrow", description: "One file" },
            { label: "Wide", description: "All files" },
          ],
          is_secret: false,
          is_other: false,
        },
        { id: "b", header: "", question: "Why?", options: [], is_secret: false, is_other: true },
        { id: "c", header: "", question: "Anything else?", options: [], is_secret: false, is_other: true },
      ],
    },
    revision: 1,
    answers: [],
    submitted: false,
    is_live: true,
    delivery: null,
    answer_message_id: null,
    ...overrides,
  };
}

/** A host that keeps the draft the way the core does: revisions grow by one per save. */
function fakeHost(initial: AgentQuestionDraft) {
  let stored = initial;
  const calls = { save: 0, answer: [] as number[] };
  const failures: Array<Error | null> = [];
  const api: QuestionApi = {
    save: (_run, _request, expectedRevision: number, answers: AgentAnswer[]) => {
      calls.save += 1;
      const failure = failures.shift();
      if (failure !== undefined && failure !== null) return Promise.reject(failure);
      if (expectedRevision !== stored.revision) return Promise.reject(new Error("stale revision"));
      stored = { ...stored, revision: stored.revision + 1, answers };
      return Promise.resolve(stored);
    },
    read: () => Promise.resolve(stored),
    answer: (_run, _request, revision: number) => {
      calls.answer.push(revision);
      stored = { ...stored, submitted: true, delivery: "Delivered" };
      return Promise.resolve(null);
    },
  };
  return { api, calls, failures };
}

/** Timers a test fires by hand. */
function manualTimers() {
  const pending: Array<() => void> = [];
  return {
    later: (action: () => void) => {
      pending.push(action);
      return () => {
        const index = pending.indexOf(action);
        if (index >= 0) pending.splice(index, 1);
      };
    },
    fire: () => {
      for (const action of pending.splice(0)) action();
    },
    get count() {
      return pending.length;
    },
  };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function session(host: ReturnType<typeof fakeHost>, timers = manualTimers(), initial = draft()) {
  return { timers, session: new QuestionSession(initial, { api: host.api, later: timers.later }) };
}

describe("QuestionSession navigation", () => {
  it("moves between questions within bounds and keeps what was typed", () => {
    const { session: form } = session(fakeHost(draft()));
    expect(form.getSnapshot().questionIndex).toBe(0);
    form.previous();
    expect(form.getSnapshot().questionIndex).toBe(0);
    form.next();
    form.next();
    form.next();
    expect(form.getSnapshot().questionIndex).toBe(2);
    form.setAnswer("c", 0, "later");
    form.previous();
    expect(form.getSnapshot().questionIndex).toBe(1);
    expect(form.getSnapshot().values["c"]).toEqual(["later"]);
  });

  it("advances after an option is chosen, but only past a nonempty answer", () => {
    const { session: form } = session(fakeHost(draft()));
    form.advanceAnswered();
    expect(form.getSnapshot().questionIndex).toBe(0);
    form.selectOption("a", "Wide");
    form.advanceAnswered();
    expect(form.getSnapshot().questionIndex).toBe(1);
    form.setAnswer("b", 0, "   ");
    form.advanceAnswered();
    expect(form.getSnapshot().questionIndex).toBe(1);
    form.setAnswer("b", 0, "because");
    form.advanceAnswered();
    expect(form.getSnapshot().questionIndex).toBe(2);
  });
});

describe("QuestionSession saving and sending", () => {
  it("saves after a pause with the draft's revision and never delivers by itself", async () => {
    const host = fakeHost(draft());
    const { session: form, timers } = session(host);
    form.selectOption("a", "Narrow");
    expect(timers.count).toBe(1);
    expect(host.calls.save).toBe(0);

    timers.fire();
    await settle();

    expect(host.calls.save).toBe(1);
    expect(form.getSnapshot().saved.revision).toBe(2);
    expect(form.getSnapshot().hasUnsavedInput).toBe(false);
    expect(host.calls.answer).toEqual([]);
    expect(answerSaveMilliseconds).toBe(150);
  });

  it("ignores a draft read that started before a save or send finished", async () => {
    const host = fakeHost(draft());
    const { session: form, timers } = session(host);
    form.selectOption("a", "Narrow");
    timers.fire();
    await settle();
    expect(form.getSnapshot().saved.revision).toBe(2);

    form.refresh(draft(), true);
    expect(form.getSnapshot().saved.revision).toBe(2);
    expect(form.getSnapshot().values["a"]).toEqual(["Narrow"]);

    form.setAnswer("b", 0, "because");
    form.setAnswer("c", 0, "no");
    await form.submit();
    const stale = { ...form.getSnapshot().saved, submitted: false, delivery: null };
    form.refresh(stale, true);
    expect(form.getSnapshot().saved.submitted).toBe(true);
  });

  it("allows a send only when every question has a nonempty answer, and sends exactly the saved revision", async () => {
    const host = fakeHost(draft());
    const { session: form } = session(host);
    form.selectOption("a", "Narrow");
    form.setAnswer("b", 0, "because");
    expect(form.getSnapshot().canSubmit).toBe(false);
    form.setAnswer("c", 0, "no");
    expect(form.getSnapshot().canSubmit).toBe(true);

    await form.submit();

    // The send flushes what is unsaved first, then names the revision that save produced.
    expect(host.calls.save).toBe(1);
    expect(host.calls.answer).toEqual([2]);
    expect(form.getSnapshot().showsForm).toBe(false);
    expect(form.getSnapshot().deliveryLabel).toBeNull();
  });

  it("keeps the input when a save fails, shows why, and sends nothing until a retry saves", async () => {
    const host = fakeHost(draft());
    host.failures.push(new CommandError({ kind: "ipc", message: "disk busy" }));
    const { session: form } = session(host);
    form.selectOption("a", "Wide");

    await form.flush();

    const failed = form.getSnapshot();
    expect(failed.failure).toContain("Answers not saved");
    expect(failed.values["a"]).toEqual(["Wide"]);
    expect(failed.hasUnsavedInput).toBe(true);

    form.retrySave();
    await form.flush();
    expect(form.getSnapshot().hasUnsavedInput).toBe(false);
    expect(form.getSnapshot().failure).toBeNull();
  });

  it("settles a save whose answer was lost by reading the draft's head", async () => {
    const host = fakeHost(draft());
    const { session: form } = session(host);
    // The core records the save, but the reply is lost.
    const lost = host.api.save;
    host.api.save = async (...args) => {
      await lost(...args);
      throw new Error("connection reset");
    };
    form.selectOption("a", "Narrow");

    await form.flush();

    expect(form.getSnapshot().failure).toBeNull();
    expect(form.getSnapshot().hasUnsavedInput).toBe(false);
  });

  it("refuses to send once the turn that asked has ended, and keeps the answers", async () => {
    const host = fakeHost(draft());
    const { session: form } = session(host);
    form.selectOption("a", "Narrow");
    form.setAnswer("b", 0, "x");
    form.setAnswer("c", 0, "y");
    form.runChanged(false);

    expect(form.getSnapshot().showsForm).toBe(false);
    expect(form.getSnapshot().canEdit).toBe(false);
    await form.submit();
    expect(host.calls.answer).toEqual([]);
  });

  it("sends the answers of an asynchronous question after its turn ended", async () => {
    const asynchronous = draft({
      request: { ...draft().request, is_blocking: false, is_async_message: true },
    });
    const host = fakeHost(asynchronous);
    const { session: form } = session(host, manualTimers(), asynchronous);
    form.runChanged(false);
    form.selectOption("a", "Narrow");
    form.setAnswer("b", 0, "x");
    form.setAnswer("c", 0, "y");

    expect(form.getSnapshot().showsForm).toBe(true);
    expect(form.getSnapshot().canSubmit).toBe(true);
    await form.submit();
    expect(host.calls.answer).toHaveLength(1);
    expect(form.getSnapshot().showsForm).toBe(false);
  });
  it("retries continuation of immutable posted answers without saving or reposting input", async () => {
    const posted = draft({
      request: { ...draft().request, is_blocking: false, is_async_message: true },
      submitted: true,
      delivery: "Posted",
      continuation_pending: true,
      answers: [
        { question_id: "a", answers: ["Narrow"] },
        { question_id: "b", answers: ["x"] },
        { question_id: "c", answers: ["y"] },
      ],
    });
    const host = fakeHost(posted);
    const { session: form } = session(host, manualTimers(), posted);
    form.runChanged(false);
    expect(form.getSnapshot().showsForm).toBe(true);
    expect(form.getSnapshot().canEdit).toBe(false);
    expect(form.getSnapshot().canSubmit).toBe(true);
    await form.submit();
    expect(host.calls.answer).toHaveLength(1);
    expect(host.calls.save).toBe(0);
  });
});

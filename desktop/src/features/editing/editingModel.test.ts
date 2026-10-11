import { describe, expect, it } from "vitest";

import { activity, job } from "./editingFixtures";
import {
  blockerDescription,
  modeChoices,
  pauseAffects,
  pauseSummary,
  pendingJobsOf,
  receiptJobOf,
  waitingJobOf,
} from "./editingModel";

describe("agent modes", () => {
  it("offers the three modes of a specification, in sentence case", () => {
    expect(modeChoices.map((choice) => [choice.value, choice.label])).toEqual([
      ["ParallelSessions", "Separate sessions, edits at the same time"],
      ["SequentialSessions", "Separate sessions, edits in order"],
      ["SingleWorker", "One session"],
    ]);
  });
});

describe("a discussion's requests", () => {
  const snapshot = activity([
    job("old", { conversation_id: "chat", submission_order: 1, state: "Applied" }),
    job("skipped", { conversation_id: "chat", submission_order: 4, state: "Skipped" }),
    job("second", { conversation_id: "chat", submission_order: 3, queue_position: 3 }),
    job("first", { conversation_id: "chat", submission_order: 2, queue_position: 1 }),
    job("other", { conversation_id: "elsewhere", submission_order: 5, queue_position: 2 }),
  ]);

  it("lists the discussion's waiting requests as pending items in queue order", () => {
    expect(pendingJobsOf(snapshot, "chat").map((pending) => pending.job_id)).toEqual(["first", "second"]);
    expect(pendingJobsOf(snapshot, null)).toEqual([]);
    expect(waitingJobOf(snapshot, "chat")?.job_id).toBe("first");
  });

  it("gives a status line only to the newest request that no longer waits", () => {
    expect(receiptJobOf(snapshot, "chat")).toBeNull();
    const ran = activity([
      job("done", { conversation_id: "chat", submission_order: 1, state: "Applied" }),
      job("failed", { conversation_id: "chat", submission_order: 2, state: "Failed" }),
    ]);
    expect(receiptJobOf(ran, "chat")?.job_id).toBe("failed");
    expect(receiptJobOf(ran, "nobody")).toBeNull();
    expect(receiptJobOf(null, "chat")).toBeNull();
  });
});

describe("paused queue", () => {
  const failed = job("failed", { conversation_id: "chat", state: "Failed", can_retry: true });
  const waiting = job("next", { conversation_id: "later", queue_position: 1 });
  const pausedByFailure = activity([failed, waiting], {
    paused: true,
    pause_reason: "RequestFailed",
    needs_attention: true,
    blocker: { job_ids: ["failed"], kind: "NeedsAttention" },
  });

  it("says why a failure paused the queue and offers Retry and a skipping Resume", () => {
    const summary = pauseSummary(pausedByFailure);
    expect(summary).toMatchObject({
      title: "Queue paused: a request failed",
      detail: "Retry the request, or resume with the next one.",
      showJobId: "failed",
      resumeSkips: true,
    });
    expect(summary?.retryJob?.job_id).toBe("failed");
  });

  it("words the restart pause from the core's typed reason, without Retry", () => {
    const summary = pauseSummary(activity([waiting], { paused: true, pause_reason: "Restart" }));
    expect(summary).toMatchObject({
      title: "Queue paused after restart",
      retryJob: null,
      resumeSkips: false,
      showJobId: null,
    });
  });

  it("shows nothing while the queue runs or edits run at the same time", () => {
    expect(pauseSummary(activity([waiting]))).toBeNull();
    expect(
      pauseSummary(activity([], { paused: true, pause_reason: "User", effective_mode: "ParallelSessions" })),
    ).toBeNull();
  });

  it("repeats the indicator only in the discussions the pause affects", () => {
    expect(pauseAffects(pausedByFailure, "chat")).toBe(true);
    expect(pauseAffects(pausedByFailure, "later")).toBe(true);
    expect(pauseAffects(pausedByFailure, "unrelated")).toBe(false);
    expect(pauseAffects(activity([failed, waiting]), "later")).toBe(false);
  });

  it("names a single blocking request by its state and several by their count", () => {
    expect(blockerDescription({ job_ids: ["failed"], kind: "NeedsAttention" }, [failed])).toBe(
      "A request failed",
    );
    expect(blockerDescription({ job_ids: ["a", "b"], kind: "NeedsAttention" }, [failed])).toBe(
      "2 requests need attention",
    );
    expect(blockerDescription({ job_ids: ["x"], kind: "RecoveryRequired" }, [])).toBe(
      "A request needs recovery",
    );
  });
});

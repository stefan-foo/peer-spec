import { describe, expect, it } from "vitest";

import { activity, job } from "./editingFixtures";
import {
  blockerDescription,
  movedBefore,
  movedBy,
  prerequisiteChoices,
  queueOrder,
  receiptJobOf,
  skipLabel,
  waitingJobOf,
  workerContextChoices,
} from "./editingModel";

const waiting = (id: string, position: number, order: number) =>
  job(id, { queue_position: position, submission_order: order });

describe("queue order", () => {
  const jobs = [
    waiting("c", 3, 1),
    waiting("a", 1, 3),
    job("done", { state: "Applied" }),
    waiting("b", 2, 2),
  ];

  it("lists the waiting requests by the position the core gave them", () => {
    expect(queueOrder(jobs)).toEqual(["a", "b", "c"]);
  });

  it("swaps a request with its neighbour and refuses to move past an end", () => {
    const order = queueOrder(jobs);
    expect(movedBy(order, "b", -1)).toEqual(["b", "a", "c"]);
    expect(movedBy(order, "b", 1)).toEqual(["a", "c", "b"]);
    expect(movedBy(order, "a", -1)).toBeNull();
    expect(movedBy(order, "c", 1)).toBeNull();
    expect(movedBy(order, "missing", 1)).toBeNull();
  });

  it("drops a request before another and ignores a drop that changes nothing", () => {
    const order = ["a", "b", "c"];
    expect(movedBefore(order, "c", "a")).toEqual(["c", "a", "b"]);
    expect(movedBefore(order, "a", "c")).toEqual(["b", "a", "c"]);
    expect(movedBefore(order, "b", "c")).toBeNull();
    expect(movedBefore(order, "a", "a")).toBeNull();
  });
});

describe("a discussion's requests", () => {
  const snapshot = activity([
    job("old", { conversation_id: "chat", submission_order: 1, state: "Applied" }),
    job("skipped", { conversation_id: "chat", submission_order: 3, state: "Skipped" }),
    job("newest", { conversation_id: "chat", submission_order: 2, queue_position: 1 }),
    job("other", { conversation_id: "elsewhere", submission_order: 4 }),
  ]);

  it("shows the newest request that was not skipped in the receipt", () => {
    expect(receiptJobOf(snapshot, "chat")?.job_id).toBe("newest");
    expect(receiptJobOf(snapshot, "nobody")).toBeNull();
    expect(receiptJobOf(null, "chat")).toBeNull();
  });

  it("finds the request that holds a place in the queue", () => {
    expect(waitingJobOf(snapshot, "chat")?.job_id).toBe("newest");
    expect(waitingJobOf(snapshot, "elsewhere")).toBeNull();
  });

  it("offers the earlier requests that were not skipped as prerequisites", () => {
    const dependent = job("d");
    const jobs = [job("a"), job("b", { state: "Skipped" }), job("c"), dependent];
    expect(prerequisiteChoices(jobs, dependent).map((choice) => choice.job_id)).toEqual(["a", "c"]);
  });
});

describe("blocked queue", () => {
  const failed = job("failed", { state: "Failed" });

  it("names a single blocking request by its state and several by their count", () => {
    expect(blockerDescription({ job_ids: ["failed"], kind: "NeedsAttention" }, [failed])).toBe(
      "A failed request blocks the queue",
    );
    expect(blockerDescription({ job_ids: ["a", "b"], kind: "NeedsAttention" }, [failed])).toBe(
      "2 requests block the queue",
    );
    expect(blockerDescription({ job_ids: ["x"], kind: "RecoveryRequired" }, [])).toBe(
      "A request needs recovery before the queue can continue",
    );
  });

  it("words the skip action by how many requests it skips", () => {
    expect(skipLabel({ job_ids: ["a"], kind: "NeedsAttention" })).toBe("Skip and resume");
    expect(skipLabel({ job_ids: ["a", "b", "c"], kind: "NeedsAttention" })).toBe("Skip 3 and resume");
  });
});

describe("worker context", () => {
  it("disables Compact, and only Compact, when the provider cannot compact (SCN-252)", () => {
    const choices = workerContextChoices({ next_context_action: null, compact_context: "Unavailable" });
    expect(choices.map((choice) => [choice.compact, choice.disabled])).toEqual([
      [false, false],
      [true, true],
    ]);
  });

  it("keeps Compact available while the core reports a capability or none yet", () => {
    for (const compact_context of ["Available", null] as const) {
      const choices = workerContextChoices({ next_context_action: "Compact", compact_context });
      expect(choices.find((choice) => choice.compact)).toMatchObject({ disabled: false, checked: true });
    }
  });
});

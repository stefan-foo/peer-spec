import { describe, expect, it } from "vitest";

import type { DiscussionSummary } from "../../generated/bindings";
import { activity, job } from "../editing/editingFixtures";
import {
  oneSessionLine,
  oneSessionStatus,
  sessionMeterConversation,
  sessionMeterProvider,
  sessionMeterRuns,
} from "./oneSessionStripModel";

const titles = new Map([["c1", { title: "Naming" } as DiscussionSummary]]);
const inSession = { effective_mode: "SingleWorker", selected_mode: "SingleWorker" } as const;

describe("the One session strip", () => {
  it("is shown only while the specification runs One session", () => {
    expect(oneSessionStatus(null)).toBeNull();
    expect(oneSessionStatus(activity([]))).toBeNull();
    expect(oneSessionStatus(activity([], { selected_mode: "SingleWorker" }))).toBeNull();
  });

  it("names the request in progress and counts the requests in line, in line order", () => {
    const status = oneSessionStatus(
      activity(
        [
          job("later", { mode: "SingleWorker", state: "Queued", session_position: 3, conversation_id: "c3" }),
          job("running", { mode: "SingleWorker", state: "Running", conversation_id: "c1" }),
          job("next", { mode: "SingleWorker", state: "Queued", session_position: 2, conversation_id: "c2" }),
          job("earlier mode", { mode: "SequentialSessions", state: "Queued", queue_position: 3 }),
          job("done", { mode: "SingleWorker", state: "Applied" }),
        ],
        inSession,
      ),
    );
    expect(status?.current?.job_id).toBe("running");
    expect(status?.waiting.map((waiting) => waiting.job_id)).toEqual(["next", "later"]);
    expect(status === null ? null : oneSessionLine(status, titles)).toBe(
      "One session · Working on “Naming” · 2 in line",
    );
  });

  it("names a request whose discussion the list has not loaded by its first line", () => {
    const status = oneSessionStatus(
      activity(
        [job("running", { mode: "SingleWorker", state: "Running", instruction: "\nTighten REQ-077\nmore" })],
        {
          ...inSession,
        },
      ),
    );
    expect(status === null ? null : oneSessionLine(status, titles)).toBe(
      "One session · Working on “Tighten REQ-077”",
    );
  });

  it("reads the shared session's context through the request it works on, else any session request", () => {
    const working = activity(
      [
        job("old", { mode: "SingleWorker", state: "Applied", conversation_id: "c0", submission_order: 1 }),
        job("next", {
          mode: "SingleWorker",
          state: "Queued",
          session_position: 2,
          conversation_id: "c2",
          submission_order: 3,
        }),
        job("running", {
          mode: "SingleWorker",
          state: "Running",
          conversation_id: "c1",
          submission_order: 2,
        }),
        job("other mode", {
          mode: "SequentialSessions",
          state: "Queued",
          conversation_id: "c9",
          submission_order: 4,
        }),
      ],
      inSession,
    );
    expect(sessionMeterConversation(working, titles)).toBe("c1");
    expect(sessionMeterRuns(working)).toEqual(["next", "running", "old"]);

    const idle = activity(
      [job("old", { mode: "SingleWorker", state: "Applied", conversation_id: "c0" })],
      inSession,
    );
    expect(sessionMeterConversation(idle, titles)).toBe("c0");
    expect(sessionMeterConversation(activity([], inSession), titles)).toBe("c1");
    expect(sessionMeterConversation(activity([], inSession), new Map())).toBeNull();
  });

  it("takes the provider of the session's newest request for limits shown before any report", () => {
    const claude = job("new", { mode: "SingleWorker", submission_order: 2 });
    claude.run.requested_model = { provider: "ClaudeCode", model_id: "sonnet" };
    const codex = job("old", { mode: "SingleWorker", submission_order: 1 });
    expect(sessionMeterProvider(activity([codex, claude], inSession))).toBe("ClaudeCode");
    expect(sessionMeterProvider(activity([], inSession))).toBeNull();
  });

  it("says when nothing runs, and when the queue is paused", () => {
    const ready = oneSessionStatus(activity([], inSession));
    const paused = oneSessionStatus(
      activity([job("next", { mode: "SingleWorker", state: "Queued", queue_position: 1 })], {
        ...inSession,
        paused: true,
      }),
    );
    expect(ready === null ? null : oneSessionLine(ready, titles)).toBe("One session · Ready");
    expect(paused === null ? null : oneSessionLine(paused, titles)).toBe("One session · Paused · 1 in line");
  });
});

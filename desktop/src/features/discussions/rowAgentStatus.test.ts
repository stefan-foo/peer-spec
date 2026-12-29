import { describe, expect, it } from "vitest";

import type { DiscussionSummary } from "../../generated/bindings";
import { job } from "../editing/editingFixtures";
import { ordinal } from "../editing/oneSessionModel";
import { rowAgentStatus } from "./rowAgentStatus";

const summary = (overrides: Partial<DiscussionSummary> = {}): DiscussionSummary => ({
  id: "c1",
  specification_id: "s",
  project_id: null,
  scope: "Global",
  visibility: "Everyone",
  may_delete: true,
  title: "Naming",
  ordinal: 1,
  message_version: 1,
  resolution_version: 0,
  read_message_version: 1,
  resolved: false,
  latest_message_ordinal: 1,
  is_unread: false,
  has_unread_agent_reply: false,
  last_activity_at: null,
  preview: null,
  starter: null,
  attention: null,
  group: "Recent",
  design_request: null,
  side_chat_parent: null,
  is_fork: false,
  ...overrides,
});

describe("a row's agent status", () => {
  it("says what needs the person first, with the attention and review tones", () => {
    expect(rowAgentStatus(summary({ attention: "Question" }), [])).toEqual({
      label: "Question",
      description: "Waiting for your answer",
      tone: "attention",
    });
    expect(
      rowAgentStatus(summary({ attention: "Review" }), [
        job("a", { conversation_id: "c1", state: "Running" }),
      ]),
    ).toEqual({ label: "Review", description: "Changes to review", tone: "review" });
    expect(rowAgentStatus(summary({ attention: "RunFailed" }), [])?.tone).toBe("error");
    expect(rowAgentStatus(summary({ attention: "AgentRequest" }), [])).toEqual({
      label: "Approval",
      description: "Waiting for your approval",
      tone: "attention",
    });
  });

  it("says Working for a running request, whether it will answer or edit, then each place in line (SCN-299)", () => {
    const jobs = [
      job("running", { conversation_id: "c1", state: "Running", mode: "SequentialSessions" }),
      job("next", { conversation_id: "c2", state: "Queued", queue_position: 1 }),
      job("later", { conversation_id: "c3", state: "Queued", queue_position: 2 }),
      job("after", { conversation_id: "c4", state: "Queued", queue_position: 3, requires_job_id: "running" }),
    ];
    expect(rowAgentStatus(summary({ id: "c1", group: "Working" }), jobs)).toEqual({
      label: "Working",
      description: "The agent is working",
      tone: "working",
    });
    expect(rowAgentStatus(summary({ id: "c2" }), jobs)).toMatchObject({
      label: "Queued · next",
      tone: "queued",
    });
    expect(rowAgentStatus(summary({ id: "c3" }), jobs)?.label).toBe("Queued · 2nd");
    expect(rowAgentStatus(summary({ id: "c4" }), jobs)).toMatchObject({
      label: "Queued",
      description: "Waits for an earlier request",
    });
  });

  it("says Working for one session's request in progress and gives each waiting request its place", () => {
    const jobs = [
      job("running", { conversation_id: "c1", state: "Running", session_position: 1, mode: "SingleWorker" }),
      job("second", { conversation_id: "c2", state: "Queued", session_position: 2, mode: "SingleWorker" }),
    ];
    expect(rowAgentStatus(summary({ id: "c1" }), jobs)).toMatchObject({
      label: "Working",
      description: "The agent is working in one session",
    });
    expect(rowAgentStatus(summary({ id: "c2" }), jobs)?.label).toBe("Queued · 2nd");
  });

  it("calls a run without a request (an Ask) an answer, and says nothing otherwise", () => {
    expect(rowAgentStatus(summary({ group: "Working" }), [])).toMatchObject({
      label: "Answering",
      tone: "working",
    });
    expect(
      rowAgentStatus(summary({ group: "Recent" }), [
        job("done", { conversation_id: "c1", state: "Applied" }),
      ]),
    ).toBeNull();
    expect(rowAgentStatus(summary({ resolved: true, attention: "Question" }), [])).toBeNull();
  });

  it("spells ordinals", () => {
    expect([1, 2, 3, 4, 11, 12, 13, 21, 22, 101].map(ordinal)).toEqual([
      "1st",
      "2nd",
      "3rd",
      "4th",
      "11th",
      "12th",
      "13th",
      "21st",
      "22nd",
      "101st",
    ]);
  });
});

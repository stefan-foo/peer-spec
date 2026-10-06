import { describe, expect, it } from "vitest";

import type { AgentRun, AgentRunStatus, ChangeNotice, ConversationSnapshot } from "../../generated/bindings";
import { AgentNotificationStore, type NotificationApi, notificationAge } from "./agentNotifications";

function run(runId: string, status: AgentRunStatus): AgentRun {
  return {
    run_id: runId,
    conversation_id: "c1",
    specification_id: "s1",
    captured_message_version: 1,
    context_id: "ctx",
    status,
    requested_model: { provider: "Codex", model_id: "m" },
    requested_reasoning_effort: "high",
    effective_model: null,
    effective_reasoning_effort: null,
    provisional_text: "",
    error: null,
    question_request: null,
    capture: "Pending",
  };
}

/** A host whose runs a test moves between states. */
function fakeApi() {
  const statuses = new Map<string, AgentRunStatus>();
  const api: NotificationApi = {
    agentRun: (runId) => Promise.resolve(run(runId, statuses.get(runId) ?? "Running")),
    agentAction: () =>
      Promise.resolve({ intent: "Answer", trigger_message_id: "m1", trigger_message_version: 1 }),
    agentRunProposal: () => Promise.resolve(null),
    conversationSnapshot: () =>
      Promise.resolve({
        conversation: { scope: "Global", title: "Naming", id: "c1" },
      } as unknown as ConversationSnapshot),
    specificationTitle: () => Promise.resolve("Checkout flow"),
  };
  return { api, statuses };
}

const notice = (runId: string): ChangeNotice => ({
  sequence: 1,
  kind: { RunChanged: { run_id: runId, version: 1 } },
});
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("AgentNotificationStore", () => {
  it("records a result once for a run it saw working, whatever the later notices say", async () => {
    const { api, statuses } = fakeApi();
    const store = new AgentNotificationStore(api, () => 1_000);

    store.observeRuns([notice("r1")]);
    await settle();
    expect(store.getSnapshot().notifications).toEqual([]);

    statuses.set("r1", "Completed");
    store.observeRuns([notice("r1")]);
    await settle();
    store.observeRuns([notice("r1")]);
    await settle();

    expect(store.getSnapshot().notifications).toEqual([
      {
        id: "r1",
        conversationId: "c1",
        specificationId: "s1",
        specificationTitle: "Checkout flow",
        scope: "Global",
        title: "Naming",
        detail: "Agent finished answering",
        recordedAt: 1_000,
      },
    ]);
    expect(store.getSnapshot().announcement).toBe("Agent finished answering: Naming");
  });

  it("stays quiet for a run it never saw working, for one that failed, and for an open discussion", async () => {
    const { api, statuses } = fakeApi();
    const store = new AgentNotificationStore(api);
    statuses.set("old", "Completed");
    store.observeRuns([notice("old")]);
    await settle();

    statuses.set("failed", "Running");
    store.observeRuns([notice("failed")]);
    await settle();
    statuses.set("failed", "Failed");
    store.observeRuns([notice("failed")]);
    await settle();

    store.setShown((conversationId) => conversationId === "c1");
    statuses.set("open", "Running");
    store.observeRuns([notice("open")]);
    await settle();
    statuses.set("open", "Completed");
    store.observeRuns([notice("open")]);
    await settle();

    expect(store.getSnapshot().notifications).toEqual([]);
  });

  it("notifies for a turn this window started even when it ended before a notice was read", async () => {
    const { api, statuses } = fakeApi();
    const store = new AgentNotificationStore(api);
    statuses.set("quick", "Completed");

    store.watch("quick");
    await settle();

    expect(store.getSnapshot().notifications.map((entry) => entry.id)).toEqual(["quick"]);
  });

  it("dismisses the results of a discussion that was opened, and clearing keeps the run recorded", async () => {
    const { api, statuses } = fakeApi();
    const store = new AgentNotificationStore(api);
    statuses.set("r1", "Completed");
    store.watch("r1");
    await settle();
    expect(store.getSnapshot().notifications).toHaveLength(1);

    store.clearFor("other");
    expect(store.getSnapshot().notifications).toHaveLength(1);
    store.clearFor("c1");
    expect(store.getSnapshot().notifications).toEqual([]);

    // The run was recorded, so a later notice for it adds nothing.
    store.observeRuns([notice("r1")]);
    await settle();
    expect(store.getSnapshot().notifications).toEqual([]);
  });

  it("dismisses one result and leaves the others", async () => {
    const { api, statuses } = fakeApi();
    const store = new AgentNotificationStore(api);
    statuses.set("r1", "Completed");
    statuses.set("r2", "Completed");
    store.watch("r1");
    store.watch("r2");
    await settle();
    expect(
      store
        .getSnapshot()
        .notifications.map((entry) => entry.id)
        .sort(),
    ).toEqual(["r1", "r2"]);

    store.dismiss("r1");
    expect(store.getSnapshot().notifications.map((entry) => entry.id)).toEqual(["r2"]);
  });
});

describe("notificationAge", () => {
  const minute = 60_000;
  it("says how long ago a result was recorded, in the largest whole unit", () => {
    expect(notificationAge(10_000, 10_000 + 20_000)).toBe("Just now");
    expect(notificationAge(0, 5 * minute)).toMatch(/5 minutes ago/);
    expect(notificationAge(0, 3 * 60 * minute)).toMatch(/3 hours ago/);
    expect(notificationAge(0, 24 * 60 * minute)).toBe("Yesterday");
    expect(notificationAge(0, 3 * 24 * 60 * minute)).toMatch(/3 days ago/);
  });

  it("counts calendar days once a day has passed", () => {
    const sundayLate = new Date(2026, 9, 4, 23, 0).getTime();
    const tuesdayMorning = new Date(2026, 9, 6, 8, 0).getTime();
    expect(notificationAge(sundayLate, tuesdayMorning)).toMatch(/2 days ago/);
  });
});

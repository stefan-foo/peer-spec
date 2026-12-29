// @vitest-environment happy-dom
import { act, createElement as h, useEffect } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount } from "../../components/mountForTest";
import type {
  AgentRunStatus,
  CompanionFailure,
  ConversationSnapshot,
  RunFailureKind,
} from "../../generated/bindings";
import { workLineModel } from "../agent/workLineModel";
import { useTranscriptFailure } from "./useTranscriptFailure";

const mocks = vi.hoisted(() => ({
  runAppCommand: vi.fn(),
  jobs: [] as { job_id: string; can_retry: boolean }[],
  retryJob: vi.fn(),
  session: { retryFailedRun: vi.fn(), startNewSession: vi.fn(), dismissRunFailure: vi.fn() },
}));
vi.mock("../../app/appCommands", () => ({ runAppCommand: mocks.runAppCommand }));
vi.mock("../editing/useEditing", () => ({
  useSpecificationEditing: () => ({
    activity: { jobs: mocks.jobs },
    actions: { retry: mocks.retryJob, getSnapshot: () => ({ commandFailure: null }) },
  }),
}));
vi.mock("../composer/ComposerSessions", () => ({
  useComposerRegistry: () => ({ session: () => mocks.session }),
}));
vi.mock("./DiscussionsContext", () => ({
  useOwnerDrafts: () => ({ replyDraft: () => Promise.resolve({ id: "draft" }) }),
}));

type Result = ReturnType<typeof useTranscriptFailure>;
const seen: { result: Result | null } = { result: null };
const report = (result: Result) => {
  seen.result = result;
};

function Probe({
  status,
  dismissed = false,
  contextRefused = false,
  failureKind = null,
  failedRun = null,
}: {
  status: AgentRunStatus;
  dismissed?: boolean;
  contextRefused?: boolean;
  failureKind?: RunFailureKind | null;
  failedRun?: CompanionFailure | null;
}) {
  const working = {
    runId: "r1",
    status,
    contextRefused,
    failureKind,
    work: workLineModel(status, null, 0, "", "The provider stopped"),
  };
  const snapshot = {
    latest_run_id: "r1",
    latest_run_failure_dismissed: dismissed,
    companion: { failed_run: failedRun },
  } as ConversationSnapshot;
  const result = useTranscriptFailure("spec", "c1", working, snapshot, vi.fn());
  useEffect(() => {
    report(result);
  });
  return null;
}

const result = () => seen.result;
const actions = () => (result()?.working as { actions?: readonly string[] } | null)?.actions;

beforeEach(() => {
  mocks.jobs = [];
  mocks.retryJob.mockReset().mockResolvedValue(true);
  mocks.session.retryFailedRun.mockReset();
  mocks.session.dismissRunFailure.mockReset();
  mocks.session.startNewSession.mockReset();
  mocks.runAppCommand.mockReset();
});

describe("the transcript's failed agent turn", () => {
  it("offers Retry, Open settings and Dismiss, each acting on the discussion's own run", async () => {
    const view = mount(h(Probe, { status: "Failed", failureKind: "ProviderSetup" }));
    expect(actions()).toEqual(["retry", "openSettings", "dismiss"]);
    await act(async () => {
      result()?.act("r1", "retry");
      result()?.act("r1", "dismiss");
      result()?.act("r1", "openSettings");
      result()?.act("other", "dismiss");
      await Promise.resolve();
    });
    expect(mocks.session.retryFailedRun).toHaveBeenCalledExactlyOnceWith("r1");
    expect(mocks.session.dismissRunFailure).toHaveBeenCalledExactlyOnceWith("r1");
    expect(mocks.runAppCommand).toHaveBeenCalledExactlyOnceWith("open_settings");
    view.unmount();
  });

  it("offers no Retry for what the two agents did by themselves", () => {
    const view = mount(h(Probe, { status: "Failed", failedRun: { run_id: "r1", can_retry: false } }));
    expect(actions()).toEqual(["dismiss"]);
    view.rerender(h(Probe, { status: "Failed", failedRun: { run_id: "r1", can_retry: true } }));
    expect(actions()).toEqual(["retry", "dismiss"]);
    view.rerender(h(Probe, { status: "Failed", failedRun: { run_id: "r0", can_retry: false } }));
    expect(actions()).toEqual(["retry", "dismiss"]);
    view.unmount();
  });

  it("offers Start new session instead of Retry when the agent context cannot continue", async () => {
    const view = mount(h(Probe, { status: "Failed", contextRefused: true, failureKind: "ContextRefused" }));
    expect(actions()).toEqual(["newSession", "dismiss"]);
    await act(async () => {
      result()?.act("r1", "newSession");
      await Promise.resolve();
    });
    expect(mocks.session.startNewSession).toHaveBeenCalledExactlyOnceWith("r1", "c1");
    view.unmount();
  });

  it("restarts a retryable queued request through its receipt without offering Dismiss", () => {
    const job = { job_id: "r1", can_retry: true };
    mocks.jobs = [job];
    const view = mount(h(Probe, { status: "Failed" }));
    expect(actions()).toEqual(["retry"]);
    result()?.act("r1", "retry");
    result()?.act("r1", "dismiss");
    expect(mocks.retryJob).toHaveBeenCalledExactlyOnceWith(job);
    expect(mocks.session.dismissRunFailure).not.toHaveBeenCalled();
    view.unmount();
  });

  it("keeps Dismiss on an editing receipt that has no queue retry", () => {
    mocks.jobs = [{ job_id: "r1", can_retry: false }];
    const view = mount(h(Probe, { status: "Failed" }));
    expect(actions()).toEqual(["dismiss"]);
    view.unmount();
  });

  it("offers Open settings only when the provider is not set up", () => {
    const view = mount(h(Probe, { status: "Failed", failureKind: "Transient" }));
    expect(actions()).toEqual(["retry", "dismiss"]);
    view.unmount();
  });

  it("offers Dismiss on an interrupted personal turn that the core cannot retry", () => {
    const view = mount(h(Probe, { status: "Interrupted" }));
    expect(actions()).toEqual(["dismiss"]);
    view.unmount();
  });

  it("offers nothing for a turn the person stopped or a queued request they removed", () => {
    mocks.jobs = [{ job_id: "r1", can_retry: false }];
    const view = mount(h(Probe, { status: "Stopped" }));
    expect(result()?.working?.work.failure).toBeNull();
    expect(actions()).toBeUndefined();
    view.unmount();
  });

  it("leaves the transcript once the person dismissed it", () => {
    const view = mount(h(Probe, { status: "Failed", dismissed: true }));
    expect(result()?.working).toBeNull();
    view.unmount();
  });
});

import { describe, expect, it } from "vitest";

import type { ShutdownReport } from "../generated/bindings";
import { CommandError } from "../ipc/host";
import { type QuitDeps, QuitFlow, quitWarning } from "./quitFlow";

function report(change: Partial<ShutdownReport> = {}): ShutdownReport {
  return {
    running_turns: [],
    editing_queues: [],
    git_checkouts: [],
    source_operations: [],
    unsaved_drafts: [],
    operations: [],
    submissions_in_flight: [],
    refinements_in_flight: 0,
    requires_agent_stop: false,
    idle: true,
    ...change,
  };
}

const runningTurn = {
  run_id: "r1",
  conversation_id: "c1",
  specification_id: "s1",
  project_id: null,
  status: "Running" as const,
  editing_worker: false,
  stop_requested: false,
};

function failure(code: string, message: string): CommandError {
  return new CommandError({ kind: "workbench", failure: { code, message } as never });
}

/** A host that records the calls of the flow, in order, and settles each as the test says. */
function host(options: {
  report?: ShutdownReport;
  stopFails?: boolean;
  saved?: boolean;
  releaseFails?: boolean;
  installerFails?: boolean;
}) {
  const calls: string[] = [];
  const deps: QuitDeps = {
    prepareShutdown: () => {
      calls.push("prepare");
      return Promise.resolve(options.report ?? report());
    },
    stopAllAgents: () => {
      calls.push("stop");
      return options.stopFails === true
        ? Promise.reject(failure("unavailable", "The control lane is closed."))
        : Promise.resolve(null);
    },
    prepareDrafts: () => {
      calls.push("drafts");
      return Promise.resolve(options.saved ?? true);
    },
    releaseAndQuit: () => {
      calls.push("release");
      return options.releaseFails === true
        ? Promise.reject(failure("unavailable", "Agent turns are still stopping."))
        : new Promise(() => undefined); // the host exits; the call never settles
    },
    installUpdate: () => {
      calls.push("install");
      if (options.releaseFails === true) {
        return Promise.reject(failure("unavailable", "The installer could not be written."));
      }
      if (options.installerFails === true) {
        return Promise.resolve({ kind: "not_started" as const, message: "Access is denied." });
      }
      return new Promise(() => undefined); // the host exits; the call never settles
    },
    quitNow: () => {
      calls.push("exit");
      return new Promise(() => undefined);
    },
  };
  return { calls, flow: new QuitFlow(deps) };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("quitWarning", () => {
  it("asks nothing when the core reports nothing in flight", () => {
    expect(quitWarning(report())).toBeNull();
  });

  it("words agent work as the native app does, counting each kind", () => {
    const warning = quitWarning(
      report({
        idle: false,
        requires_agent_stop: true,
        running_turns: [runningTurn, { ...runningTurn, run_id: "r2" }],
        editing_queues: [
          { specification_id: "s1", running_job_ids: ["j1"], queued_job_ids: ["j2", "j3"], paused: false },
        ],
        unsaved_drafts: [{ draft_id: "d1", specification_id: "s1", project_id: null, conversation_id: null }],
      }),
    );
    expect(warning).toEqual({
      stopsAgents: true,
      title: "Agent sessions are still working.",
      message: "Quitting stops the active sessions. Your discussions and saved work will remain available.",
      lines: [
        "2 agent turns will be stopped.",
        "1 running editing request will be stopped.",
        "2 queued editing requests will be paused, not cancelled, until you resume them.",
        "1 draft held only in memory will be saved if they contain text.",
      ],
      confirmLabel: "Stop sessions and quit",
    });
  });

  it("asks to quit anyway when only other work is in flight", () => {
    const warning = quitWarning(
      report({
        idle: false,
        git_checkouts: ["/repo"],
        source_operations: [{ specification_id: "s1", operation_id: "o1" }],
        submissions_in_flight: ["sub"],
        refinements_in_flight: 1,
        operations: [{ operation_id: "scan", lane: "External" }],
      }),
    );
    expect(warning?.stopsAgents).toBe(false);
    expect(warning?.title).toBe("Peer Spec is still working.");
    expect(warning?.confirmLabel).toBe("Quit anyway");
    expect(warning?.lines).toEqual([
      "1 Git operation will be interrupted.",
      "1 source change being applied will be interrupted and need recovery.",
      "1 message still being sent will be interrupted.",
      "A prompt refinement will be cancelled.",
      "1 background operation will be cancelled.",
    ]);
  });
});

describe("quitWarning for an update", () => {
  it("words the warning for installing, from the same report", () => {
    const agents = quitWarning(
      report({ idle: false, requires_agent_stop: true, running_turns: [runningTurn] }),
      "update",
    );
    expect(agents?.message).toBe(
      "Installing the update quits Peer Spec and stops the active sessions. Your discussions and saved work will remain available.",
    );
    expect(agents?.confirmLabel).toBe("Stop sessions and update");

    const other = quitWarning(report({ idle: false, git_checkouts: ["/repo"] }), "update");
    expect(other?.message).toBe(
      "Installing the update quits Peer Spec and interrupts the work below. Your discussions and saved work will remain available.",
    );
    expect(other?.confirmLabel).toBe("Update anyway");
  });
});

describe("QuitFlow", () => {
  it("quits at once when nothing is in flight: stop, save, stop again, release", async () => {
    const { calls, flow } = host({});
    flow.request();
    await settle();
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "release"]);
    expect(flow.getSnapshot()).toEqual({ kind: "quitting", warned: false, purpose: "quit" });
  });

  it("stops nothing until the person confirms, and Keep working leaves everything running", async () => {
    const busy = report({ idle: false, requires_agent_stop: true, running_turns: [runningTurn] });
    const { calls, flow } = host({ report: busy });
    flow.request();
    await settle();
    expect(flow.getSnapshot().kind).toBe("confirming");
    flow.request();
    await settle();
    expect(calls).toEqual(["prepare"]);

    flow.cancel();
    expect(flow.getSnapshot()).toEqual({ kind: "idle" });
    expect(calls).toEqual(["prepare"]);

    flow.request();
    await settle();
    flow.confirm();
    await settle();
    expect(calls).toEqual(["prepare", "prepare", "stop", "drafts", "stop", "release"]);
    expect(flow.getSnapshot()).toEqual({ kind: "quitting", warned: true, purpose: "quit" });
  });

  it("keeps the application open when the core cannot say what is in flight", async () => {
    const calls: string[] = [];
    const record = (name: string) => () => {
      calls.push(name);
      return Promise.resolve(null);
    };
    const flow = new QuitFlow({
      prepareShutdown: () => Promise.reject(failure("closed", "The workbench is closed.")),
      stopAllAgents: record("stop"),
      prepareDrafts: () => Promise.resolve(true),
      releaseAndQuit: record("release"),
      installUpdate: () => {
        calls.push("install");
        return Promise.resolve({ kind: "started" as const });
      },
      quitNow: record("exit"),
    });
    flow.request();
    await settle();
    expect(flow.getSnapshot()).toEqual({
      kind: "failed",
      failure: {
        title: "Unable to check active sessions",
        message: "The workbench is closed.",
        mayQuitAnyway: false,
        mayKeepWorking: true,
      },
    });
    flow.quitAnyway();
    expect(flow.getSnapshot().kind).toBe("failed");
    expect(calls).toEqual([]);
  });

  it("does not release the directory when the agent has not confirmed it stopped", async () => {
    const { calls, flow } = host({ stopFails: true });
    flow.request();
    await settle();
    expect(calls).toEqual(["prepare", "stop"]);
    expect(flow.getSnapshot()).toEqual({
      kind: "failed",
      failure: {
        title: "The agent has not confirmed it stopped.",
        message: "The control lane is closed.",
        mayQuitAnyway: false,
        mayKeepWorking: true,
      },
    });
  });

  it("asks before discarding draft text that could not be saved", async () => {
    const { calls, flow } = host({ saved: false });
    flow.request();
    await settle();
    expect(flow.getSnapshot()).toEqual({ kind: "unsavedDrafts", purpose: "quit" });
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop"]);

    flow.quitWithoutSaving();
    await settle();
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "release"]);
  });

  it("offers to quit anyway only when the release failed, since exiting releases the directory", async () => {
    const { calls, flow } = host({ releaseFails: true });
    flow.request();
    await settle();
    expect(flow.getSnapshot()).toEqual({
      kind: "failed",
      failure: {
        title: "Peer Spec could not finish closing its data folder.",
        message: "Agent turns are still stopping. Quitting releases the folder.",
        mayQuitAnyway: true,
        mayKeepWorking: true,
      },
    });
    flow.quitAnyway();
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "release", "exit"]);
  });

  it("installs the update instead of releasing, after the same stop and save steps", async () => {
    const { calls, flow } = host({});
    flow.request("update");
    await settle();
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "install"]);
    expect(flow.getSnapshot()).toEqual({ kind: "quitting", warned: false, purpose: "update" });
  });

  it("asks with the update wording, and Keep working leaves the flow idle", async () => {
    const busy = report({ idle: false, requires_agent_stop: true, running_turns: [runningTurn] });
    const { calls, flow } = host({ report: busy });
    flow.request("update");
    await settle();
    const stage = flow.getSnapshot();
    expect(stage.kind === "confirming" && stage.warning.confirmLabel).toBe("Stop sessions and update");

    flow.cancel();
    expect(flow.getSnapshot()).toEqual({ kind: "idle" });
    expect(calls).toEqual(["prepare"]);

    flow.request("quit");
    await settle();
    const quitStage = flow.getSnapshot();
    expect(quitStage.kind === "confirming" && quitStage.warning.confirmLabel).toBe("Stop sessions and quit");
  });

  it("keeps working when the installer could not be prepared or the folder released", async () => {
    const { calls, flow } = host({ releaseFails: true });
    flow.request("update");
    await settle();
    expect(flow.getSnapshot()).toEqual({
      kind: "failed",
      failure: {
        title: "The update could not be installed.",
        message: "The installer could not be written. Quitting releases the folder.",
        mayQuitAnyway: true,
        mayKeepWorking: true,
      },
    });
    flow.cancel();
    expect(flow.getSnapshot()).toEqual({ kind: "idle" });
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "install"]);
  });

  it("only quits when the installer did not start after the folder was released", async () => {
    const { calls, flow } = host({ installerFails: true });
    flow.request("update");
    await settle();
    expect(flow.getSnapshot()).toEqual({
      kind: "failed",
      failure: {
        title: "The update could not be installed.",
        message: "Access is denied. Peer Spec closed its data folder and needs to quit.",
        mayQuitAnyway: true,
        mayKeepWorking: false,
      },
    });
    flow.cancel();
    expect(flow.getSnapshot().kind).toBe("failed");
    flow.quitAnyway();
    expect(calls).toEqual(["prepare", "stop", "drafts", "stop", "install", "exit"]);
  });
});

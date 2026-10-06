import { describe, expect, it } from "vitest";

import { EntityCache } from "../../app/entityCache";
import type { RecoveryBlocker } from "../../generated/bindings";
import { CommandError } from "../../ipc/host";
import {
  actionLabel,
  blockerTitle,
  confirmationText,
  isDestructive,
  placesNeedingRecovery,
  recoveryRequest,
  type RecoveryRequest,
} from "./recoveryModel";
import { RecoveryBlockers } from "./recoveryStore";

/** The blocker the core reports after a crash between steps 4a and 4b on Windows (SCN-221). */
const movedAside: RecoveryBlocker = {
  scope: { Specification: { specification_id: "specification-1" } },
  kind: {
    SourceOperation: { operation_id: "operation-1", proposal_id: "proposal-1", recovery: "PartiallyApplied" },
  },
  diagnostic:
    "The application stopped part way. Moved aside and not installed (the original is kept in the private staging folder): README.md. Not installed: rules.yaml. Choose Complete, Revert or Abandon (keep files).",
  actions: ["Complete", "Revert", "Abandon"],
};

const unobservable: RecoveryBlocker = {
  scope: { Specification: { specification_id: "specification-1" } },
  kind: { SourceOperation: { operation_id: "operation-2", proposal_id: null, recovery: "Unobservable" } },
  diagnostic: "The private staging directory was removed.",
  actions: ["Abandon"],
};

const failedCreation: RecoveryBlocker = {
  scope: { Project: { project_id: "project-1" } },
  kind: { Creation: { operation_id: "operation-3", destination: "specs/new" } },
  diagnostic: "",
  actions: ["Discard"],
};

const queue: RecoveryBlocker = {
  scope: { Specification: { specification_id: "specification-2" } },
  kind: "QueueActivation",
  diagnostic: "The queue state is unreadable.",
  actions: [],
};

describe("recovery requests", () => {
  it("maps each offered action to its command and refuses anything the core does not offer", () => {
    expect(recoveryRequest(movedAside, "Revert")).toEqual({
      kind: "resolve",
      operationId: "operation-1",
      action: "Revert",
    });
    expect(recoveryRequest(failedCreation, "Discard")).toEqual({
      kind: "discard",
      operationId: "operation-3",
    });
    // Not offered for this blocker: nothing is sent.
    expect(recoveryRequest(unobservable, "Complete")).toBeNull();
    expect(recoveryRequest(movedAside, "Discard")).toBeNull();
    expect(recoveryRequest(queue, "Abandon")).toBeNull();
  });

  it("starts the confirmation of every action that changes or releases files on Cancel", () => {
    expect(isDestructive("Complete")).toBe(false);
    expect((["Revert", "Abandon", "Discard"] as const).every(isDestructive)).toBe(true);
  });
});

describe("the Windows move-aside state (SCN-221)", () => {
  it("is a partly applied change offering Complete, Revert and Abandon, with what each does to the moved original", () => {
    expect(blockerTitle(movedAside)).toBe("Source change partly applied");
    expect(movedAside.actions.map(actionLabel)).toEqual(["Complete", "Revert", "Abandon (keep files)"]);
    expect(confirmationText(movedAside, "Complete")).toContain(
      "original was moved into the private staging folder",
    );
    expect(confirmationText(movedAside, "Revert")).toContain(
      "originals moved into the private staging folder are moved back",
    );
    // Abandon keeps the original where it is, so the target name can stay empty.
    expect(confirmationText(movedAside, "Abandon")).toContain("stays there, so that file can be missing");
  });
});

describe("recovery blockers", () => {
  function store(perform: (request: RecoveryRequest) => Promise<void>, reads: RecoveryBlocker[][]) {
    const sent: RecoveryRequest[] = [];
    const recovery = new RecoveryBlockers(new EntityCache(), {
      blockers: () => Promise.resolve(reads.shift() ?? []),
      perform: (request) => {
        sent.push(request);
        return perform(request);
      },
    });
    return { recovery, sent };
  }

  it("keeps a refused blocker with the core's reason and reads the blockers again", async () => {
    const { recovery, sent } = store(
      () =>
        Promise.reject(
          new CommandError({
            kind: "workbench",
            failure: {
              code: "Conflict",
              message: "README.md changed since installation.",
              store_refusal: null,
            },
          }),
        ),
      [[movedAside], [movedAside]],
    );
    await recovery.refresh();
    await recovery.resolve(movedAside, "Complete");
    expect(sent).toHaveLength(1);
    const view = recovery.getSnapshot();
    expect(view.blockers).toEqual([movedAside]);
    expect(view.actionFailures.get("operation-1")).toContain("README.md changed since installation.");
    expect(view.resolving.size).toBe(0);
  });

  it("removes a blocker only when the core no longer reports it, and sends one action at a time", async () => {
    let finish: () => void = () => undefined;
    const { recovery, sent } = store(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
      [[movedAside], [movedAside]],
    );
    await recovery.refresh();
    const first = recovery.resolve(movedAside, "Revert");
    await recovery.resolve(movedAside, "Abandon");
    expect(sent).toEqual([{ kind: "resolve", operationId: "operation-1", action: "Revert" }]);
    expect(recovery.getSnapshot().resolving.has("operation-1")).toBe(true);
    finish();
    await first;
    // The command returned, but the core still lists the blocker: it stays.
    expect(recovery.getSnapshot().blockers).toEqual([movedAside]);
  });

  it("badges the specifications and projects that have blockers", () => {
    const places = placesNeedingRecovery([movedAside, failedCreation, queue]);
    expect([...places.specifications]).toEqual(["specification-1", "specification-2"]);
    expect([...places.projects]).toEqual(["project-1"]);
  });
});

import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { PersonContext, ProjectRow, RepositorySnapshot } from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";
import { describeFailure } from "../../ipc/host";
import {
  fetchRepositoryBranches,
  repositoryCommitSource,
  repositorySnapshot,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { OperationControls } from "../repositories/OperationControls";
import { useRepositoryOperation } from "../repositories/useRepositoryOperation";
import { type OpenedWorktree, WorktreeCheckoutDialog } from "../repositories/WorktreeCheckoutDialog";
import { openStep, type ReadyCheckout, switchStep } from "./personCodeModel";

/** Open another person's branch in a new worktree, or switch this checkout to it. */
export interface PersonCheckoutRequest {
  action: "open" | "switch";
  person: PersonContext;
  checkout: ReadyCheckout;
}

/** Where the flow stands. */
type Stage =
  | { kind: "working"; status: string }
  | { kind: "stopped"; message: string }
  | {
      kind: "checkout";
      project: ProjectRow;
      snapshot: RepositorySnapshot;
      reference: string;
      detached: boolean;
    }
  | { kind: "commit"; project: ProjectRow; snapshot: RepositorySnapshot; commit: string };

/** The flow's ending: the flow stops with `message`, or the read failed with the core's reason. */
class Stop extends Error {}

/**
 * Takes another person's branch to this device (SPEC-009 D16) after a choice in their code menu.
 * It fetches first when the repository has a remote and they are on a branch (Git's progress and
 * Cancel, as in the Git dialog; a detached HEAD has no name a fetch could bring), then asks the
 * core where their commit can be checked out from. Open continues in the worktree sheet with that
 * branch chosen, or on their commit when this repository holds it without such a branch, so the
 * current checkout and its uncommitted work are never touched; Switch switches the current
 * checkout. When their commit cannot be reached, or
 * switching to it would need a branch name this checkout uses for something else, the flow stops
 * with a sentence saying so before any sheet opens. Every failure shows the core's reason.
 */
export function PersonCheckoutFlow({
  request,
  onOpened,
  onSwitched,
  onClose,
}: {
  request: PersonCheckoutRequest;
  onOpened: (opened: OpenedWorktree) => void;
  /** The checkout switched; the catalog changed. */
  onSwitched: () => void;
  onClose: () => void;
}): ReactElement {
  const operation = useRepositoryOperation();
  const [stage, setStage] = useState<Stage>({ kind: "working", status: "Reading repository…" });
  const [projectLabel, setProjectLabel] = useState<string | null>(null);
  const { action, person, checkout } = request;
  const branch = person.branch ?? "their branch";
  const subject = person.branch ?? (person.head === null ? "their commit" : person.head.slice(0, 7));
  // The steps run once per request, also under a development remount, and report only while
  // the flow is shown; the latest callbacks are read when they end.
  const callbacks = useRef({ onSwitched, onClose });
  useEffect(() => {
    callbacks.current = { onSwitched, onClose };
  });
  const mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const started = useRef(false);
  const { run } = operation;

  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const project = async (): Promise<ProjectRow> => {
      const row = await openedProject(checkout.projectId);
      if (row === null) throw new Stop("Your project is no longer open.");
      return row;
    };
    const steps = async () => {
      const { head } = person;
      if (head === null) throw new Stop("Their commit isn't known yet.");
      let snapshot: RepositorySnapshot | null;
      if (checkout.hasRemote && person.branch !== null) {
        const fetched = await run("Fetching branches…", (id) =>
          fetchRepositoryBranches(id, checkout.projectId),
        );
        if (fetched.kind === "cancelled") return "cancelled";
        if (fetched.kind === "failed") throw new Stop(fetched.message);
        snapshot = fetched.value;
      } else {
        snapshot = await repositorySnapshot(checkout.projectId);
      }
      if (snapshot === null) throw new Stop("Your project isn't in a Git repository.");
      const row = await project();
      if (mounted.current) setProjectLabel(row.label);
      const source = await repositoryCommitSource(checkout.projectId, person.branch, head);
      if (action === "open") {
        const step = openStep(source, snapshot, head);
        if (step.kind === "stop") throw new Stop(step.message);
        if (mounted.current) {
          setStage(
            step.kind === "commit"
              ? { kind: "commit", project: row, snapshot, commit: step.commit }
              : {
                  kind: "checkout",
                  project: row,
                  snapshot,
                  reference: step.reference,
                  detached: step.detached,
                },
          );
        }
        return "shown";
      }
      const step = switchStep(source, snapshot, branch);
      if (step.kind === "stop") throw new Stop(step.message);
      const switched = await run("Switching branch…", (id) =>
        switchRepositoryBranch(id, row.id, row.catalog_generation, snapshot.revision, step.reference, null),
      );
      // A stopped switch may have changed the checkout partway: the catalog is read again either way.
      callbacks.current.onSwitched();
      if (switched.kind === "failed") throw new Stop(switched.message);
      return switched.kind;
    };
    steps().then(
      (ending) => {
        if (mounted.current && ending !== "shown") callbacks.current.onClose();
      },
      (error: unknown) => {
        if (mounted.current) setStage({ kind: "stopped", message: describeFailure(error) });
      },
    );
  }, [action, person, checkout, branch, run]);

  if (stage.kind === "commit") {
    return (
      <WorktreeCheckoutDialog
        project={stage.project}
        snapshot={stage.snapshot}
        commit={stage.commit}
        onOpened={onOpened}
        onCatalogMayHaveChanged={onSwitched}
        onClose={onClose}
      />
    );
  }
  if (stage.kind === "checkout") {
    return (
      <WorktreeCheckoutDialog
        project={stage.project}
        snapshot={stage.snapshot}
        initialReference={stage.reference}
        initialUseExisting={false}
        initialDetached={stage.detached}
        onOpened={onOpened}
        onCatalogMayHaveChanged={onSwitched}
        onClose={onClose}
      />
    );
  }

  const closeOrStop = () => {
    if (operation.running === null) onClose();
    else operation.cancel();
  };
  return (
    <ModalDialog
      title={action === "open" ? `Open ${subject}` : `Switch to ${branch}`}
      onCancel={closeOrStop}
      className="person-checkout-dialog"
    >
      <div className="dialog-subtitle">
        <span className="dialog-subtitle-text">
          {person.person === "" ? subject : `${person.person} · ${subject}`}
          {projectLabel === null ? "" : ` · ${projectLabel}`}
        </span>
      </div>
      {stage.kind === "stopped" && <InlineNotice>{stage.message}</InlineNotice>}
      {operation.cancelFailure !== null && <InlineNotice>{operation.cancelFailure}</InlineNotice>}
      <div className="dialog-actions">
        <OperationControls operation={operation} idleStatus={stage.kind === "working" ? stage.status : ""} />
        {stage.kind === "stopped" ? (
          <Button variant="prominent" autoFocus onClick={onClose}>
            Close
          </Button>
        ) : (
          operation.running === null && <Button onClick={onClose}>Cancel</Button>
        )}
      </div>
    </ModalDialog>
  );
}

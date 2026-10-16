import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { CommitSource, ProjectRow, RepositorySnapshot, SwitchCarry } from "../../generated/bindings";
import { openedProject } from "../../ipc/catalog";
import { linkReplicaCheckout } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import {
  createCommitWorktree,
  createRepositoryWorktree,
  fastForwardRepositoryBranch,
  fetchRepositoryBranches,
  openRepositoryWorktree,
  repositoryCommitSource,
  repositorySnapshot,
  repositorySwitchCarry,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { OperationControls } from "../repositories/OperationControls";
import { type OperationResult, useRepositoryOperation } from "../repositories/useRepositoryOperation";
import {
  carryStop,
  latestNotOnRemote,
  matchedText,
  notOnRemote,
  versionName,
  wantsFetch,
  worktreeStep,
  switchStep,
} from "./matchVersionModel";
import type { MatchBack, MatchConfirmation, MatchJob, MatchRequest } from "./matchVersionStore";

/** The confirmation of `specificationId` saying `text`, with the way back and the worktree it is in, if any. */
function confirmation(
  specificationId: string,
  text: string,
  {
    back = null,
    worktreeProjectId = null,
  }: { back?: MatchBack | null; worktreeProjectId?: string | null } = {},
): MatchConfirmation {
  return { specificationId, text, back, worktreeProjectId };
}

/** The flow stops with `message`; `worktree` offers a new worktree instead. */
class Stop extends Error {
  constructor(
    message: string,
    readonly worktree = false,
  ) {
    super(message);
  }
}

/** A finished operation's value, or the stop its failure or cancellation means. */
function settled<T>(result: OperationResult<T>): T | "cancelled" {
  if (result.kind === "cancelled") return "cancelled";
  if (result.kind === "failed") throw new Stop(result.message);
  return result.value;
}

/**
 * Takes this device onto another person's version (SPEC-009 D16, "Match another person's
 * version"), or back to the branch a match switched from, after a choice in the workspace
 * indicator or a person's code menu. Each way reads the repository first without the network and
 * fetches only when their commit, or a branch at it, is not here yet (Git's progress and Cancel,
 * as in the Git dialog). A switch or an update first asks the core what it would do with
 * uncommitted work and stops, before Git runs, when workspace changes or specification changes their
 * version differs on are in the way; changes their version leaves alone come along. A new worktree
 * is created directly, on the branch at their commit or on the commit itself, and never touches the
 * current checkout. On a guest the worktree then becomes the checkout the joined specification's
 * agents read. Every stop says why and what to do instead; a stop that a new worktree avoids offers
 * it. The flow ends with the confirmation the notice shows, or `null` when it was cancelled.
 */
export function MatchVersionFlow({
  job,
  onCatalogChanged,
  onAlternative,
  onDone,
}: {
  job: MatchJob;
  /** The catalog may have changed (a switch, or a worktree opened as a project). */
  onCatalogChanged: () => void;
  /** Open their version in a new worktree instead, after a stop that offers it. */
  onAlternative: () => void;
  onDone: (confirmation: MatchConfirmation | null) => void;
}): ReactElement {
  const operation = useRepositoryOperation();
  const [stopped, setStopped] = useState<Stop | null>(null);
  const [status, setStatus] = useState("Reading repository…");
  const [projectLabel, setProjectLabel] = useState<string | null>(null);
  // The steps run once per job, also under a development remount, and report only while the
  // flow is shown; the latest callbacks are read when they end.
  const callbacks = useRef({ onCatalogChanged, onDone });
  useEffect(() => {
    callbacks.current = { onCatalogChanged, onDone };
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
    const project = async (projectId: string): Promise<ProjectRow> => {
      const row = await openedProject(projectId);
      if (row === null) throw new Stop("Your project is no longer open. Open it again and try once more.");
      if (mounted.current) setProjectLabel(row.label);
      return row;
    };
    const snapshotOf = async (projectId: string): Promise<RepositorySnapshot> => {
      const snapshot = await repositorySnapshot(projectId);
      if (snapshot === null) throw new Stop("Your project isn't in a Git repository.");
      return snapshot;
    };
    const changed = () => {
      callbacks.current.onCatalogChanged();
    };

    const switchBack = async (
      specificationId: string,
      back: MatchBack & { kind: "switch" },
    ): Promise<MatchConfirmation | "cancelled"> => {
      const row = await project(back.projectId);
      const snapshot = await snapshotOf(back.projectId);
      const switched = await run("Switching branch…", (id) =>
        switchRepositoryBranch(id, row.id, row.catalog_generation, snapshot.revision, back.reference, null),
      );
      changed();
      if (settled(switched) === "cancelled") return "cancelled";
      return confirmation(specificationId, `You're back on ${back.branch}.`);
    };

    const match = async (request: MatchRequest): Promise<MatchConfirmation | "cancelled"> => {
      const { person, route, local, you, specificationId } = request;
      const checkout = local.checkout;
      if (!("Ready" in checkout)) throw new Stop("You have no checkout of the shared repository to use.");
      const ready = checkout.Ready;
      const { head } = person;
      if (head === null) throw new Stop("Their commit isn't known yet.");
      // On a guest the joined specification's agents follow the checkout the match ends on.
      const guest = !you.is_host;
      const relink: MatchBack | null = guest ? { kind: "relink", root: ready.root } : null;

      // Where their commit is here, after a fetch when a fetch can bring what is missing.
      const reach = async (
        projectId: string,
      ): Promise<{ source: CommitSource; snapshot: RepositorySnapshot } | "cancelled"> => {
        let source = await repositoryCommitSource(projectId, person.branch, head);
        let snapshot = await snapshotOf(projectId);
        if (wantsFetch(source, person, local)) {
          setStatus("");
          const fetched = settled(
            await run("Fetching branches…", (id) => fetchRepositoryBranches(id, projectId)),
          );
          if (fetched === "cancelled") return "cancelled";
          snapshot = fetched;
          source = await repositoryCommitSource(projectId, person.branch, head);
        }
        return { source, snapshot };
      };
      // What a switch or an update of `projectId` to their commit would carry; stops before Git runs
      // when uncommitted work is in the way.
      const carryOf = async (projectId: string): Promise<SwitchCarry> => {
        const carry = await repositorySwitchCarry(projectId, head);
        const stop = carryStop(carry);
        if (stop !== null) throw new Stop(stop, true);
        return carry;
      };
      // Moves the branch of `projectId` forward to their commit; the number of specification files carried.
      const moveForward = async (projectId: string): Promise<number | "cancelled"> => {
        const found = await reach(projectId);
        if (found === "cancelled") return "cancelled";
        if (!found.source.commit_present) {
          throw new Stop(found.source.reference === null ? notOnRemote : latestNotOnRemote, true);
        }
        const carry = await carryOf(projectId);
        const row = await project(projectId);
        const moved = await run("Updating branch…", (id) =>
          fastForwardRepositoryBranch(id, projectId, row.catalog_generation, found.snapshot.revision, head),
        );
        changed();
        return settled(moved) === "cancelled" ? "cancelled" : carry.carried;
      };
      const inWorktree = async (
        projectId: string,
        path: string,
        carried: number,
      ): Promise<MatchConfirmation> => {
        if (guest) {
          try {
            await linkReplicaCheckout(specificationId, path);
          } catch (error) {
            throw new Stop(
              `Their version is in a new worktree at ${path}, but your agents could not be pointed at it: ${describeFailure(error)} Choose it in the checkout menu at the bottom of the navigator.`,
            );
          }
        }
        return confirmation(specificationId, matchedText(person, true, carried), {
          back: relink,
          worktreeProjectId: projectId,
        });
      };

      switch (route.kind) {
        case "use": {
          const { worktree } = route;
          let projectId = worktree.project_id;
          if (projectId === null) {
            const opened = settled(
              await run("Opening worktree…", (id) =>
                openRepositoryWorktree(id, ready.project_id, worktree.path),
              ),
            );
            changed();
            if (opened === "cancelled") return "cancelled";
            projectId = opened.project_id;
          }
          const carried = route.moveForward ? await moveForward(projectId) : 0;
          if (carried === "cancelled") return "cancelled";
          return inWorktree(projectId, worktree.path, carried);
        }
        case "worktree": {
          const found = await reach(ready.project_id);
          if (found === "cancelled") return "cancelled";
          const step = worktreeStep(found.source, found.snapshot);
          if (step.kind === "stop") throw new Stop(step.message);
          const row = await project(ready.project_id);
          const created = settled(
            await run("Creating worktree…", (id) =>
              step.kind === "reference"
                ? createRepositoryWorktree(id, {
                    projectId: row.id,
                    expectedGeneration: row.catalog_generation,
                    expectedRevision: found.snapshot.revision,
                    reference: step.reference,
                    expectedBranchHead: head,
                    relativePaths: null,
                    newBranch: null,
                    detached: step.detached,
                  })
                : createCommitWorktree(id, {
                    projectId: row.id,
                    expectedGeneration: row.catalog_generation,
                    expectedRevision: found.snapshot.revision,
                    commit: head,
                  }),
            ),
          );
          changed();
          if (created === "cancelled") return "cancelled";
          const opened = created.catalog.projects.find((candidate) => candidate.id === created.project_id);
          if (opened === undefined)
            throw new Stop("The new worktree opened, but its project could not be found.");
          return inWorktree(opened.id, opened.path, 0);
        }
        case "update": {
          const carried = await moveForward(ready.project_id);
          if (carried === "cancelled") return "cancelled";
          return confirmation(specificationId, matchedText(person, false, carried));
        }
        case "switch": {
          const branch = person.branch;
          if (branch === null)
            throw new Stop("They aren't on a branch. Open their commit in a new worktree instead.", true);
          const found = await reach(ready.project_id);
          if (found === "cancelled") return "cancelled";
          const step = switchStep(found.source, found.snapshot, branch);
          if (step.kind === "stop") throw new Stop(step.message, step.worktree);
          const carry = await carryOf(ready.project_id);
          const previous = found.snapshot.branch;
          const row = await project(ready.project_id);
          const switched = await run("Switching branch…", (id) =>
            switchRepositoryBranch(
              id,
              row.id,
              row.catalog_generation,
              found.snapshot.revision,
              step.reference,
              null,
            ),
          );
          // A stopped switch may have changed the checkout partway: the catalog is read again either way.
          changed();
          if (settled(switched) === "cancelled") return "cancelled";
          const back: MatchBack | null =
            previous === null || previous === branch
              ? null
              : {
                  kind: "switch",
                  projectId: ready.project_id,
                  reference: `refs/heads/${previous}`,
                  branch: previous,
                };
          if (step.kind === "switchThenUpdate") {
            // The checkout is on their branch now: a stopped or cancelled update says so and keeps the way back.
            let unfinished: string | null = null;
            try {
              if ((await moveForward(ready.project_id)) === "cancelled")
                unfinished = "The update was cancelled.";
            } catch (error) {
              unfinished = error instanceof Stop ? error.message : describeFailure(error);
            }
            if (unfinished !== null) {
              return confirmation(
                specificationId,
                `You switched to ${branch}, but it isn't on their version yet. ${unfinished}`,
                { back },
              );
            }
          }
          return confirmation(specificationId, matchedText(person, false, carry.carried), { back });
        }
      }
    };

    const steps = job.kind === "match" ? match(job.request) : switchBack(job.specificationId, job.back);
    steps.then(
      (ending) => {
        if (mounted.current) callbacks.current.onDone(ending === "cancelled" ? null : ending);
      },
      (error: unknown) => {
        if (mounted.current) setStopped(error instanceof Stop ? error : new Stop(describeFailure(error)));
      },
    );
  }, [job, run]);

  const title =
    job.kind === "back"
      ? `Switch back to ${job.back.branch}`
      : job.request.person.person === ""
        ? "Match their version"
        : `Match ${job.request.person.person}'s version`;
  const subtitle = job.kind === "back" ? job.back.branch : versionName(job.request.person);
  const closeOrStop = () => {
    if (operation.running === null) onDone(null);
    else operation.cancel();
  };
  return (
    <ModalDialog title={title} onCancel={closeOrStop}>
      <div className="dialog-subtitle">
        <span className="dialog-subtitle-text">
          {subtitle}
          {projectLabel === null ? "" : ` · ${projectLabel}`}
        </span>
      </div>
      {stopped !== null && <InlineNotice>{stopped.message}</InlineNotice>}
      {operation.cancelFailure !== null && <InlineNotice>{operation.cancelFailure}</InlineNotice>}
      <div className="dialog-actions">
        <OperationControls operation={operation} idleStatus={stopped === null ? status : ""} />
        {stopped === null ? (
          operation.running === null && (
            <Button
              onClick={() => {
                onDone(null);
              }}
            >
              Cancel
            </Button>
          )
        ) : (
          <>
            {stopped.worktree && job.kind === "match" && (
              <Button onClick={onAlternative}>Open in new worktree</Button>
            )}
            <Button
              variant="prominent"
              autoFocus
              onClick={() => {
                onDone(null);
              }}
            >
              Close
            </Button>
          </>
        )}
      </div>
    </ModalDialog>
  );
}

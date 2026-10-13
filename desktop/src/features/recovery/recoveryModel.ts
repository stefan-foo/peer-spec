import type { RecoveryAction, RecoveryBlocker, SourceRecoveryAction } from "../../generated/bindings";

/**
 * Wording, identity and request mapping of the core's recovery blockers (`RecoveryBlockerText.swift`).
 *
 * The core decides which blockers exist, where they belong and which actions each offers; this
 * module only names them and maps an offered, confirmed action to the command that carries it out.
 * Every confirmation says what happens to the files on disk, because Complete, Revert, Abandon and
 * Discard each leave them differently. The texts hold for both ways the core replaces a file: an
 * exchange (macOS, Linux) and, on Windows, moving the target aside into the private staging folder
 * before installing the stage (steps 4a and 4b, REQ-048.8), whose interrupted state the core
 * reports as a partly applied change with the moved files named in its diagnostic (SCN-221).
 */

/** Where a blocker is shown: a specification, a project (a failed creation) or a discussion. */
export type RecoveryPlacement =
  | { kind: "specification"; id: string }
  | { kind: "project"; id: string }
  | { kind: "discussion"; id: string };

/** The placement of a blocker, as the core scoped it. */
export function placementOf(blocker: RecoveryBlocker): RecoveryPlacement {
  const { scope } = blocker;
  if ("Specification" in scope) return { kind: "specification", id: scope.Specification.specification_id };
  if ("Project" in scope) return { kind: "project", id: scope.Project.project_id };
  return { kind: "discussion", id: scope.Discussion.conversation_id };
}

/** Whether `blocker` belongs to `placement`. */
export function isPlacedIn(blocker: RecoveryBlocker, placement: RecoveryPlacement): boolean {
  const own = placementOf(blocker);
  return own.kind === placement.kind && own.id === placement.id;
}

/** The specifications and projects with at least one blocker, for the catalog's badges. */
export function placesNeedingRecovery(blockers: readonly RecoveryBlocker[] | null): {
  specifications: ReadonlySet<string>;
  projects: ReadonlySet<string>;
} {
  const specifications = new Set<string>();
  const projects = new Set<string>();
  for (const blocker of blockers ?? []) {
    const placement = placementOf(blocker);
    if (placement.kind === "specification") specifications.add(placement.id);
    if (placement.kind === "project") projects.add(placement.id);
  }
  return { specifications, projects };
}

/** The source operation or creation an action resolves; `null` for informational blockers. */
export function operationIdOf(blocker: RecoveryBlocker): string | null {
  const { kind } = blocker;
  if (typeof kind === "string") return null;
  if ("SourceOperation" in kind) return kind.SourceOperation.operation_id;
  if ("Creation" in kind) return kind.Creation.operation_id;
  return null;
}

/** Stable across re-reads, so a confirmation and an action in flight stay with their blocker. */
export function identityOf(blocker: RecoveryBlocker): string {
  const operationId = operationIdOf(blocker);
  if (operationId !== null) return operationId;
  const { kind } = blocker;
  if (typeof kind !== "string" && "AgentRun" in kind) return `run-${kind.AgentRun.run_id}`;
  return `queue-${placementOf(blocker).id}`;
}

/** True for blockers without an action of their own, whose remedy lives in Activity. */
export function pointsToActivity(blocker: RecoveryBlocker): boolean {
  return operationIdOf(blocker) === null;
}

export function actionLabel(action: RecoveryAction): string {
  switch (action) {
    case "Complete":
      return "Complete";
    case "Revert":
      return "Revert";
    case "Abandon":
      return "Abandon (keep files)";
    case "Discard":
      return "Discard";
  }
}

/**
 * Revert and Discard change files on disk and Abandon cannot be undone (it may leave the
 * specification mixing old and new content), so their confirmation starts on Cancel and does not
 * make the action the default. Complete only finishes the change the person already accepted.
 */
export function isDestructive(action: RecoveryAction): boolean {
  return action !== "Complete";
}

export function blockerTitle(blocker: RecoveryBlocker): string {
  const { kind } = blocker;
  if (kind === "QueueActivation") return "The editing queue could not be restored";
  if ("SourceOperation" in kind) {
    return kind.SourceOperation.recovery === "PartiallyApplied"
      ? "Source change partly applied"
      : "Source change needs a decision";
  }
  if ("Creation" in kind) return "Specification creation failed";
  return "An agent run could not be recovered";
}

/** What the person can do about the blocker; the core's diagnostic is shown beside it. */
export function blockerGuidance(blocker: RecoveryBlocker): string {
  const { kind } = blocker;
  if (kind === "QueueActivation") {
    return "The queue stays paused. Open Activity to review it and resume it when you are ready. This notice may stay until the next launch.";
  }
  if ("SourceOperation" in kind) {
    return kind.SourceOperation.recovery === "PartiallyApplied"
      ? "An accepted change was interrupted part way. Complete the change, revert it, or keep the files as they are and release the specification."
      : "Peer Spec cannot tell which files were installed. You can keep every file as it is and release the specification.";
  }
  if ("Creation" in kind) {
    const { destination } = kind.Creation;
    return destination === ""
      ? "A specification creation did not finish and its record could not be read. Discard it to clear this notice."
      : `Creating “${destination}” did not finish. Discard the failed creation to clear this notice.`;
  }
  return "Peer Spec tries to recover it again at the next launch. Open Activity to see the state of the request.";
}

export function confirmationTitle(action: RecoveryAction): string {
  switch (action) {
    case "Complete":
      return "Complete this source change?";
    case "Revert":
      return "Restore the original files?";
    case "Abandon":
      return "Keep the files and release the specification?";
    case "Discard":
      return "Discard this failed creation?";
  }
}

const refusalNote =
  "If a file changed in a way that makes this unsafe, the action is refused and this notice stays with the reason.";

/** What the action does on disk and what it leaves alone. */
export function confirmationText(blocker: RecoveryBlocker, action: RecoveryAction): string {
  switch (action) {
    case "Complete":
      return `Peer Spec installs the remaining files of the accepted change, including any file whose original was moved into the private staging folder, so every file matches the change. Files already installed stay as they are. ${refusalNote}`;
    case "Revert":
      return `Peer Spec puts every original back under its own name: files this change already installed are swapped back, and originals moved into the private staging folder are moved back. Then it removes its temporary files. ${refusalNote}`;
    case "Abandon":
      return "Peer Spec releases this operation without touching any file. Every file stays exactly where it is now: files the change already installed keep the new content, and an original moved into the private staging folder stays there, so that file can be missing from the specification. The specification can then accept new changes. This cannot be undone.";
    case "Discard": {
      const { kind } = blocker;
      const destination = typeof kind !== "string" && "Creation" in kind ? kind.Creation.destination : "";
      return destination === ""
        ? "The creation’s record could not be read, so Peer Spec keeps every file exactly as found and only releases the record. The failed creation then stops blocking this project."
        : `Peer Spec removes the creation’s private staging folder when it holds only the generated README.md. Any other file is kept exactly as found, including anything at “${destination}”. The failed creation then stops blocking this project, and you can create the specification again.`;
    }
  }
}

/** The command that carries out a confirmed action. */
export type RecoveryRequest =
  | { kind: "resolve"; operationId: string; action: SourceRecoveryAction }
  | { kind: "discard"; operationId: string };

/**
 * The command for `action` on `blocker`, or `null` when the core does not offer that action for it
 * (the buttons show only offered actions; this keeps a stale view from sending anything else).
 * Complete, Revert and Abandon resolve a source operation; Discard discards a failed creation.
 */
export function recoveryRequest(blocker: RecoveryBlocker, action: RecoveryAction): RecoveryRequest | null {
  if (!blocker.actions.includes(action)) return null;
  const { kind } = blocker;
  if (typeof kind === "string") return null;
  if ("SourceOperation" in kind) {
    return action === "Discard"
      ? null
      : { kind: "resolve", operationId: kind.SourceOperation.operation_id, action };
  }
  if ("Creation" in kind) {
    return action === "Discard" ? { kind: "discard", operationId: kind.Creation.operation_id } : null;
  }
  return null;
}

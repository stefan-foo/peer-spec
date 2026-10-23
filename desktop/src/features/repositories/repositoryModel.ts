import type {
  ChangeNotice,
  OperationProgress,
  ProjectRow,
  RepositoryBranch,
  RepositorySnapshot,
  RepositoryWorktree,
  SpecificationRow,
} from "../../generated/bindings";

/** Where a project's repository stands in this window; the core's snapshot is the only source of facts. */
export interface RepositoryEntry {
  /** The latest snapshot: `null` for a project outside Git, `undefined` before the first load. */
  snapshot: RepositorySnapshot | null | undefined;
  loading: boolean;
  /** Why the latest read failed, for example Git older than the minimum (SCN-227). */
  failure: string | null;
}

/** The first seven characters of a commit, as the native app shows it. */
export function shortCommit(commit: string): string {
  return commit.slice(0, 7);
}

/** A checkout's branch, else `<detached><sha>` for a detached head, else `empty`. */
function headName(branch: string | null, head: string | null, detached: string, empty: string): string {
  if (branch !== null) {
    return branch;
  }
  return head === null ? empty : `${detached}${shortCommit(head)}`;
}

/** The checked-out branch, `Detached at <sha>`, or `No commits`. */
export function checkoutName(snapshot: RepositorySnapshot): string {
  return headName(snapshot.branch, snapshot.head, "Detached at ", "No commits");
}

/** Whether `path` is the main worktree, which Git lists first. */
export function isMainWorktree(snapshot: RepositorySnapshot, path: string): boolean {
  return snapshot.worktrees[0]?.path === path;
}

/** Whether the project's checkout is a linked worktree; false while no snapshot is known. */
export function isLinkedWorktree(snapshot: RepositorySnapshot | null | undefined): boolean {
  if (snapshot === null || snapshot === undefined || snapshot.worktrees.length === 0) {
    return false;
  }
  return !isMainWorktree(snapshot, snapshot.root);
}

/** Where the checkout is and which one: "Linked worktree, feature" or "Main worktree, main". */
export function worktreeLabel(snapshot: RepositorySnapshot): string {
  const location = isLinkedWorktree(snapshot) ? "Linked worktree" : "Main worktree";
  return `${location}, ${checkoutName(snapshot)}`;
}

/**
 * The sidebar footer's title: the checkout once read, else `Git…` while the first read runs or
 * `Git unavailable` when it failed (the dialog says why). `null` when the project is outside Git:
 * no footer.
 */
export function footerTitle(entry: RepositoryEntry): string | null {
  const { snapshot } = entry;
  if (snapshot === null) {
    return null;
  }
  if (snapshot === undefined) {
    return entry.failure === null ? "Git…" : "Git unavailable";
  }
  return headName(snapshot.branch, snapshot.head, "Detached · ", "No commits");
}

function contains(text: string | null, query: string): boolean {
  return text?.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()) === true;
}

/** Branches whose name contains `query` (blank keeps all), local branches before remote ones. */
export function filterBranches(branches: readonly RepositoryBranch[], query: string): RepositoryBranch[] {
  const kept =
    query.trim() === "" ? [...branches] : branches.filter((branch) => contains(branch.name, query));
  return [...kept.filter((branch) => !branch.remote), ...kept.filter((branch) => branch.remote)];
}

/** Worktrees whose path or branch contains `query` (blank keeps all). */
export function filterWorktrees(
  worktrees: readonly RepositoryWorktree[],
  query: string,
): RepositoryWorktree[] {
  return query.trim() === ""
    ? [...worktrees]
    : worktrees.filter((tree) => contains(tree.path, query) || contains(tree.branch, query));
}

/** A specification a sheet lets the user show or hide: its project-relative path and the title shown for it. */
export interface SpecificationChoice {
  path: string;
  title: string;
}

/** Specifications whose title or path contains `query` (blank keeps all), in their order. */
export function filterSpecificationChoices<T extends SpecificationChoice>(
  choices: readonly T[],
  query: string,
): T[] {
  return query.trim() === ""
    ? [...choices]
    : choices.filter((choice) => contains(choice.title, query) || contains(choice.path, query));
}

/** A worktree's title: its branch, `Detached at <sha>`, or `Bare repository`. */
export function worktreeName(tree: RepositoryWorktree): string {
  return headName(tree.branch, tree.head, "Detached at ", "Bare repository");
}

/**
 * Where a worktree is, for its row: the path as Git lists it, except that a worktree inside the
 * main worktree's folder (`.claude/worktrees/<name>`) is shown from the main folder's name, so its
 * row does not start with the parts of the path every row shares. The full path is the tooltip.
 */
export function worktreeLocation(snapshot: RepositorySnapshot, tree: RepositoryWorktree): string {
  const main = snapshot.worktrees[0]?.path;
  if (main === undefined || main === tree.path) {
    return tree.path;
  }
  const separator = tree.path.includes("\\") ? "\\" : "/";
  const prefix = main.endsWith(separator) ? main : `${main}${separator}`;
  if (!tree.path.startsWith(prefix)) {
    return tree.path;
  }
  const name =
    main
      .split(/[\\/]/)
      .filter((part) => part !== "")
      .at(-1) ?? main;
  return `${name}${separator}${tree.path.slice(prefix.length)}`;
}

/** The local branch the checkout is on, which new branches start from; `undefined` when detached. */
export function currentLocalBranch(snapshot: RepositorySnapshot): RepositoryBranch | undefined {
  return snapshot.branches.find((branch) => !branch.remote && branch.name === snapshot.branch);
}

/**
 * Why the selected worktree cannot be deleted from here, or `null` when the core may be asked. The
 * core checks the same facts again (and local data, unreachable commits and running agents) when
 * it previews and performs the deletion; this only explains a disabled button, as the native
 * sheet does.
 */
export function deletionUnavailableReason(
  snapshot: RepositorySnapshot,
  worktrees: readonly RepositoryWorktree[],
  selectedPath: string | undefined,
): string | null {
  const tree = worktrees.find((candidate) => candidate.path === selectedPath);
  if (tree === undefined) {
    return "Select a worktree";
  }
  if (tree.path === snapshot.root) {
    return "Open another worktree before deleting the current worktree";
  }
  if (isMainWorktree(snapshot, tree.path) || tree.bare) {
    return "The main worktree cannot be deleted here";
  }
  if (tree.locked) {
    return "Unlock this worktree in Git before deleting it";
  }
  if (tree.prunable) {
    return "Use Git worktree prune to clean up missing worktrees";
  }
  return null;
}

/** Whether Open worktree applies to `tree`: a registered checkout that exists on disk. */
export function canOpenWorktree(tree: RepositoryWorktree | undefined): boolean {
  return tree !== undefined && !tree.bare && !tree.prunable;
}

/** The newest progress sample `notices` carry for `operationId`, or `null`. */
export function progressForOperation(
  notices: readonly ChangeNotice[],
  operationId: string,
): OperationProgress | null {
  let latest: OperationProgress | null = null;
  for (const notice of notices) {
    const { kind } = notice;
    if (typeof kind === "object" && "OperationProgressed" in kind) {
      if (kind.OperationProgressed.operation_id === operationId) {
        latest = kind.OperationProgressed.progress;
      }
    }
  }
  return latest;
}

/** The phase of a running Git command: `label` until Git reports, then Git's own phase name. */
export function progressPhase(label: string, progress: OperationProgress | null): string {
  return progress === null ? label : progress.phase;
}

/** How far the phase is: a percentage when Git knows the total (`45%`), else a count (`(812)`); `null` before Git reports. */
export function progressFigure(progress: OperationProgress | null): string | null {
  if (progress === null) {
    return null;
  }
  if (progress.total !== null && progress.total > 0) {
    const percent = Math.min(100, Math.floor((progress.completed / progress.total) * 100));
    return `${String(percent)}%`;
  }
  return `(${String(progress.completed)})`;
}

/** What the New worktree sheet has collected: the source branch, how it is checked out and the visible specifications. */
export interface CheckoutDraft {
  reference: string;
  /** A new branch for the worktree; blank checks out `reference` itself. */
  newBranch: string;
  detached: boolean;
  /** Prefer the worktree that already has `reference` checked out. */
  useExisting: boolean;
  showAll: boolean;
  selectedPaths: ReadonlySet<string>;
}

/** The new branch name as the core receives it: trimmed, blank when none is asked for. */
export function newBranchName(draft: CheckoutDraft): string {
  return draft.newBranch.trim();
}

/** The worktree that already has the draft's branch checked out and will be opened instead of created, if any. */
export function existingWorktreeFor(
  draft: CheckoutDraft,
  branch: RepositoryBranch | undefined,
): string | null {
  if (!draft.useExisting || newBranchName(draft) !== "" || draft.detached) {
    return null;
  }
  return branch?.worktree_path ?? null;
}

/** True when the branch is checked out elsewhere and nothing (new branch, detached copy, existing worktree) lets it be used again. */
export function branchCheckedOutElsewhere(
  draft: CheckoutDraft,
  branch: RepositoryBranch | undefined,
): boolean {
  return (
    branch !== undefined &&
    branch.worktree_path !== null &&
    existingWorktreeFor(draft, branch) === null &&
    newBranchName(draft) === "" &&
    !draft.detached
  );
}

/** The last component of a project-relative path (`specs/auth` gives `auth`). */
export function lastPathComponent(path: string): string {
  return (
    path
      .split("/")
      .filter((part) => part !== "")
      .pop() ?? path
  );
}

/** The relative paths the new project shows, or `null` for all specifications. */
export function chosenPaths(draft: CheckoutDraft): string[] | null {
  return draft.showAll ? null : [...draft.selectedPaths].sort();
}

/** Whether the sheet can create or open: a loaded preview, a usable branch and at least one specification. */
export function canSubmitCheckout(
  draft: CheckoutDraft,
  branch: RepositoryBranch | undefined,
  previewLoaded: boolean,
): boolean {
  return (
    previewLoaded &&
    !branchCheckedOutElsewhere(draft, branch) &&
    (draft.showAll || draft.selectedPaths.size > 0)
  );
}

/**
 * The specification to select after a worktree opens, as the native app does: the first available
 * one among those chosen, else `undefined` (the project is selected instead).
 */
export function firstChosenSpecification(
  project: ProjectRow | undefined,
  paths: readonly string[] | null,
): SpecificationRow | undefined {
  return project?.specifications.find(
    (specification) =>
      specification.available && (paths === null || paths.includes(specification.relative_path)),
  );
}

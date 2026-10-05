import type { RepositoryBranch, RepositorySnapshot, RepositoryWorktree } from "../../generated/bindings";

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

/** The checked-out branch, `Detached at <sha>`, or `No commits`. */
export function checkoutName(snapshot: RepositorySnapshot): string {
  if (snapshot.branch !== null) {
    return snapshot.branch;
  }
  return snapshot.head === null ? "No commits" : `Detached at ${shortCommit(snapshot.head)}`;
}

/** Git lists the main worktree first; a checkout elsewhere is a linked worktree. */
export function isLinkedWorktree(snapshot: RepositorySnapshot): boolean {
  const main = snapshot.worktrees[0];
  return main !== undefined && main.path !== snapshot.root;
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
  if (snapshot.branch !== null) {
    return snapshot.branch;
  }
  return snapshot.head === null ? "No commits" : `Detached · ${shortCommit(snapshot.head)}`;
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

/** A worktree's title: its branch, `Detached at <sha>`, or `Bare repository`. */
export function worktreeName(tree: RepositoryWorktree): string {
  if (tree.branch !== null) {
    return tree.branch;
  }
  return tree.head === null ? "Bare repository" : `Detached at ${shortCommit(tree.head)}`;
}

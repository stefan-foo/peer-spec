import type {
  RecentBranch,
  RepositoryBranch,
  RepositorySnapshot,
  RepositoryWorktree,
} from "../../generated/bindings";
import { lastPathComponent, worktreeName } from "./repositoryModel";

/** One ordered, name-only branch list for Git navigation; remote copies use their local row. */
export function branchRows(snapshot: RepositorySnapshot, query: string): RepositoryBranch[] {
  const locals = snapshot.branches.filter((branch) => !branch.remote);
  const upstreams = new Set(locals.flatMap((branch) => (branch.upstream === null ? [] : [branch.upstream])));
  const normalized = query.trim().toLocaleLowerCase();
  return snapshot.branches
    .filter((branch) => {
      if (branch.remote && upstreams.has(branch.name)) {
        return false;
      }
      return branch.name.toLocaleLowerCase().includes(normalized);
    })
    .sort((left, right) => {
      const rank = (branch: RepositoryBranch) =>
        branch.name === snapshot.branch && !branch.remote ? 0 : branch.remote ? 2 : 1;
      return rank(left) - rank(right) || left.name.localeCompare(right.name);
    });
}

/** The popover's sections, in the order they appear. */
export type GitSection = "Recent" | "Local branches" | "Worktrees" | "Remote branches";

/**
 * One row of the Git popover. A branch another worktree holds is shown once, as that worktree's
 * row, and the current branch is the popover's header, so no branch is listed twice.
 */
export type GitRow = { id: string; section: GitSection } & (
  | { kind: "branch"; branch: RepositoryBranch }
  | { kind: "worktree"; tree: RepositoryWorktree; branch: RepositoryBranch | null }
);

/** The id of a worktree's row; a branch row's id is its reference. */
export function worktreeRowId(path: string): string {
  return `worktree:${path}`;
}

/**
 * The rows the popover lists for `query`: the recently checked-out branches (only while the query
 * is blank), the other local branches, the worktrees besides the current one, then the remote
 * branches. A query keeps the rows whose branch name or worktree folder contains it.
 */
export function gitRows(
  snapshot: RepositorySnapshot,
  query: string,
  recent: readonly RecentBranch[],
): GitRow[] {
  const normalized = query.trim().toLocaleLowerCase();
  const free = branchRows(snapshot, query).filter(
    (branch) => branch.worktree_path === null && !(branch.name === snapshot.branch && !branch.remote),
  );
  const recentOrder = new Map(recent.map((branch, index) => [branch.reference, index]));
  const recentBranches =
    normalized === ""
      ? free
          .filter((branch) => recentOrder.has(branch.reference))
          .sort(
            (left, right) => (recentOrder.get(left.reference) ?? 0) - (recentOrder.get(right.reference) ?? 0),
          )
      : [];
  const listedAsRecent = new Set(recentBranches.map((branch) => branch.reference));
  const branchRow = (branch: RepositoryBranch, section: GitSection): GitRow => ({
    id: branch.reference,
    section,
    kind: "branch",
    branch,
  });
  const trees = snapshot.worktrees
    .filter(
      (tree) =>
        tree.path !== snapshot.root &&
        (worktreeName(tree).toLocaleLowerCase().includes(normalized) ||
          lastPathComponent(tree.path.replaceAll("\\", "/")).toLocaleLowerCase().includes(normalized)),
    )
    .map((tree): GitRow => ({
      id: worktreeRowId(tree.path),
      section: "Worktrees",
      kind: "worktree",
      tree,
      branch: snapshot.branches.find((branch) => !branch.remote && branch.name === tree.branch) ?? null,
    }));
  return [
    ...recentBranches.map((branch) => branchRow(branch, "Recent")),
    ...free
      .filter((branch) => !branch.remote && !listedAsRecent.has(branch.reference))
      .map((branch) => branchRow(branch, "Local branches")),
    ...trees,
    ...free
      .filter((branch) => branch.remote && !listedAsRecent.has(branch.reference))
      .map((branch) => branchRow(branch, "Remote branches")),
  ];
}

/** What a row's menu can do. The first kind is what a click and Return run. */
export type RowActionKind = "checkout" | "worktree" | "open" | "new" | "copy" | "delete";

/** Actions available for a row's ownership state; the core rechecks before every write. */
export function rowActionKinds(row: GitRow): RowActionKind[] {
  if (row.kind === "worktree") {
    return row.branch === null ? ["open", "delete"] : ["open", "new", "copy", "delete"];
  }
  return ["checkout", "worktree", "new", "copy"];
}

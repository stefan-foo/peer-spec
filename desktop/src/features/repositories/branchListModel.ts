import type {
  RecentBranch,
  RepositoryBranch,
  RepositorySnapshot,
  RepositoryWorktree,
} from "../../generated/bindings";
import { lastPathComponent } from "./repositoryModel";

/** One ordered, name-only branch list for Git navigation; remote copies use their local row. */
export function branchRows(snapshot: RepositorySnapshot): RepositoryBranch[] {
  const locals = snapshot.branches.filter((branch) => !branch.remote);
  const upstreams = new Set(locals.flatMap((branch) => (branch.upstream === null ? [] : [branch.upstream])));
  return snapshot.branches
    .filter((branch) => !(branch.remote && upstreams.has(branch.name)))
    .sort((left, right) => {
      const rank = (branch: RepositoryBranch) =>
        branch.name === snapshot.branch && !branch.remote ? 0 : branch.remote ? 2 : 1;
      return rank(left) - rank(right) || left.name.localeCompare(right.name);
    });
}

/** The branch list's sections, in the order they appear. */
export type GitSection = "Recent" | "Local branches" | "Remote branches";

/**
 * One row of the Git panel's branch or worktree list. A branch another worktree holds is a
 * `worktree` row in both lists: it can only be opened there. `section` is `null` in the worktree list.
 */
export type GitRow = { id: string; section: GitSection | null } & (
  | { kind: "branch"; branch: RepositoryBranch }
  | { kind: "worktree"; tree: RepositoryWorktree; branch: RepositoryBranch | null; current: boolean }
);

/** The id of a worktree's row; a branch row's id is its reference. */
export function worktreeRowId(path: string): string {
  return `worktree:${path}`;
}

/** The folder name of a worktree. */
export function worktreeFolder(tree: RepositoryWorktree): string {
  return lastPathComponent(tree.path.replaceAll("\\", "/"));
}

/**
 * The branches listed for `query`: the recently checked-out ones (only while the query is blank),
 * the other local branches, then the remote ones. The current branch is the panel's header, so it
 * is left out. A query keeps the branches whose name, or whose worktree's folder, contains it.
 */
export function gitRows(
  snapshot: RepositorySnapshot,
  query: string,
  recent: readonly RecentBranch[],
): GitRow[] {
  const normalized = query.trim().toLocaleLowerCase();
  const holders = new Map(
    snapshot.worktrees.flatMap((tree) => (tree.branch === null ? [] : [[tree.branch, tree] as const])),
  );
  const recentOrder = new Map(recent.map((branch, index) => [branch.reference, index]));
  const rows = branchRows(snapshot)
    .filter((branch) => branch.remote || branch.name !== snapshot.branch)
    .map((branch): GitRow => {
      const tree = branch.remote ? undefined : holders.get(branch.name);
      const section = branch.remote ? "Remote branches" : "Local branches";
      return tree === undefined
        ? { id: branch.reference, section, kind: "branch", branch }
        : { id: branch.reference, section, kind: "worktree", tree, branch, current: false };
    });
  if (normalized !== "") {
    return rows.filter(
      (row) =>
        row.branch?.name.toLocaleLowerCase().includes(normalized) === true ||
        (row.kind === "worktree" && worktreeFolder(row.tree).toLocaleLowerCase().includes(normalized)),
    );
  }
  const order = (row: GitRow) => recentOrder.get(row.id) ?? 0;
  return [
    ...rows
      .filter((row) => recentOrder.has(row.id))
      .sort((left, right) => order(left) - order(right))
      .map((row): GitRow => ({ ...row, section: "Recent" })),
    ...rows.filter((row) => !recentOrder.has(row.id)),
  ];
}

/** Every worktree of the repository, the one this project is in first. */
export function worktreeRows(snapshot: RepositorySnapshot): GitRow[] {
  return snapshot.worktrees
    .filter((tree) => !tree.bare)
    .map((tree) => ({
      id: worktreeRowId(tree.path),
      section: null,
      kind: "worktree" as const,
      tree,
      branch: snapshot.branches.find((branch) => !branch.remote && branch.name === tree.branch) ?? null,
      current: tree.path === snapshot.root,
    }))
    .sort((left, right) => Number(right.current) - Number(left.current));
}

/** What a row's menu can do. */
export type RowActionKind = "checkout" | "worktree" | "open" | "new" | "copy" | "delete";

/** Actions available for a row's ownership state; the core rechecks before every write. */
export function rowActionKinds(row: GitRow): RowActionKind[] {
  if (row.kind === "worktree") {
    const branch: RowActionKind[] = row.branch === null ? [] : ["new", "copy"];
    return row.current ? branch : ["open", ...branch, "delete"];
  }
  return ["checkout", "worktree", "new", "copy"];
}

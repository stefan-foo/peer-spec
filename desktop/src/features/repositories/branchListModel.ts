import type { RepositoryBranch, RepositorySnapshot } from "../../generated/bindings";

/** One ordered, name-only branch list for Git navigation; remote copies use their local row. */
export function branchRows(snapshot: RepositorySnapshot, query: string): RepositoryBranch[] {
  const locals = snapshot.branches.filter((branch) => !branch.remote);
  const upstreams = new Set(locals.flatMap((branch) => (branch.upstream === null ? [] : [branch.upstream])));
  const names = new Set(locals.map((branch) => branch.name));
  const normalized = query.trim().toLocaleLowerCase();
  return snapshot.branches
    .filter((branch) => {
      if (
        branch.remote &&
        (upstreams.has(branch.name) || names.has(branch.name.slice(branch.name.indexOf("/") + 1)))
      ) {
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

/** The holding worktree's folder, with an explicit word for the current checkout. */
export function branchBadge(branch: RepositoryBranch, root: string): string | null {
  if (branch.worktree_path === null) return null;
  if (branch.worktree_path === root) return "Current";
  return branch.worktree_path.split(/[\\/]/).filter(Boolean).at(-1) ?? branch.worktree_path;
}

/** Actions available for a branch's ownership state; the core rechecks before every write. */
export function branchActionKinds(
  branch: RepositoryBranch,
  root: string,
): ("checkout" | "worktree" | "open" | "new" | "copy")[] {
  if (branch.worktree_path === root) return ["new", "copy"];
  if (branch.worktree_path !== null) return ["open", "new", "copy"];
  return ["checkout", "worktree", "new", "copy"];
}

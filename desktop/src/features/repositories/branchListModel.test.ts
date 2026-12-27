import { describe, expect, it } from "vitest";
import type { RepositoryBranch, RepositorySnapshot } from "../../generated/bindings";
import { branchRows, gitRows, rowActionKinds, worktreeRows } from "./branchListModel";

const branch = (name: string, change: Partial<RepositoryBranch> = {}): RepositoryBranch => ({
  name,
  reference: `refs/heads/${name}`,
  remote: false,
  worktree_path: null,
  upstream: null,
  committed_at: 1,
  ...change,
});
const snapshot: RepositorySnapshot = {
  root: "/repo",
  common_directory: "/repo/.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: "abc",
  has_changes: false,
  upstream: null,
  ahead: 0,
  behind: 0,
  last_fetch: null,
  worktrees: [],
  branches: [
    branch("zeta"),
    branch("origin/main", { remote: true }),
    branch("main", { upstream: "origin/main", worktree_path: "/repo" }),
    branch("upstream/review", { remote: true }),
    branch("feature/review", { worktree_path: "C:\\work\\review-copy" }),
  ],
};

describe("Git branch navigation", () => {
  it("keeps current first, locals before remotes, and lists a tracked remote only through its local copy", () => {
    expect(branchRows(snapshot).map((row) => row.name)).toEqual([
      "main",
      "feature/review",
      "zeta",
      "upstream/review",
    ]);
    expect(gitRows(snapshot, " REVIEW ", []).map((row) => row.branch?.name)).toEqual([
      "feature/review",
      "upstream/review",
    ]);
  });
  it("keeps same-named branches from a different remote reachable", () => {
    const multipleRemotes = {
      ...snapshot,
      branches: [
        branch("topic", { upstream: "origin/topic" }),
        branch("origin/topic", { remote: true }),
        branch("upstream/topic", { remote: true }),
      ],
    };
    expect(branchRows(multipleRemotes).map((row) => row.name)).toEqual(["topic", "upstream/topic"]);
    expect(gitRows(multipleRemotes, "upstream/topic", []).map((row) => row.branch?.name)).toEqual([
      "upstream/topic",
    ]);
  });
  it("lists the current branch only as the header and every worktree in its own list", () => {
    const withWorktrees: RepositorySnapshot = {
      ...snapshot,
      worktrees: [
        { path: "/repo", branch: "main", head: "abc", bare: false, locked: false, prunable: false },
        {
          path: "/work/review-copy",
          branch: "feature/review",
          head: "def",
          bare: false,
          locked: false,
          prunable: false,
        },
        {
          path: "/work/detached",
          branch: null,
          head: "0123456789",
          bare: false,
          locked: false,
          prunable: false,
        },
      ],
    };
    const recent = [{ reference: "refs/heads/zeta", name: "zeta", remote: false }];
    expect(gitRows(withWorktrees, "", recent).map((row) => [row.section, row.id])).toEqual([
      ["Recent", "refs/heads/zeta"],
      ["Local branches", "refs/heads/feature/review"],
      ["Remote branches", "refs/heads/upstream/review"],
    ]);
    // A query searches branch names and the folders of their worktrees, and drops Recent.
    expect(gitRows(withWorktrees, "review", recent).map((row) => row.id)).toEqual([
      "refs/heads/feature/review",
      "refs/heads/upstream/review",
    ]);
    expect(gitRows(withWorktrees, "review-copy", [])).toHaveLength(1);
    expect(
      worktreeRows(withWorktrees).map((row) => [row.id, row.kind === "worktree" && row.current]),
    ).toEqual([
      ["worktree:/repo", true],
      ["worktree:/work/review-copy", false],
      ["worktree:/work/detached", false],
    ]);
  });
  it("offers the actions a row supports", () => {
    const [free] = gitRows(snapshot, "zeta", []);
    expect(free && rowActionKinds(free)).toEqual(["checkout", "worktree", "new", "copy"]);
    const held: RepositorySnapshot = {
      ...snapshot,
      worktrees: [
        {
          path: "/work/review-copy",
          branch: "feature/review",
          head: "def",
          bare: false,
          locked: false,
          prunable: false,
        },
      ],
    };
    const [tree] = gitRows(held, "review-copy", []);
    expect(tree && rowActionKinds(tree)).toEqual(["open", "new", "copy", "delete"]);
    const [current] = worktreeRows({
      ...snapshot,
      worktrees: [
        { path: "/repo", branch: "main", head: "abc", bare: false, locked: false, prunable: false },
      ],
    });
    expect(current && rowActionKinds(current)).toEqual(["new", "copy"]);
  });
});

import { describe, expect, it } from "vitest";
import type { RepositoryBranch, RepositorySnapshot } from "../../generated/bindings";
import { branchRows, gitRows, rowActionKinds } from "./branchListModel";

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
    expect(branchRows(snapshot, "").map((row) => row.name)).toEqual([
      "main",
      "feature/review",
      "zeta",
      "upstream/review",
    ]);
    expect(branchRows(snapshot, " REVIEW ").map((row) => row.name)).toEqual([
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
    expect(branchRows(multipleRemotes, "").map((row) => row.name)).toEqual(["topic", "upstream/topic"]);
    expect(branchRows(multipleRemotes, "upstream/topic").map((row) => row.name)).toEqual(["upstream/topic"]);
  });
  it("lists every branch once: the current one is the header and a branch another worktree holds is that worktree", () => {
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
      ["Worktrees", "worktree:/work/review-copy"],
      ["Worktrees", "worktree:/work/detached"],
      ["Remote branches", "refs/heads/upstream/review"],
    ]);
    // A query searches branch names and worktree folders, drops Recent, and finds a held branch as its worktree.
    expect(gitRows(withWorktrees, "review", recent).map((row) => row.id)).toEqual([
      "worktree:/work/review-copy",
      "refs/heads/upstream/review",
    ]);
    expect(gitRows(withWorktrees, "detached", [])).toHaveLength(1);
  });
  it("offers the actions a row supports and the first one is what a click runs", () => {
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
  });
});

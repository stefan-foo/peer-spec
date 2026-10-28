import { describe, expect, it } from "vitest";
import type { RepositoryBranch, RepositorySnapshot } from "../../generated/bindings";
import { branchActionKinds, branchBadge, branchRows } from "./branchListModel";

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
  it("uses the holding worktree folder and only offers supported checkout actions", () => {
    const held = branch("feature/review", { worktree_path: "C:\\work\\review-copy" });
    expect(branchBadge(held, "/repo")).toBe("review-copy");
    expect(branchActionKinds(held, "/repo")).toEqual(["open", "new", "copy"]);
    expect(branchActionKinds(branch("main", { worktree_path: "/repo" }), "/repo")).toEqual(["new", "copy"]);
    expect(branchActionKinds(branch("free"), "/repo")).toEqual(["checkout", "worktree", "new", "copy"]);
  });
});

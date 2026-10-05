import { describe, expect, it } from "vitest";

import type { RepositorySnapshot } from "../../generated/bindings";
import { type RepositoryEntry, filterBranches, footerTitle, isLinkedWorktree } from "./repositoryModel";

const snapshot: RepositorySnapshot = {
  root: "C:/repo",
  common_directory: "C:/repo/.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: "0123456789abcdef",
  has_changes: false,
  branches: [
    { reference: "refs/remotes/origin/main", name: "origin/main", remote: true, worktree_path: null },
    { reference: "refs/heads/main", name: "main", remote: false, worktree_path: "C:/repo" },
    { reference: "refs/heads/topic", name: "topic", remote: false, worktree_path: null },
  ],
  worktrees: [{ path: "C:/repo", branch: "main", head: null, bare: false, locked: false, prunable: false }],
};

const entry = (change: Partial<RepositoryEntry>): RepositoryEntry => ({
  snapshot: undefined,
  loading: false,
  failure: null,
  ...change,
});

describe("footerTitle", () => {
  it("shows the unavailable Git state when the first read fails, e.g. Git too old (SCN-227)", () => {
    expect(
      footerTitle(entry({ failure: "Peer Spec needs Git 2.36 or later, but found git version 2.30.0." })),
    ).toBe("Git unavailable");
  });

  it("is hidden outside Git, loading before the first read, and names detached and empty checkouts", () => {
    expect(footerTitle(entry({ snapshot: null }))).toBeNull();
    expect(footerTitle(entry({ loading: true }))).toBe("Git…");
    expect(footerTitle(entry({ snapshot: { ...snapshot, branch: null } }))).toBe("Detached · 0123456");
    expect(footerTitle(entry({ snapshot: { ...snapshot, branch: null, head: null } }))).toBe("No commits");
  });

  it("keeps the last snapshot when a refresh fails", () => {
    expect(footerTitle(entry({ snapshot, failure: "Git failed" }))).toBe("main");
  });
});

describe("repository lists", () => {
  it("lists local branches before remote ones and filters by name", () => {
    expect(filterBranches(snapshot.branches, "").map((branch) => branch.name)).toEqual([
      "main",
      "topic",
      "origin/main",
    ]);
    expect(filterBranches(snapshot.branches, " MAIN ").map((branch) => branch.name)).toEqual([
      "main",
      "origin/main",
    ]);
  });

  it("treats a checkout away from Git's first worktree as linked", () => {
    expect(isLinkedWorktree(snapshot)).toBe(false);
    expect(isLinkedWorktree({ ...snapshot, root: "C:/repo-topic" })).toBe(true);
  });
});

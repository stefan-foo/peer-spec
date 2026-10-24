import { describe, expect, it } from "vitest";

import type { ChangeNotice, RepositorySnapshot, RepositoryWorktree } from "../../generated/bindings";
import {
  type CheckoutDraft,
  type RepositoryEntry,
  branchCheckedOutElsewhere,
  canSubmitCheckout,
  chosenPaths,
  deletionUnavailableReason,
  existingWorktreeFor,
  filterBranches,
  filterSpecificationChoices,
  footerTitle,
  isLinkedWorktree,
  worktreeLocation,
  newBranchName,
  progressFigure,
  progressForOperation,
  progressPhase,
} from "./repositoryModel";

const snapshot: RepositorySnapshot = {
  root: "C:/repo",
  common_directory: "C:/repo/.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: "0123456789abcdef",
  has_changes: false,
  upstream: "origin/main",
  ahead: 0,
  behind: 0,
  last_fetch: 1792800000,
  branches: [
    {
      reference: "refs/remotes/origin/main",
      name: "origin/main",
      remote: true,
      worktree_path: null,
      upstream: null,
      committed_at: 1792800000,
    },
    {
      reference: "refs/heads/main",
      name: "main",
      remote: false,
      worktree_path: "C:/repo",
      upstream: "origin/main",
      committed_at: 1792800000,
    },
    {
      reference: "refs/heads/topic",
      name: "topic",
      remote: false,
      worktree_path: null,
      upstream: null,
      committed_at: 1792800000,
    },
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

  it("filters specifications by title or path and keeps their order", () => {
    const choices = [
      { path: "specs/auth", title: "Sign in" },
      { path: "specs/billing", title: "Invoices" },
      { path: "docs/Auth-notes", title: "Notes" },
    ];
    expect(filterSpecificationChoices(choices, "  ").map((choice) => choice.path)).toEqual([
      "specs/auth",
      "specs/billing",
      "docs/Auth-notes",
    ]);
    expect(filterSpecificationChoices(choices, " AUTH ").map((choice) => choice.path)).toEqual([
      "specs/auth",
      "docs/Auth-notes",
    ]);
    expect(filterSpecificationChoices(choices, "invoice").map((choice) => choice.path)).toEqual([
      "specs/billing",
    ]);
    expect(filterSpecificationChoices(choices, "nothing")).toEqual([]);
  });

  it("treats a checkout away from Git's first worktree as linked", () => {
    expect(isLinkedWorktree(snapshot)).toBe(false);
    expect(isLinkedWorktree({ ...snapshot, root: "C:/repo-topic" })).toBe(true);
  });
});

const tree = (change: Partial<RepositoryWorktree>): RepositoryWorktree => ({
  path: "C:/repo-topic",
  branch: "topic",
  head: null,
  bare: false,
  locked: false,
  prunable: false,
  ...change,
});

describe("deleting a worktree", () => {
  const worktrees = [
    tree({ path: "C:/repo", branch: "main" }),
    tree({ path: "C:/repo-topic" }),
    tree({ path: "C:/repo-other", branch: "other" }),
    tree({ path: "C:/repo-locked", locked: true }),
    tree({ path: "C:/repo-gone", prunable: true }),
  ];
  const linked = { ...snapshot, root: "C:/repo-topic", worktrees };

  it("explains why the current, main, locked and missing worktrees cannot be deleted", () => {
    expect(deletionUnavailableReason(linked, worktrees, undefined)).toBe("Select a worktree");
    expect(deletionUnavailableReason(linked, worktrees, "C:/repo-topic")).toMatch(/current worktree/);
    expect(deletionUnavailableReason(linked, worktrees, "C:/repo")).toMatch(/main worktree/);
    expect(deletionUnavailableReason(linked, worktrees, "C:/repo-locked")).toMatch(/Unlock/);
    expect(deletionUnavailableReason(linked, worktrees, "C:/repo-gone")).toMatch(/prune/);
  });

  it("leaves another linked worktree to the core's preview", () => {
    expect(deletionUnavailableReason(linked, worktrees, "C:/repo-other")).toBeNull();
  });
});

describe("Git progress", () => {
  const progressed = (operationId: string, completed: number, total: number | null): ChangeNotice => ({
    sequence: completed,
    kind: {
      OperationProgressed: {
        operation_id: operationId,
        progress: { phase: "Receiving objects", completed, total },
      },
    },
  });

  it("takes the newest sample of the operation and ignores other operations", () => {
    const notices = [progressed("a", 10, 100), progressed("b", 99, 100), progressed("a", 45, 100)];
    expect(progressForOperation(notices, "a")?.completed).toBe(45);
    expect(progressForOperation(notices, "c")).toBeNull();
  });

  it("shows the label until Git reports, then its phase with a percentage or a count", () => {
    const receiving = { phase: "Receiving objects", completed: 45, total: 100 };
    const counting = { phase: "Counting objects", completed: 812, total: null };
    expect(progressPhase("Fetching branches…", null)).toBe("Fetching branches…");
    expect(progressFigure(null)).toBeNull();
    expect(progressPhase("Fetching branches…", receiving)).toBe("Receiving objects");
    expect(progressFigure(receiving)).toBe("45%");
    expect(progressPhase("Fetching branches…", counting)).toBe("Counting objects");
    expect(progressFigure(counting)).toBe("(812)");
  });
});

describe("the worktree sheet", () => {
  const draft = (change: Partial<CheckoutDraft>): CheckoutDraft => ({
    reference: "refs/heads/topic",
    newBranch: "",
    detached: false,
    useExisting: true,
    showAll: false,
    selectedPaths: new Set(),
    ...change,
  });
  const inUse = {
    reference: "refs/heads/topic",
    name: "topic",
    remote: false,
    worktree_path: "C:/repo-topic",
    upstream: null,
    committed_at: 1792800000,
  };
  const free = {
    reference: "refs/heads/free",
    name: "free",
    remote: false,
    worktree_path: null,
    upstream: null,
    committed_at: 1792800000,
  };

  it("opens the branch's own worktree unless a new branch or a detached copy is asked for", () => {
    expect(existingWorktreeFor(draft({}), inUse)).toBe("C:/repo-topic");
    expect(existingWorktreeFor(draft({ newBranch: "next" }), inUse)).toBeNull();
    expect(existingWorktreeFor(draft({ detached: true }), inUse)).toBeNull();
    expect(existingWorktreeFor(draft({ useExisting: false }), free)).toBeNull();
  });

  it("treats a blank or padded new branch name by its trimmed value", () => {
    expect(newBranchName(draft({ newBranch: "  next " }))).toBe("next");
    expect(newBranchName(draft({ newBranch: "   " }))).toBe("");
    // Only spaces do not count as a new branch: the existing worktree still opens.
    expect(existingWorktreeFor(draft({ newBranch: "   " }), inUse)).toBe("C:/repo-topic");
    expect(branchCheckedOutElsewhere(draft({ useExisting: false, newBranch: "  " }), inUse)).toBe(true);
    expect(branchCheckedOutElsewhere(draft({ useExisting: false, newBranch: " next " }), inUse)).toBe(false);
  });

  it("refuses a branch that is checked out elsewhere until another way is chosen", () => {
    const again = draft({ useExisting: false, showAll: true });
    expect(branchCheckedOutElsewhere(again, inUse)).toBe(true);
    expect(canSubmitCheckout(again, inUse, true)).toBe(false);
    expect(canSubmitCheckout({ ...again, detached: true }, inUse, true)).toBe(true);
    expect(canSubmitCheckout({ ...again, newBranch: "next" }, inUse, true)).toBe(true);
  });

  it("needs a loaded preview and at least one specification, or all of them", () => {
    expect(canSubmitCheckout(draft({ useExisting: false }), free, true)).toBe(false);
    expect(canSubmitCheckout(draft({ showAll: true }), free, false)).toBe(false);
    expect(canSubmitCheckout(draft({ selectedPaths: new Set(["specs/a"]) }), free, true)).toBe(true);
    expect(chosenPaths(draft({ selectedPaths: new Set(["specs/b", "specs/a"]) }))).toEqual([
      "specs/a",
      "specs/b",
    ]);
    expect(chosenPaths(draft({ showAll: true }))).toBeNull();
  });
});

describe("a worktree's location", () => {
  const listed = {
    ...snapshot,
    worktrees: [
      tree({ path: "C:\\work\\peer-spec", branch: "main" }),
      tree({ path: "C:\\work\\peer-spec\\.claude\\worktrees\\agent-1" }),
      tree({ path: "C:\\work\\peer-spec-topic" }),
    ],
  };

  it("starts a worktree inside the main one at the main folder's name", () => {
    expect(worktreeLocation(listed, listed.worktrees[1] as RepositoryWorktree)).toBe(
      "peer-spec\\.claude\\worktrees\\agent-1",
    );
  });

  it("keeps the whole path of the main worktree and of one beside it", () => {
    expect(worktreeLocation(listed, listed.worktrees[0] as RepositoryWorktree)).toBe("C:\\work\\peer-spec");
    expect(worktreeLocation(listed, listed.worktrees[2] as RepositoryWorktree)).toBe(
      "C:\\work\\peer-spec-topic",
    );
  });
});

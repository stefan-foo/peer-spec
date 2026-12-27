import { describe, expect, it } from "vitest";

import type {
  CheckoutMissing,
  CommitSource,
  LocalCode,
  LocalWorktree,
  PersonContext,
  RepositorySnapshot,
} from "../../generated/bindings";
import {
  carryStop,
  matchedText,
  matchPlan,
  offersMatch,
  switchStep,
  wantsFetch,
  worktreeStep,
} from "./matchVersionModel";

const head = "a".repeat(40);
const mine = "b".repeat(40);

const ana: PersonContext = {
  person: "Ana",
  pin: "p1",
  is_self: false,
  is_host: true,
  branch: "feature/x",
  head_short: head.slice(0, 7),
  head,
  outside_spec_changes: false,
  state: "Matches",
  distance: null,
  commit: "Present",
  remote_branch: "Pushed",
};

const guest: PersonContext = {
  ...ana,
  person: "",
  pin: null,
  is_self: true,
  is_host: false,
  branch: "main",
  head_short: mine.slice(0, 7),
  head: mine,
  state: "DifferentCommit",
};

const current: LocalWorktree = {
  path: "C:\\work\\repo",
  branch: "main",
  head: mine,
  project_id: "p",
  project_label: "Repo",
  current: true,
};

function local(overrides: Partial<LocalCode> = {}, agentRunning = false): LocalCode {
  return {
    checkout: {
      Ready: {
        project_id: "p",
        project_label: "Repo",
        root: "C:\\work\\repo",
        agent_running: agentRunning,
      },
    },
    worktrees: [current],
    has_remote: true,
    candidates: [],
    ...overrides,
  };
}

/** The menu as label, disabled and title, and the default's label. */
function shown(person: PersonContext, you: PersonContext, code: LocalCode) {
  const plan = matchPlan(person, you, code);
  return {
    entries: plan.options.map((option) => [option.label, option.disabled, option.title]),
    primary: plan.primary?.label ?? null,
    reason: plan.reason,
    fixes: plan.fixes.map((fix) => fix.label),
  };
}

describe("the ways onto another person's version", () => {
  it("switches a clean guest checkout by default and keeps a new worktree as the alternative", () => {
    expect(shown(ana, guest, local())).toEqual({
      entries: [
        ["Switch to feature/x", false, null],
        ["Open feature/x in new worktree", false, null],
      ],
      primary: "Switch to feature/x",
      reason: null,
      fixes: [],
    });
  });

  it("opens a new worktree by default while code changes or an agent are in the way", () => {
    const changed = shown(ana, { ...guest, outside_spec_changes: true }, local());
    expect(changed.entries[0]).toEqual([
      "Switch to feature/x",
      true,
      "You have uncommitted workspace changes. Commit or stash them, or open their version in a new worktree",
    ]);
    expect(changed.primary).toBe("Open feature/x in new worktree");
    const working = shown(ana, guest, local({}, true));
    expect(working.entries[0]).toEqual(["Switch to feature/x", true, "An agent is working in your checkout"]);
    expect(working.primary).toBe("Open feature/x in new worktree");
  });

  it("moves your branch forward when you are on their branch name", () => {
    expect(shown(ana, { ...guest, branch: "feature/x" }, local()).entries[0]).toEqual([
      "Update your feature/x",
      false,
      null,
    ]);
  });

  it("uses a worktree of yours already on their commit, or the one that has their branch", () => {
    const exact: LocalWorktree = {
      ...current,
      path: "C:\\work\\x",
      branch: null,
      head,
      current: false,
      project_id: null,
      project_label: null,
    };
    const onIt = shown(ana, guest, local({ worktrees: [current, exact] }));
    expect(onIt.primary).toBe("Use your worktree x");
    expect(onIt.entries.map(([label]) => label)).toEqual([
      "Use your worktree x",
      "Switch to feature/x",
      "Open feature/x in new worktree",
    ]);
    // Git lets no other checkout take a branch a worktree has, so Switch gives way to that worktree.
    const holding: LocalWorktree = { ...exact, branch: "feature/x", head: mine, project_label: "Feature" };
    const behind = shown(ana, guest, local({ worktrees: [current, holding] }));
    expect(behind.entries.map(([label]) => label)).toEqual([
      "Use your worktree Feature",
      "Open feature/x in new worktree",
    ]);
  });

  it("opens a new worktree by default on the host, whose branch is everyone's", () => {
    const host: PersonContext = { ...guest, is_host: true };
    const bo: PersonContext = { ...ana, person: "Bo", is_host: false };
    expect(shown(bo, host, local())).toEqual({
      entries: [
        ["Switch to feature/x", false, "Everyone in the shared specification will see it on the new branch"],
        ["Open feature/x in new worktree", false, null],
      ],
      primary: "Open feature/x in new worktree",
      reason: null,
      fixes: [],
    });
  });

  it("says why their commit cannot be reached before trying", () => {
    const detached = { ...ana, branch: null, commit: "Missing" as const };
    expect(shown(detached, guest, local())).toMatchObject({
      entries: [
        [
          `Open ${head.slice(0, 7)} in new worktree`,
          true,
          "Their commit isn't on a branch in your repository. Ask them to push it to a branch",
        ],
      ],
      primary: null,
      reason: "Their commit isn't on a branch in your repository. Ask them to push it to a branch",
    });
    const noRemote = shown({ ...ana, commit: "Missing" }, guest, local({ has_remote: false }));
    expect(noRemote.reason).toBe("Their commit isn't in your repository, which has no remote");
    // A branch that may not be pushed yet is still tried: a fetch may bring it.
    const unpushed = shown({ ...ana, remote_branch: "NotPushed", commit: "Missing" }, guest, local());
    expect(unpushed.entries[1]).toEqual([
      "Open feature/x in new worktree",
      false,
      "Their branch may not be pushed yet",
    ]);
  });

  it("offers what makes a checkout available when there is none", () => {
    const missing = (reason: CheckoutMissing, candidates: LocalCode["candidates"] = []) =>
      shown(ana, guest, { checkout: { Missing: { reason } }, worktrees: [], has_remote: false, candidates });
    expect(missing("NoMatchingProject")).toEqual({
      entries: [],
      primary: null,
      reason: "Open your checkout of the shared repository as a project",
      fixes: ["Add your checkout…"],
    });
    expect(missing({ Untrusted: { project_id: "p", project_label: "Repo" } }).fixes).toEqual(["Trust Repo"]);
    expect(missing("CheckoutClosed")).toMatchObject({
      reason: "Your checkout is no longer open. Add it as a project again",
      fixes: ["Add your checkout…"],
    });
    expect(
      missing("SeveralCheckouts", [
        { project_label: "Repo", root: "C:\\a", trusted: true },
        { project_label: "Old", root: "C:\\b", trusted: false },
        { project_label: "Second", root: "C:\\c", trusted: true },
      ]).fixes,
    ).toEqual(["Use Repo", "Use Second"]);
    expect(missing("NoRepositoryShared")).toMatchObject({
      fixes: [],
      reason: "The host shares no repository",
    });
  });

  it("offers a match only for someone else on another commit", () => {
    expect(offersMatch(ana, guest)).toBe(true);
    expect(offersMatch(ana, { ...guest, head })).toBe(false);
    expect(offersMatch({ ...ana, head: null }, guest)).toBe(false);
  });
});

const snapshot: RepositorySnapshot = {
  root: "C:\\work\\repo",
  common_directory: "C:\\work\\repo\\.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: mine,
  has_changes: false,
  upstream: "origin/main",
  ahead: 0,
  behind: 0,
  last_fetch: 1792800000,
  branches: [
    {
      reference: "refs/remotes/origin/feature/x",
      name: "origin/feature/x",
      remote: true,
      worktree_path: null,
      upstream: null,
      committed_at: 1792800000,
    },
  ],
  worktrees: [],
};

const atCommit: CommitSource = {
  reference: "refs/remotes/origin/feature/x",
  reference_at_commit: true,
  commit_present: true,
};

describe("the flow's steps after the reads", () => {
  it("fetches only when their commit or a branch at it is missing", () => {
    expect(wantsFetch(atCommit, ana, local())).toBe(false);
    expect(wantsFetch({ ...atCommit, commit_present: false, reference_at_commit: false }, ana, local())).toBe(
      true,
    );
    expect(wantsFetch({ ...atCommit, commit_present: false }, ana, local({ has_remote: false }))).toBe(false);
    expect(wantsFetch({ ...atCommit, commit_present: false }, { ...ana, branch: null }, local())).toBe(false);
  });

  it("creates a worktree on the branch at their commit, else on the commit itself", () => {
    expect(worktreeStep(atCommit, snapshot)).toEqual({
      kind: "reference",
      reference: "refs/remotes/origin/feature/x",
      detached: false,
    });
    // Your own feature/x makes a tracking branch of that name impossible: a detached copy.
    const taken: RepositorySnapshot = {
      ...snapshot,
      branches: [
        ...snapshot.branches,
        {
          reference: "refs/heads/feature/x",
          name: "feature/x",
          remote: false,
          worktree_path: null,
          upstream: null,
          committed_at: 1792800000,
        },
      ],
    };
    expect(worktreeStep(atCommit, taken)).toMatchObject({ detached: true });
    expect(
      worktreeStep({ reference: null, reference_at_commit: false, commit_present: true }, snapshot),
    ).toEqual({
      kind: "commit",
    });
    expect(
      worktreeStep({ reference: null, reference_at_commit: false, commit_present: false }, snapshot),
    ).toEqual({
      kind: "stop",
      message: "Their branch isn't on the remote. Ask them to push it.",
    });
    expect(
      worktreeStep(
        { reference: "refs/remotes/origin/feature/x", reference_at_commit: false, commit_present: false },
        snapshot,
      ),
    ).toEqual({ kind: "stop", message: "Their latest commit isn't on the remote. Ask them to push it." });
  });

  it("switches to the branch at their commit, or to yours of that name and moves it forward", () => {
    expect(switchStep(atCommit, snapshot, "feature/x")).toEqual({
      kind: "switch",
      reference: "refs/remotes/origin/feature/x",
    });
    const yours: RepositorySnapshot = {
      ...snapshot,
      branches: [
        ...snapshot.branches,
        {
          reference: "refs/heads/feature/x",
          name: "feature/x",
          remote: false,
          worktree_path: null,
          upstream: null,
          committed_at: 1792800000,
        },
      ],
    };
    expect(switchStep(atCommit, yours, "feature/x")).toEqual({
      kind: "switchThenUpdate",
      reference: "refs/heads/feature/x",
    });
    const elsewhere: RepositorySnapshot = {
      ...snapshot,
      branches: [
        {
          reference: "refs/heads/feature/x",
          name: "feature/x",
          remote: false,
          worktree_path: "C:\\x",
          upstream: null,
          committed_at: 1792800000,
        },
      ],
    };
    expect(switchStep(atCommit, elsewhere, "feature/x")).toEqual({
      kind: "stop",
      message:
        "feature/x is checked out in C:\\x. Use that worktree, or open their version in a new worktree.",
      worktree: true,
    });
  });

  it("stops before Git for code changes or specification changes their version differs on", () => {
    expect(
      carryStop({ outside_changes: false, carried: 2, conflicting: [], outside_conflicting: [] }),
    ).toBeNull();
    expect(carryStop({ outside_changes: true, carried: 0, conflicting: [], outside_conflicting: [] })).toBe(
      "You have uncommitted workspace changes. Commit or stash them first, or open their version in a new worktree.",
    );
    expect(
      carryStop({
        outside_changes: false,
        carried: 0,
        conflicting: [".specs/a.md", ".specs/b.md"],
        outside_conflicting: [],
      }),
    ).toBe(
      "Your uncommitted changes to .specs/a.md and 1 more differ in their version. Commit them first, or open their version in a new worktree.",
    );
  });

  it("confirms where you are now", () => {
    expect(matchedText(ana, false, 0)).toBe("You're on feature/x, same as Ana.");
    expect(matchedText(ana, true, 0)).toBe("You're on feature/x in a worktree, same as Ana.");
    expect(matchedText(ana, false, 2)).toBe(
      "You're on feature/x, same as Ana. Your specification changes came along.",
    );
  });
});

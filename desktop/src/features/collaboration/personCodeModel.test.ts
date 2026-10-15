import { describe, expect, it } from "vitest";

import type {
  CommitSource,
  PersonContext,
  RepositoryBranch,
  RepositorySnapshot,
  SwitchBlocker,
} from "../../generated/bindings";
import {
  branchNotPushed,
  type CheckoutRead,
  hasPersonCode,
  latestNotOnRemote,
  notOnRemote,
  openStep,
  personCodeItems,
  switchStep,
} from "./personCodeModel";

const head = "a".repeat(40);

function person(overrides: Partial<PersonContext> = {}): PersonContext {
  return {
    person: "Ana",
    pin: "p".repeat(64),
    is_self: false,
    is_host: false,
    branch: "feature/x",
    head_short: head.slice(0, 7),
    head,
    outside_spec_changes: false,
    state: "DifferentCommit",
    distance: null,
    commit: "Present",
    remote_branch: "Pushed",
    ...overrides,
  };
}

const ready: CheckoutRead = {
  kind: "read",
  checkout: { Ready: { project_id: "p", has_remote: true, switch_blocker: null } },
};

/** The entries as `[label, disabled, title]`. */
function shown(read: CheckoutRead, who: PersonContext = person()) {
  return personCodeItems(who, read).map((item) => [item.label, item.disabled, item.title]);
}

describe("a person's code menu", () => {
  it("is offered for someone else whose branch or commit is known", () => {
    expect(hasPersonCode(person())).toBe(true);
    expect(hasPersonCode(person({ branch: null }))).toBe(true);
    expect(hasPersonCode(person({ branch: null, head: null, head_short: null }))).toBe(false);
    expect(hasPersonCode(person({ is_self: true }))).toBe(false);
  });

  it("offers every entry once the core found a checkout it can act on", () => {
    expect(shown(ready)).toEqual([
      ["Open feature/x in new worktree…", false, null],
      ["Switch to feature/x", false, null],
      ["Copy branch name", false, null],
      ["Copy commit hash", false, null],
    ]);
  });

  it("keeps Copy while the checkout is read, cannot be used or the read failed", () => {
    const reading = "Checking your checkout…";
    expect(shown({ kind: "reading" })).toEqual([
      ["Open feature/x in new worktree…", true, reading],
      ["Switch to feature/x", true, reading],
      ["Copy branch name", false, null],
      ["Copy commit hash", false, null],
    ]);
    const untrusted: CheckoutRead = {
      kind: "read",
      checkout: { Unavailable: { reason: "Untrusted" } },
    };
    expect(shown(untrusted).slice(0, 2)).toEqual([
      ["Open feature/x in new worktree…", true, "Trust your project to use Git with it"],
      ["Switch to feature/x", true, "Trust your project to use Git with it"],
    ]);
    const notGit: CheckoutRead = { kind: "read", checkout: { Unavailable: { reason: "NotGit" } } };
    expect(shown(notGit)[0]?.[2]).toBe("Your project isn't in a Git repository");
    expect(shown({ kind: "failed", message: "Git is too old." })[1]).toEqual([
      "Switch to feature/x",
      true,
      "Git is too old.",
    ]);
  });

  it("says why a switch would be refused", () => {
    const blocked = (switch_blocker: SwitchBlocker): CheckoutRead => ({
      kind: "read",
      checkout: { Ready: { project_id: "p", has_remote: true, switch_blocker } },
    });
    expect(shown(blocked("UncommittedChanges"))[1]).toEqual([
      "Switch to feature/x",
      true,
      "You have uncommitted changes",
    ]);
    expect(shown(blocked("AlreadyOnBranch"))[1]?.[2]).toBe("You're already on feature/x");
    expect(shown(blocked("AgentRunning"))[1]?.[2]).toBe("An agent is working in your checkout");
    expect(shown(blocked({ CheckedOutElsewhere: { path: "C:\\work\\x" } }))[1]?.[2]).toBe(
      "feature/x is checked out in C:\\work\\x",
    );
    // Open never touches the current checkout, so a switch blocker leaves it available.
    expect(shown(blocked("UncommittedChanges"))[0]?.[1]).toBe(false);
  });

  it("opens a detached HEAD only when this repository holds the commit", () => {
    const noBranch: CheckoutRead = {
      kind: "read",
      checkout: { Ready: { project_id: "p", has_remote: true, switch_blocker: "NoBranch" } },
    };
    expect(shown(noBranch, person({ branch: null, remote_branch: "Unknown" }))).toEqual([
      ["Open commit in detached worktree…", false, null],
      ["Switch to their branch", true, "They aren't on a branch"],
      ["Copy branch name", true, "They aren't on a branch"],
      ["Copy commit hash", false, null],
    ]);
    expect(shown(noBranch, person({ branch: null, commit: "Missing" }))[0]).toEqual([
      "Open commit in detached worktree…",
      true,
      "Their commit isn't in your repository",
    ]);
    expect(shown(noBranch, person({ branch: null, commit: "Unknown" }))[0]?.[1]).toBe(true);
  });

  it("cuts off what no fetch can reach and cautions about a branch the remote lacked", () => {
    const local: CheckoutRead = {
      kind: "read",
      checkout: { Ready: { project_id: "p", has_remote: false, switch_blocker: null } },
    };
    const missing = person({ commit: "Missing", remote_branch: "NoRemote" });
    expect(shown(local, missing).slice(0, 2)).toEqual([
      ["Open feature/x in new worktree…", true, "Their commit isn't in your repository, which has no remote"],
      ["Switch to feature/x", true, "Their commit isn't in your repository, which has no remote"],
    ]);
    // Without a remote, a commit this repository holds still opens.
    expect(shown(local, person({ remote_branch: "NoRemote" }))[0]).toEqual([
      "Open feature/x in new worktree…",
      false,
      null,
    ]);
    // The remote lacked their branch at the last fetch; the fetch the action runs may bring it.
    expect(shown(ready, person({ remote_branch: "NotPushed" })).slice(0, 2)).toEqual([
      ["Open feature/x in new worktree…", false, branchNotPushed],
      ["Switch to feature/x", false, branchNotPushed],
    ]);
    expect(shown(ready, person({ commit: "Missing", remote_branch: "NotPushed" }))[0]?.[1]).toBe(false);
    expect(shown(ready, person({ head: null, head_short: null }))[0]).toEqual([
      "Open feature/x in new worktree…",
      true,
      "Their commit isn't known yet",
    ]);
  });
});

function branch(reference: string, worktree: string | null = null): RepositoryBranch {
  const remote = reference.startsWith("refs/remotes/");
  return {
    reference,
    name: reference.replace(/^refs\/(heads|remotes)\//, ""),
    remote,
    worktree_path: worktree,
  };
}

function snapshot(branches: RepositoryBranch[]): RepositorySnapshot {
  return {
    root: "C:\\repo",
    common_directory: "C:\\repo\\.git",
    project_relative_path: "",
    revision: "r1",
    branch: "main",
    head: "b".repeat(40),
    has_changes: false,
    branches,
    worktrees: [],
  };
}

function source(reference: string | null, atCommit: boolean, present: boolean): CommitSource {
  return { reference, reference_at_commit: atCommit, commit_present: present };
}

describe("a guest's code menu", () => {
  it("links the checkout in place of Open and Switch while none is usable", () => {
    const unlinked = (reason: "NoLinkedCheckout" | "RelinkCheckout"): CheckoutRead => ({
      kind: "read",
      checkout: { Unavailable: { reason } },
    });
    expect(shown(unlinked("NoLinkedCheckout"))).toEqual([
      ["Link your checkout…", false, null],
      ["Copy branch name", false, null],
      ["Copy commit hash", false, null],
    ]);
    expect(shown(unlinked("RelinkCheckout"))[0]).toEqual([
      "Link your checkout…",
      false,
      "Your linked checkout must be linked again",
    ]);
    expect(shown({ kind: "noRepository" })[0]).toEqual([
      "Open feature/x in new worktree…",
      true,
      "The host shares no repository",
    ]);
  });
});

describe("after the fetch", () => {
  const remote = "refs/remotes/origin/feature/x";
  const local = "refs/heads/feature/x";

  it("opens the sheet on the ref at their commit, detached when it cannot be checked out again", () => {
    expect(openStep(source(remote, true, true), snapshot([branch(remote)]), head)).toEqual({
      kind: "checkout",
      reference: remote,
      detached: false,
    });
    // Their branch name is taken here by another branch: a tracking branch cannot be made.
    expect(openStep(source(remote, true, true), snapshot([branch(local), branch(remote)]), head)).toEqual({
      kind: "checkout",
      reference: remote,
      detached: true,
    });
    // Another worktree has the local branch (their checkout on this computer).
    expect(openStep(source(local, true, true), snapshot([branch(local, "C:\\theirs")]), head)).toEqual({
      kind: "checkout",
      reference: local,
      detached: true,
    });
  });

  it("opens the sheet on their commit when no branch of that name is at it", () => {
    expect(openStep(source(null, false, true), snapshot([]), head)).toEqual({ kind: "commit", commit: head });
  });

  it("stops before any sheet when their commit cannot be reached", () => {
    expect(openStep(source(null, false, false), snapshot([]), head)).toEqual({
      kind: "stop",
      message: notOnRemote,
    });
    expect(openStep(source(remote, false, false), snapshot([branch(remote)]), head)).toEqual({
      kind: "stop",
      message: latestNotOnRemote,
    });
  });

  it("switches to the ref at their commit unless the name is taken or held elsewhere", () => {
    expect(switchStep(source(remote, true, true), snapshot([branch(remote)]), "feature/x")).toEqual({
      kind: "switch",
      reference: remote,
    });
    expect(switchStep(source(local, true, true), snapshot([branch(local)]), "feature/x")).toEqual({
      kind: "switch",
      reference: local,
    });
    expect(
      switchStep(source(remote, true, true), snapshot([branch(local), branch(remote)]), "feature/x").kind,
    ).toBe("stop");
    expect(switchStep(source(null, false, false), snapshot([]), "feature/x")).toEqual({
      kind: "stop",
      message: notOnRemote,
    });
    expect(switchStep(source(null, false, true), snapshot([]), "feature/x")).toEqual({
      kind: "stop",
      message: "Their commit isn't on a branch here. Open it in a new worktree instead.",
    });
  });
});

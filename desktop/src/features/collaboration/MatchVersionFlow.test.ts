// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount } from "../../components/mountForTest";
import type { LocalCode, PersonContext, ProjectRow, RepositorySnapshot } from "../../generated/bindings";
import { linkReplicaCheckout } from "../../ipc/collaboration";
import {
  createRepositoryWorktree,
  fastForwardRepositoryBranch,
  fetchRepositoryBranches,
  repositoryCommitSource,
  repositorySnapshot,
  repositorySwitchCarry,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import type { MatchRoute } from "./matchVersionModel";
import { MatchVersionFlow } from "./MatchVersionFlow";

vi.mock("../../ipc/repositories", () => ({
  createCommitWorktree: vi.fn(),
  createRepositoryWorktree: vi.fn(),
  fastForwardRepositoryBranch: vi.fn(),
  fetchRepositoryBranches: vi.fn(),
  openRepositoryWorktree: vi.fn(),
  repositoryCommitSource: vi.fn(),
  repositorySnapshot: vi.fn(),
  repositorySwitchCarry: vi.fn(),
  switchRepositoryBranch: vi.fn(),
}));
vi.mock("../../ipc/collaboration", () => ({ linkReplicaCheckout: vi.fn(() => Promise.resolve(null)) }));
vi.mock("../../ipc/catalog", () => ({ openedProject: vi.fn(() => Promise.resolve(project)) }));
vi.mock("../../ipc/host", () => ({
  describeFailure: (error: unknown) => (error instanceof Error ? error.message : String(error)),
  failureCode: () => null,
}));
vi.mock("../../ipc/projects", () => ({ cancelOperation: vi.fn(), newOperationId: () => "op-1" }));
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ cache: { observeNotices: () => () => undefined } }),
}));

const project: ProjectRow = {
  id: "p",
  label: "Repo",
  path: "C:\\repo",
  roots: [".specs"],
  specifications: [],
  warnings: [],
  catalog_generation: 3,
  trust: "Trusted",
  design_system: null,
};

const head = "a".repeat(40);
const remote = "refs/remotes/origin/feature/x";

const snapshot: RepositorySnapshot = {
  root: "C:\\repo",
  common_directory: "C:\\repo\\.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: "b".repeat(40),
  has_changes: false,
  upstream: "origin/main",
  ahead: 0,
  behind: 0,
  last_fetch: 1792800000,
  branches: [
    {
      reference: remote,
      name: "origin/feature/x",
      remote: true,
      worktree_path: null,
      upstream: null,
      committed_at: 1792800000,
    },
  ],
  worktrees: [],
};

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

const you: PersonContext = { ...ana, person: "", pin: null, is_self: true, is_host: false, branch: "main" };

const local: LocalCode = {
  checkout: {
    Ready: {
      project_id: "p",
      project_label: "Repo",
      root: "C:\\repo",
      agent_running: false,
    },
  },
  worktrees: [],
  has_remote: true,
  candidates: [],
};

async function settle(): Promise<void> {
  for (let step = 0; step < 12; step += 1) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

function flow(route: MatchRoute) {
  const callbacks = { onCatalogChanged: vi.fn(), onAlternative: vi.fn(), onDone: vi.fn() };
  const view = mount(
    h(MatchVersionFlow, {
      job: { kind: "match", request: { specificationId: "s1", person: ana, route, you, local } },
      ...callbacks,
    }),
  );
  return { view, ...callbacks };
}

function buttonNamed(text: string): HTMLButtonElement {
  const found = [...document.body.querySelectorAll("button")].find((button) => button.textContent === text);
  if (found === undefined) throw new Error(`No button "${text}"`);
  return found;
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(fetchRepositoryBranches).mockResolvedValue(snapshot);
  vi.mocked(repositorySnapshot).mockResolvedValue(snapshot);
  vi.mocked(repositoryCommitSource).mockResolvedValue({
    reference: remote,
    reference_at_commit: true,
    commit_present: true,
  });
  vi.mocked(repositorySwitchCarry).mockResolvedValue({
    outside_changes: false,
    carried: 0,
    conflicting: [],
    outside_conflicting: [],
  });
  vi.mocked(switchRepositoryBranch).mockResolvedValue({ projects: [], standalone_specs: [] });
  vi.mocked(fastForwardRepositoryBranch).mockResolvedValue({ projects: [], standalone_specs: [] });
});

describe("switching to another person's version", () => {
  it("switches without a fetch when their branch is here, and confirms with the way back", async () => {
    vi.mocked(repositorySwitchCarry).mockResolvedValue({
      outside_changes: false,
      carried: 1,
      conflicting: [],
      outside_conflicting: [],
    });
    const { view, onDone, onCatalogChanged } = flow({ kind: "switch" });
    await settle();

    expect(fetchRepositoryBranches).not.toHaveBeenCalled();
    expect(repositorySwitchCarry).toHaveBeenCalledExactlyOnceWith("p", head);
    expect(switchRepositoryBranch).toHaveBeenCalledExactlyOnceWith("op-1", "p", 3, "r1", remote, null);
    expect(onCatalogChanged).toHaveBeenCalled();
    expect(onDone).toHaveBeenCalledExactlyOnceWith({
      specificationId: "s1",
      text: "You're on feature/x, same as Ana. Your specification change came along.",
      back: { kind: "switch", projectId: "p", reference: "refs/heads/main", branch: "main" },
      worktreeProjectId: null,
    });
    view.unmount();
  });

  it("stops before Git when code changes are in the way and offers a new worktree", async () => {
    vi.mocked(repositorySwitchCarry).mockResolvedValue({
      outside_changes: true,
      carried: 0,
      conflicting: [],
      outside_conflicting: [],
    });
    const { view, onDone, onAlternative } = flow({ kind: "switch" });
    await settle();

    expect(switchRepositoryBranch).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("You have uncommitted workspace changes.");
    expect(onDone).not.toHaveBeenCalled();
    click(buttonNamed("Open in new worktree"));
    expect(onAlternative).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("fetches when their commit is not here yet and shows the core's reason when that fails", async () => {
    vi.mocked(repositoryCommitSource).mockResolvedValue({
      reference: null,
      reference_at_commit: false,
      commit_present: false,
    });
    vi.mocked(fetchRepositoryBranches).mockRejectedValue(new Error("Check your network connection."));
    const { view } = flow({ kind: "switch" });
    await settle();

    expect(fetchRepositoryBranches).toHaveBeenCalledExactlyOnceWith("op-1", "p");
    expect(document.body.textContent).toContain("Check your network connection.");
    expect(switchRepositoryBranch).not.toHaveBeenCalled();
    view.unmount();
  });

  it("moves your branch of their branch's name forward to their commit", async () => {
    const { view, onDone } = flow({ kind: "update" });
    await settle();

    expect(fastForwardRepositoryBranch).toHaveBeenCalledExactlyOnceWith("op-1", "p", 3, "r1", head);
    expect(onDone).toHaveBeenCalledWith(
      expect.objectContaining({ text: "You're on feature/x, same as Ana.", back: null }),
    );
    view.unmount();
  });
});

describe("opening another person's version in a new worktree", () => {
  it("creates it on the branch at their commit and makes it the checkout the joined specification reads", async () => {
    vi.mocked(createRepositoryWorktree).mockResolvedValue({
      project_id: "w",
      catalog: {
        projects: [project, { ...project, id: "w", path: "C:\\worktrees\\x" }],
        standalone_specs: [],
      },
    });
    const { view, onDone } = flow({ kind: "worktree" });
    await settle();

    expect(createRepositoryWorktree).toHaveBeenCalledExactlyOnceWith("op-1", {
      projectId: "p",
      expectedGeneration: 3,
      expectedRevision: "r1",
      reference: remote,
      expectedBranchHead: head,
      relativePaths: null,
      newBranch: null,
      detached: false,
    });
    expect(linkReplicaCheckout).toHaveBeenCalledExactlyOnceWith("s1", "C:\\worktrees\\x");
    expect(onDone).toHaveBeenCalledExactlyOnceWith({
      specificationId: "s1",
      text: "You're on feature/x in a worktree, same as Ana.",
      back: { kind: "relink", root: "C:\\repo" },
      worktreeProjectId: "w",
    });
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount, query } from "../../components/mountForTest";
import type { PersonContext, ProjectRow, RepositorySnapshot } from "../../generated/bindings";
import {
  fetchRepositoryBranches,
  repositoryCommitSource,
  repositorySnapshot,
  switchRepositoryBranch,
} from "../../ipc/repositories";
import { PersonCheckoutFlow, type PersonCheckoutRequest } from "./PersonCheckoutFlow";

vi.mock("../../ipc/repositories", () => ({
  fetchRepositoryBranches: vi.fn(),
  repositoryCommitSource: vi.fn(),
  repositorySnapshot: vi.fn(),
  switchRepositoryBranch: vi.fn(),
}));
vi.mock("../../ipc/catalog", () => ({ openedProject: vi.fn(() => Promise.resolve(project)) }));
vi.mock("../../ipc/host", () => ({
  describeFailure: (error: unknown) => (error instanceof Error ? error.message : String(error)),
  failureCode: () => null,
}));
vi.mock("../../ipc/projects", () => ({ cancelOperation: vi.fn(), newOperationId: () => "op-1" }));
vi.mock("../../app/workbenchData", () => ({
  useWorkbenchData: () => ({ cache: { observeNotices: () => () => undefined } }),
}));
// The sheet itself is the Git dialog's; here only what it is opened with matters.
vi.mock("../repositories/WorktreeCheckoutDialog", () => ({
  WorktreeCheckoutDialog: (props: {
    initialReference?: string;
    initialDetached?: boolean;
    commit?: string;
  }) =>
    h("div", {
      className: "sheet",
      "data-reference": props.initialReference,
      "data-detached": String(props.initialDetached),
      "data-commit": props.commit,
    }),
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
  branches: [{ reference: remote, name: "origin/feature/x", remote: true, worktree_path: null }],
  worktrees: [],
};

const ana: PersonContext = {
  person: "Ana",
  pin: "p1",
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
};

function request(action: "open" | "switch", hasRemote = true, person = ana): PersonCheckoutRequest {
  return { action, person, checkout: { projectId: "p", hasRemote, switchBlocker: null } };
}

async function settle(): Promise<void> {
  for (let step = 0; step < 6; step += 1) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}

function flow(action: "open" | "switch", hasRemote = true, person = ana) {
  const callbacks = { onOpened: vi.fn(), onSwitched: vi.fn(), onClose: vi.fn() };
  const view = mount(h(PersonCheckoutFlow, { request: request(action, hasRemote, person), ...callbacks }));
  return { view, ...callbacks };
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
});

describe("opening another person's branch", () => {
  it("fetches first, then opens the worktree sheet on the ref at their commit", async () => {
    const { view } = flow("open");
    await settle();

    expect(fetchRepositoryBranches).toHaveBeenCalledExactlyOnceWith("op-1", "p");
    expect(repositoryCommitSource).toHaveBeenCalledExactlyOnceWith("p", "feature/x", head);
    const sheet = query(document.body, ".sheet");
    expect(sheet.dataset["reference"]).toBe(remote);
    expect(sheet.dataset["detached"]).toBe("false");
    expect(switchRepositoryBranch).not.toHaveBeenCalled();
    view.unmount();
  });

  it("reads without a fetch when the repository has no remote", async () => {
    const { view } = flow("open", false);
    await settle();

    expect(fetchRepositoryBranches).not.toHaveBeenCalled();
    expect(repositorySnapshot).toHaveBeenCalledExactlyOnceWith("p");
    expect(document.body.querySelector(".sheet")).not.toBeNull();
    view.unmount();
  });

  it("stops with a clear message before any sheet when their branch is on no remote", async () => {
    vi.mocked(repositoryCommitSource).mockResolvedValue({
      reference: null,
      reference_at_commit: false,
      commit_present: false,
    });
    const { view, onClose } = flow("open");
    await settle();

    expect(document.body.querySelector(".sheet")).toBeNull();
    expect(document.body.textContent).toContain("Their branch isn't on the remote. Ask them to push it.");
    expect(onClose).not.toHaveBeenCalled();
    view.unmount();
  });

  it("opens their detached commit in the sheet without a fetch", async () => {
    vi.mocked(repositoryCommitSource).mockResolvedValue({
      reference: null,
      reference_at_commit: false,
      commit_present: true,
    });
    const { view } = flow("open", true, { ...ana, branch: null, remote_branch: "Unknown" });
    await settle();

    expect(fetchRepositoryBranches).not.toHaveBeenCalled();
    expect(repositoryCommitSource).toHaveBeenCalledExactlyOnceWith("p", null, head);
    expect(query(document.body, ".sheet").dataset["commit"]).toBe(head);
    view.unmount();
  });

  it("shows the core's reason when the fetch fails", async () => {
    vi.mocked(fetchRepositoryBranches).mockRejectedValue(new Error("Check your network connection."));
    const { view } = flow("open");
    await settle();

    expect(document.body.textContent).toContain("Check your network connection.");
    expect(repositoryCommitSource).not.toHaveBeenCalled();
    view.unmount();
  });
});

describe("switching to another person's branch", () => {
  it("switches against the fetched revision and the displayed generation, then closes", async () => {
    vi.mocked(switchRepositoryBranch).mockResolvedValue({ projects: [], standalone_specs: [] });
    const { view, onSwitched, onClose } = flow("switch");
    await settle();

    expect(switchRepositoryBranch).toHaveBeenCalledExactlyOnceWith("op-1", "p", 3, "r1", remote, null);
    expect(onSwitched).toHaveBeenCalledOnce();
    expect(onClose).toHaveBeenCalledOnce();
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { act, createElement as h, createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WorkbenchDataProvider } from "../../app/workbenchData";
import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import type { ProjectRow, RepositorySnapshot } from "../../generated/bindings";
import * as repositories from "../../ipc/repositories";
import { RepositoryPanel, type RepositoryPanelHandle } from "./RepositoryPanel";
import type { RepositoryEntry } from "./repositoryModel";

vi.mock("../../ipc/repositories", () => ({
  repositoryBranchPreview: vi.fn(),
  repositorySwitchCarry: vi.fn(),
  repositoryRecentBranches: vi.fn(),
  switchRepositoryBranch: vi.fn(),
  fetchRepositoryBranches: vi.fn(),
  openRepositoryWorktree: vi.fn(),
  previewRepositoryWorktreeDeletion: vi.fn(),
  deleteRepositoryWorktree: vi.fn(),
}));
vi.mock("../../ipc/projects", () => ({ newOperationId: () => "operation", cancelOperation: vi.fn() }));
const project: ProjectRow = {
  id: "p",
  label: "Project",
  path: "/repo",
  roots: [".specs"],
  specifications: [],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
};
const branch = (name: string, held: string | null = null) => ({
  name,
  reference: `refs/heads/${name}`,
  remote: false,
  worktree_path: held,
  upstream: null,
  committed_at: 1,
});
const snapshot: RepositorySnapshot = {
  root: "/repo",
  common_directory: "/repo/.git",
  project_relative_path: "",
  revision: "r1",
  branch: "main",
  head: "abc",
  has_changes: false,
  upstream: "origin/main",
  ahead: 2,
  behind: 0,
  last_fetch: null,
  worktrees: [
    { path: "/repo", branch: "main", head: "abc", bare: false, locked: false, prunable: false },
    { path: "/work/review", branch: "review", head: "def", bare: false, locked: false, prunable: false },
  ],
  branches: [
    { ...branch("main", "/repo"), upstream: "origin/main" },
    branch("topic"),
    branch("review", "/work/review"),
  ],
};
let view: Mounted;
const callbacks = () => ({
  onRefresh: vi.fn(),
  onCatalogChanged: vi.fn(),
  onWorktreeOpened: vi.fn(),
  onWorktreeDeleted: vi.fn(),
  onClose: vi.fn(),
});
const settle = async () => {
  await act(async () => {
    await Promise.resolve();
  });
};
/** Lets a chain of awaited Git reads and commands run to its end. */
const settleChain = async () => {
  for (let step = 0; step < 12; step += 1) await settle();
};
function open(entry: RepositoryEntry = { snapshot, loading: false, failure: null }) {
  const handlers = callbacks();
  const handle = createRef<RepositoryPanelHandle>();
  const anchor = document.createElement("button");
  document.body.append(anchor);
  view = mount(
    h(
      WorkbenchDataProvider,
      null,
      h(RepositoryPanel, {
        ref: handle,
        project,
        entry,
        focusReturn: { current: anchor },
        visible: true,
        ...handlers,
      }),
    ),
  );
  return { ...handlers, handle, anchor };
}
const row = (id: string) => query(document.body, `[data-row-id="${id}"]`);
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(repositories.repositoryBranchPreview).mockResolvedValue({
    reference: "refs/heads/topic",
    head: "topic-head",
    relative_paths: [".specs/one"],
  });
  vi.mocked(repositories.repositorySwitchCarry).mockResolvedValue({
    outside_changes: false,
    conflicting: [],
    carried: 0,
  });
  vi.mocked(repositories.repositoryRecentBranches).mockResolvedValue([]);
});
afterEach(() => {
  view.unmount();
  document.body.replaceChildren();
});

describe("Git panel", () => {
  it("shows a neutral status and no Git actions for a project outside a repository", () => {
    open({ snapshot: null, loading: false, failure: null });
    expect(query(document.body, '[role="status"]').textContent).toBe(
      "This project is outside a Git repository.",
    );
    expect(document.querySelector(".repository-failure, .repository-actions")).toBeNull();
    expect(repositories.repositoryRecentBranches).not.toHaveBeenCalled();
  });
  it("shows a failed inspection even after a previous read found no repository", () => {
    open({ snapshot: null, loading: false, failure: "Cannot read Git metadata" });
    expect(query(document.body, ".repository-failure").textContent).toContain("Cannot read Git metadata");
    expect(document.body.textContent).not.toContain("This project is outside a Git repository.");
  });
  it("opens on its search field with a passive read and lists a held branch once, as its worktree", async () => {
    const handlers = open();
    await settle();
    expect(handlers.onRefresh).toHaveBeenCalledOnce();
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Find branch");
    expect(document.body.textContent).toContain("origin/main");
    expect(document.body.querySelector('[data-row-id="refs/heads/topic"]')).not.toBeNull();
    expect(document.body.querySelector('[data-row-id="refs/heads/review"]')).toBeNull();
    expect(document.body.querySelector('[data-row-id="worktree:/work/review"]')).not.toBeNull();
    expect(document.body.querySelector('[data-row-id="refs/heads/main"]')).toBeNull();
    expect(repositories.fetchRepositoryBranches).not.toHaveBeenCalled();
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
    expect(handlers.onClose).not.toHaveBeenCalled();
  });
  it("checks a branch out when its row is clicked, then closes", async () => {
    vi.mocked(repositories.switchRepositoryBranch).mockResolvedValue({ projects: [], standalone_specs: [] });
    const handlers = open();
    await settle();
    click(row("refs/heads/topic"));
    await settleChain();
    expect(repositories.switchRepositoryBranch).toHaveBeenCalledWith(
      "operation",
      "p",
      1,
      "r1",
      "refs/heads/topic",
      null,
    );
    expect(handlers.onClose).toHaveBeenCalledOnce();
  });
  it("opens the worktree of a worktree row when it is clicked", async () => {
    vi.mocked(repositories.openRepositoryWorktree).mockResolvedValue({
      project_id: "q",
    } as Awaited<ReturnType<typeof repositories.openRepositoryWorktree>>);
    const handlers = open();
    await settle();
    click(row("worktree:/work/review"));
    await settleChain();
    expect(repositories.openRepositoryWorktree).toHaveBeenCalledWith("operation", "p", "/work/review");
    expect(handlers.onWorktreeOpened).toHaveBeenCalledOnce();
  });
  it("blocks a checkout before mutation and offers a separate worktree", async () => {
    vi.mocked(repositories.repositorySwitchCarry).mockResolvedValue({
      outside_changes: false,
      conflicting: [".specs/one/design.md"],
      carried: 0,
    });
    open();
    await settle();
    click(row("refs/heads/topic"));
    await settle();
    expect(document.body.textContent).toContain("Changes in the way");
    expect(document.body.textContent).toContain(".specs/one/design.md");
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
    expect(
      [...document.body.querySelectorAll("button")].some(
        (button) => button.textContent === "Check out in new worktree…",
      ),
    ).toBe(true);
  });
  it("routes a footer close request through checkout cancellation and keeps the popover", async () => {
    let release: (value: {
      outside_changes: boolean;
      conflicting: string[];
      carried: number;
    }) => void = () => {};
    vi.mocked(repositories.repositorySwitchCarry).mockImplementation(
      () =>
        new Promise((resolve) => {
          release = resolve;
        }),
    );
    const handlers = open();
    await settle();
    click(row("refs/heads/topic"));
    await settle();
    act(() => {
      handlers.handle.current?.requestClose();
    });
    expect(handlers.onClose).not.toHaveBeenCalled();
    expect(document.body.querySelector(".repository-panel")).not.toBeNull();
    await act(async () => {
      release({ outside_changes: false, conflicting: [], carried: 0 });
      await Promise.resolve();
    });
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
  });
  it("invalidates pending checkout reads when the owner removes the popover", async () => {
    let release: (value: { reference: string; head: string; relative_paths: string[] }) => void = () => {};
    vi.mocked(repositories.repositoryBranchPreview).mockImplementation(
      () =>
        new Promise((resolve) => {
          release = resolve;
        }),
    );
    open();
    await settle();
    click(row("refs/heads/topic"));
    view.rerender(h("div"));
    await act(async () => {
      release({ reference: "refs/heads/topic", head: "topic-head", relative_paths: [] });
      await Promise.resolve();
    });
    expect(repositories.repositorySwitchCarry).not.toHaveBeenCalled();
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
  });
  it("keeps the popover when the worktree sheet takes focus", async () => {
    const handlers = open();
    await settle();
    pressKey(query(document.body, '[role="listbox"]'), " ");
    await settle();
    const action = [...document.body.querySelectorAll(".ps-menu-item")].find(
      (item) => item.querySelector(".ps-menu-label")?.textContent === "Check out in new worktree…",
    );
    if (!(action instanceof HTMLElement)) throw new Error("Missing worktree action");
    click(action);
    await settle();
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(document.body.querySelector(".worktree-checkout-dialog")).not.toBeNull();
    expect(handlers.onClose).not.toHaveBeenCalled();
  });
});

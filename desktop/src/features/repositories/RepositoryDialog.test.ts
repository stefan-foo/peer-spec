// @vitest-environment happy-dom
import { act, createElement as h, createRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { WorkbenchDataProvider } from "../../app/workbenchData";
import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import type { ProjectRow, RepositorySnapshot } from "../../generated/bindings";
import * as repositories from "../../ipc/repositories";
import { RepositoryDialog, type RepositoryDialogHandle } from "./RepositoryDialog";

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
  worktrees: [],
  branches: [
    {
      name: "main",
      reference: "refs/heads/main",
      remote: false,
      worktree_path: "/repo",
      upstream: "origin/main",
      committed_at: 1,
    },
    {
      name: "topic",
      reference: "refs/heads/topic",
      remote: false,
      worktree_path: null,
      upstream: null,
      committed_at: 1,
    },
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
function open(compact = false) {
  const handlers = callbacks();
  const handle = createRef<RepositoryDialogHandle>();
  const anchor = document.createElement("button");
  document.body.append(anchor);
  view = mount(
    h(
      WorkbenchDataProvider,
      null,
      h(RepositoryDialog, {
        ref: handle,
        project,
        entry: { snapshot, loading: false, failure: null },
        ...handlers,
        ...(compact ? { anchor: { current: anchor } } : {}),
      }),
    ),
  );
  return { ...handlers, handle, anchor };
}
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

describe("Git navigation surfaces", () => {
  it("opens the footer on passive reads and expands to the full browser without a Git write", async () => {
    const handlers = open(true);
    await settle();
    expect(view.container.querySelector(".repository-popover")).not.toBeNull();
    expect(view.container.textContent).toContain("2 ahead");
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Find branch");
    const expand = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "All branches and worktrees…",
    );
    if (expand === undefined) throw new Error("Missing Git expansion action");
    click(expand);
    await settle();
    expect(view.container.querySelector(".repository-dialog")).not.toBeNull();
    expect(repositories.fetchRepositoryBranches).not.toHaveBeenCalled();
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
    expect(handlers.onClose).not.toHaveBeenCalled();
  });
  it("blocks a checkout before mutation and offers a separate worktree", async () => {
    vi.mocked(repositories.repositorySwitchCarry).mockResolvedValue({
      outside_changes: false,
      conflicting: [".specs/one/design.md"],
      carried: 0,
    });
    open();
    await settle();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    click(query(view.container, ".ps-menu-item"));
    await settle();
    expect(view.container.textContent).toContain("Changes in the way");
    expect(view.container.textContent).toContain(".specs/one/design.md");
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
    expect(
      [...view.container.querySelectorAll("button")].some(
        (button) => button.textContent === "Check out in new worktree…",
      ),
    ).toBe(true);
  });
  it("does not start checkout when Cancel stops its pending preflight", async () => {
    let finish: (value: { reference: string; head: string; relative_paths: string[] }) => void = () => {};
    vi.mocked(repositories.repositoryBranchPreview).mockImplementation(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    open();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    click(query(view.container, ".ps-menu-item"));
    await settle();
    const cancel = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "Cancel",
    );
    if (cancel === undefined) throw new Error("Missing checkout-preflight Cancel action");
    click(cancel);
    await act(async () => {
      finish({ reference: "refs/heads/topic", head: "topic-head", relative_paths: [] });
      await Promise.resolve();
    });
    expect(repositories.repositorySwitchCarry).not.toHaveBeenCalled();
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
    open(true);
    await settle();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    click(query(view.container, ".ps-menu-item"));
    await settle();
    view.rerender(h("div"));
    await act(async () => {
      release({ reference: "refs/heads/topic", head: "topic-head", relative_paths: [] });
      await Promise.resolve();
    });
    expect(repositories.repositorySwitchCarry).not.toHaveBeenCalled();
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
  });
  it("routes a footer close request through checkout cancellation and keeps its owner mounted", async () => {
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
    const handlers = open(true);
    await settle();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    click(query(view.container, ".ps-menu-item"));
    await settle();
    act(() => {
      handlers.handle.current?.requestClose();
    });
    expect(handlers.onClose).not.toHaveBeenCalled();
    expect(view.container.querySelector(".repository-popover")).not.toBeNull();
    await act(async () => {
      release({ outside_changes: false, conflicting: [], carried: 0 });
      await Promise.resolve();
    });
    expect(repositories.switchRepositoryBranch).not.toHaveBeenCalled();
  });
  it("returns focus to the footer after expanding and closing the full browser", async () => {
    const handlers = open(true);
    await settle();
    const expand = [...view.container.querySelectorAll("button")].find(
      (button) => button.textContent === "All branches and worktrees…",
    );
    if (expand === undefined) throw new Error("Missing expansion action");
    click(expand);
    await settle();
    click(query(view.container, 'button[aria-label="Close Git"]'));
    expect(handlers.onClose).toHaveBeenCalledOnce();
    view.rerender(h("div"));
    await settle();
    expect(document.activeElement).toBe(handlers.anchor);
  });
  it("keeps the parent popover when the worktree sheet takes focus", async () => {
    const handlers = open(true);
    await settle();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    const action = [...view.container.querySelectorAll(".ps-menu-item")].find(
      (item) => item.querySelector(".ps-menu-label")?.textContent === "Check out in new worktree…",
    );
    if (!(action instanceof HTMLElement)) throw new Error("Missing worktree action");
    click(action);
    await settle();
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(view.container.querySelector(".worktree-checkout-dialog")).not.toBeNull();
    expect(handlers.onClose).not.toHaveBeenCalled();
  });
  it("uses Enter for checkout and preserves the revision contract", async () => {
    vi.mocked(repositories.switchRepositoryBranch).mockResolvedValue({
      projects: [],
      standalone_specs: [],
    });
    open();
    await settle();
    click(query(view.container, '[data-reference="refs/heads/topic"]'));
    await settle();
    pressKey(query(view.container, '[role="menu"]'), "Escape");
    pressKey(query(view.container, '[role="listbox"]'), "Enter");
    await settle();
    expect(repositories.switchRepositoryBranch).toHaveBeenCalledWith(
      "operation",
      "p",
      1,
      "r1",
      "refs/heads/topic",
      null,
    );
  });
});

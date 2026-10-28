// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";
import { click, mount, query } from "../../components/mountForTest";
import type { RepositorySnapshot, RepositoryWorktree } from "../../generated/bindings";
import { WorktreesTab } from "./WorktreesTab";

const tree = (path: string, locked = false): RepositoryWorktree => ({
  path,
  locked,
  branch: path,
  head: "abc",
  bare: false,
  prunable: false,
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
  branches: [],
  worktrees: [tree("/repo"), tree("/locked", true), tree("/free")],
};

describe("worktree row actions", () => {
  it("retains deletion safeguards on the current and locked rows while allowing a free row to request a core preview", () => {
    const onDelete = vi.fn();
    const view = mount(
      h(WorktreesTab, {
        snapshot,
        query: "",
        selected: "/repo",
        onSelect: vi.fn(),
        onOpen: vi.fn(),
        onDelete,
        disabled: false,
      }),
    );
    try {
      for (const path of ["/repo", "/locked"]) {
        click(query(view.container, `[data-worktree="${path}"]`));
        const remove = [...view.container.querySelectorAll<HTMLButtonElement>(".ps-menu-item")].find(
          (button) => button.textContent === "Delete worktree…",
        );
        expect(remove?.disabled).toBe(true);
      }
      click(query(view.container, '[data-worktree="/free"]'));
      const remove = [...view.container.querySelectorAll<HTMLButtonElement>(".ps-menu-item")].find(
        (button) => button.textContent === "Delete worktree…",
      );
      expect(remove?.disabled).toBe(false);
      if (remove === undefined) throw new Error("Missing delete action");
      click(remove);
      expect(onDelete).toHaveBeenCalledExactlyOnceWith("/free");
    } finally {
      view.unmount();
    }
  });
});

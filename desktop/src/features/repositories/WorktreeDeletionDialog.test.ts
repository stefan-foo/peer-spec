// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, query } from "../../components/mountForTest";
import type { RepositorySnapshot } from "../../generated/bindings";
import { WorktreeDeletionDialog } from "./WorktreeDeletionDialog";

const target: RepositorySnapshot = {
  root: "C:/repo-topic",
  common_directory: "C:/repo/.git",
  project_relative_path: "",
  revision: "r2",
  branch: "topic",
  head: "0123456789abcdef",
  has_changes: false,
  upstream: null,
  ahead: 0,
  behind: 0,
  last_fetch: null,
  branches: [],
  worktrees: [],
};

describe("WorktreeDeletionDialog", () => {
  it("cancels on a press outside the sheet, but not on a selection dragged out of it", () => {
    const onCancel = vi.fn();
    const view = mount(h(WorktreeDeletionDialog, { target, onConfirm: vi.fn(), onCancel }));
    const dialog = query(view.container, "dialog");
    const press = (element: Element, type: string, x: number) => {
      act(() => {
        element.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: x, clientY: x }));
      });
    };
    // A selection started in the text and released over the backdrop.
    press(query(view.container, ".repository-deletion-lead"), "pointerdown", 0);
    press(dialog, "click", 900);
    expect(onCancel).not.toHaveBeenCalled();
    press(dialog, "pointerdown", 900);
    press(dialog, "click", 900);
    expect(onCancel).toHaveBeenCalledOnce();
    view.unmount();
  });
});

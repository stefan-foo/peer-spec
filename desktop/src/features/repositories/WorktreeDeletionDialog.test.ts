// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { RepositorySnapshot } from "../../generated/bindings";
import { OperationControls } from "./OperationControls";
import type { RepositoryOperation } from "./useRepositoryOperation";
import { WorktreeDeletionDialog } from "./WorktreeDeletionDialog";

const target: RepositorySnapshot = {
  root: "C:/repo-topic",
  common_directory: "C:/repo/.git",
  project_relative_path: "",
  revision: "r2",
  branch: "topic",
  head: "0123456789abcdef",
  has_changes: false,
  branches: [],
  worktrees: [],
};

describe("WorktreeDeletionDialog", () => {
  it("names the folder and what is kept, and starts on Cancel", () => {
    const view = mount(h(WorktreeDeletionDialog, { target, onConfirm: vi.fn(), onCancel: vi.fn() }));
    const text = view.container.textContent;
    expect(text).toContain("C:/repo-topic");
    expect(text).toContain("Its Git branch and Peer Spec discussion history will be kept.");
    expect(document.activeElement?.textContent).toBe("Cancel");
    view.unmount();
  });

  it("deletes only when Delete worktree is chosen", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const view = mount(h(WorktreeDeletionDialog, { target, onConfirm, onCancel }));
    click(query(view.container, ".dialog-actions button:first-child"));
    expect(onCancel).toHaveBeenCalledOnce();
    expect(onConfirm).not.toHaveBeenCalled();
    click(query(view.container, ".dialog-actions button:last-child"));
    expect(onConfirm).toHaveBeenCalledOnce();
    view.unmount();
  });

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

describe("OperationControls", () => {
  const operation = (running: RepositoryOperation["running"], cancel = vi.fn()): RepositoryOperation => ({
    running,
    cancelFailure: null,
    run: vi.fn(),
    cancel,
  });

  it("announces Git's phase, shows the percentage on the bar and offers Cancel to stop the command", () => {
    const cancel = vi.fn();
    const view = mount(
      h(OperationControls, {
        operation: operation(
          {
            label: "Fetching branches…",
            progress: { phase: "Receiving objects", completed: 45, total: 100 },
            cancelling: false,
          },
          cancel,
        ),
      }),
    );
    // The live region carries the phase only, so each percent is not announced.
    expect(query(view.container, "[role=status]").textContent).toBe("Receiving objects");
    expect(query(view.container, ".repository-operation-text").textContent).toBe("Receiving objects 45%");
    expect(query(view.container, "progress").getAttribute("value")).toBe("45");
    expect(query(view.container, "progress").getAttribute("max")).toBe("100");
    click(query(view.container, "button"));
    expect(cancel).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("is empty, with no Cancel button, while nothing runs", () => {
    const view = mount(h(OperationControls, { operation: operation(null) }));
    expect(query(view.container, "[role=status]").textContent).toBe("");
    expect(view.container.querySelector("button")).toBeNull();
    view.unmount();
  });
});

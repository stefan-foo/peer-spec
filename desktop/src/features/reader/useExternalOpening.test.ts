// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { SpecificationRow } from "../../generated/bindings";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import { useExternalOpening } from "./useExternalOpening";

const open = vi.hoisted(() => vi.fn().mockResolvedValue({ RevealOnly: { path: "checked" } }));
vi.mock("../../ipc/references", () => ({ openDocumentExternally: open }));
const specification: SpecificationRow = {
  id: "s1",
  project_id: null,
  title: "Spec",
  path: "C:/spec",
  relative_path: "spec",
  available: true,
  modified_at: null,
  last_activity_at: null,
};

/** Three buttons that run the hook's three actions. */
function Actions({ selected }: { selected: SelectedEntry | null }) {
  const opening = useExternalOpening(selected);
  return h(
    "div",
    null,
    h("button", {
      "aria-label": "Open",
      disabled: !opening.canOpen,
      onClick: () => {
        opening.open(false);
      },
    }),
    h("button", {
      "aria-label": "Native app",
      disabled: !opening.canOpen,
      onClick: opening.openInNativeApp,
    }),
    h("button", {
      "aria-label": "Reveal",
      disabled: !opening.canOpen,
      onClick: () => {
        opening.open(true);
      },
    }),
    opening.failureDialog,
  );
}

describe("shown document external actions", () => {
  it("sends only the inventory locator and explicit action, including script files", async () => {
    open.mockClear();
    const view = mount(
      h(Actions, {
        selected: {
          kind: "specification",
          specification,
          project: null,
          documents: [],
          document: {
            relative_path: "build.py",
            title: "build.py",
            kind: "SourceText",
            size: 10,
            viewer: null,
          },
        },
      }),
    );
    click(query(view.container, '[aria-label="Open"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenLastCalledWith("s1", "build.py", "preferred_editor");
    click(query(view.container, '[aria-label="Native app"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenLastCalledWith("s1", "build.py", "system_default");
    click(query(view.container, '[aria-label="Reveal"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenLastCalledWith("s1", "build.py", "reveal");
    view.unmount();
  });

  it("cannot open without a shown document", () => {
    const view = mount(h(Actions, { selected: null }));
    expect(query(view.container, '[aria-label="Open"]').hasAttribute("disabled")).toBe(true);
    view.unmount();
  });
});

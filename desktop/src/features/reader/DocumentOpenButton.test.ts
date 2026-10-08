// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { SpecificationRow } from "../../generated/bindings";
import { DocumentOpenButton, revealDocumentLabel } from "./DocumentOpenButton";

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
  cloud_synced: null,
};

describe("shown document external actions", () => {
  it("uses OS file manager names", () => {
    expect(revealDocumentLabel("windows")).toBe("Reveal in Explorer");
    expect(revealDocumentLabel("macos")).toBe("Reveal in Finder");
    expect(revealDocumentLabel("linux")).toBe("Reveal in file manager");
  });

  it("sends only the inventory locator and explicit action, including script files", async () => {
    open.mockClear();
    const view = mount(
      h(DocumentOpenButton, {
        selected: {
          kind: "specification",
          specification,
          project: null,
          document: { relative_path: "build.py", title: "build.py", kind: "SourceText", size: 10 },
        },
      }),
    );
    click(query(view.container, '[aria-label="Open in editor"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenLastCalledWith("s1", "build.py", false);
    click(query(view.container, '[aria-label="Document opening actions"]'));
    click(query(document.body, '[role="menuitem"]'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenLastCalledWith("s1", "build.py", true);
    view.unmount();
  });

  it("disables opening without a shown document", () => {
    const view = mount(h(DocumentOpenButton, { selected: null }));
    expect(query(view.container, '[aria-label="Open in editor"]').hasAttribute("disabled")).toBe(true);
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { DocumentEntry, SpecificationRow } from "../../generated/bindings";
import { UnsupportedFileView } from "./UnsupportedFileView";

const open = vi.hoisted(() => vi.fn().mockResolvedValue({ OpenInEditor: { path: "checked", line: 1 } }));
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
const report: DocumentEntry = {
  relative_path: "files/report.pdf",
  title: "report.pdf",
  kind: "Unsupported",
  size: 9,
  viewer: null,
};

describe("a file without a preview", () => {
  it("names the file and opens it only on an explicit action, by its system association", async () => {
    open.mockClear();
    const view = mount(h(UnsupportedFileView, { specification, document: report }));
    expect(view.container.textContent).toContain("report.pdf");
    expect(view.container.textContent).toContain("Peer Spec can’t preview this file.");
    expect(open).not.toHaveBeenCalled();
    const buttons = Array.from(view.container.querySelectorAll("button"));
    expect(buttons[0]?.textContent).toBe("Open in native app");
    click(query(view.container, "button"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(open).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenLastCalledWith("s1", "files/report.pdf", "system_default");
    view.unmount();
  });

  it("offers no action while the specification folder is unavailable", () => {
    const view = mount(
      h(UnsupportedFileView, { specification: { ...specification, available: false }, document: report }),
    );
    for (const button of Array.from(view.container.querySelectorAll("button"))) {
      expect(button.hasAttribute("disabled")).toBe(true);
    }
    view.unmount();
  });
});

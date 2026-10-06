// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { DiagnosticsExport } from "../../generated/bindings";
import { DiagnosticsExportRow } from "./DiagnosticsExportRow";

const bundle: DiagnosticsExport = {
  path: "C:\\data\\diagnostics\\peer-spec-diagnostics-20261006T100803Z.json",
  file_name: "peer-spec-diagnostics-20261006T100803Z.json",
  size_bytes: 2048,
  generated_at: "2026-10-06T10:08:03Z",
};

function button(container: HTMLElement, label: string): HTMLElement {
  const found = [...container.querySelectorAll("button")].find((item) => item.textContent === label);
  return found ?? query(container, `button[data-missing='${label}']`);
}

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

describe("the diagnostics export row", () => {
  it("is busy while exporting, then names the file and shows it in the folder", async () => {
    let finish: (value: DiagnosticsExport) => void = () => undefined;
    const exportBundle = vi.fn(
      () =>
        new Promise<DiagnosticsExport>((resolve) => {
          finish = resolve;
        }),
    );
    const reveal = vi.fn<(path: string) => Promise<void>>().mockResolvedValue(undefined);
    const view = mount(h(DiagnosticsExportRow, { exportBundle, reveal }));

    const start = button(view.container, "Export diagnostics…");
    click(start);
    expect(start.getAttribute("aria-disabled")).toBe("true");
    click(start);
    expect(exportBundle).toHaveBeenCalledTimes(1);
    expect(query(view.container, "[role=status]").textContent).toBe("Exporting diagnostics…");

    finish(bundle);
    await settle();
    expect(start.getAttribute("aria-disabled")).toBe("false");
    expect(view.container.textContent).toContain(bundle.path);
    expect(query(view.container, "[role=status]").textContent).toBe("Diagnostics exported.");

    click(button(view.container, "Show in folder"));
    await settle();
    expect(reveal).toHaveBeenCalledExactlyOnceWith(bundle.path);
    view.unmount();
  });

  it("keeps the failure text and runs the export again on Retry", async () => {
    const exportBundle = vi
      .fn<() => Promise<DiagnosticsExport>>()
      .mockRejectedValueOnce(new Error("The disk is full."))
      .mockResolvedValueOnce(bundle);
    const view = mount(h(DiagnosticsExportRow, { exportBundle, reveal: vi.fn() }));

    click(button(view.container, "Export diagnostics…"));
    await settle();
    expect(view.container.textContent).toContain("The disk is full.");
    expect(view.container.textContent).not.toContain("Show in folder");

    click(button(view.container, "Retry"));
    // Retry leaves with the failure notice; focus is on the export button, not lost.
    expect(document.activeElement).toBe(button(view.container, "Export diagnostics…"));
    await settle();
    expect(exportBundle).toHaveBeenCalledTimes(2);
    expect(view.container.textContent).toContain(bundle.path);
    expect(view.container.textContent).not.toContain("The disk is full.");
    view.unmount();
  });
});

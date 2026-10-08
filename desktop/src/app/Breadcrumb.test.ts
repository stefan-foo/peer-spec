// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount } from "../components/mountForTest";
import type { ProjectRow, SpecificationRow } from "../generated/bindings";
import { Breadcrumb } from "./Breadcrumb";

const specification: SpecificationRow = {
  id: "s1",
  project_id: "p1",
  title: "SPEC-008-tauri-desktop",
  path: "C:/repo/.specs/SPEC-008-tauri-desktop",
  relative_path: ".specs/SPEC-008-tauri-desktop",
  available: true,
  modified_at: null,
  last_activity_at: null,
  cloud_synced: null,
};

const project: ProjectRow = {
  id: "p1",
  label: "peer-spec",
  path: "C:/repo",
  roots: [".specs"],
  specifications: [specification],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  cloud_synced: null,
};

describe("Breadcrumb", () => {
  it("adds the shown document as the current segment and navigates to its parent specification", () => {
    const onSelect = vi.fn();
    const view = mount(
      h(Breadcrumb, {
        selected: {
          kind: "specification",
          specification,
          project,
          document: { relative_path: "adrs/opening.md", title: "Opening", kind: "Markdown", size: 100 },
        },
        onSelect,
      }),
    );
    const segments = [...view.container.querySelectorAll<HTMLButtonElement>(".breadcrumb-segment")];
    expect(segments.map((segment) => segment.textContent)).toEqual([
      "peer-spec",
      "SPEC-008-tauri-desktop",
      "Opening",
    ]);
    expect(segments[2]?.getAttribute("aria-current")).toBe("location");
    expect(segments[2]?.title).toBe("adrs/opening.md");
    const parent = segments[1];
    if (parent === undefined) throw new Error("Missing specification segment");
    click(parent);
    expect(onSelect).toHaveBeenCalledWith({ kind: "specification", id: "s1" });
    view.unmount();
  });
  it("shows nothing without a selection", () => {
    const view = mount(h(Breadcrumb, { selected: null, onSelect: vi.fn() }));
    expect(view.container.querySelector("nav")).toBeNull();
    view.unmount();
  });

  it("shows the project and specification, marks the current one and selects on click", () => {
    const onSelect = vi.fn();
    const view = mount(
      h(Breadcrumb, { selected: { kind: "specification", specification, project }, onSelect }),
    );
    const segments = [...view.container.querySelectorAll<HTMLButtonElement>(".breadcrumb-segment")];
    expect(segments.map((segment) => segment.textContent)).toEqual(["peer-spec", "SPEC-008-tauri-desktop"]);
    expect(segments[1]?.getAttribute("aria-current")).toBe("location");
    expect(segments[0]?.getAttribute("title")).toBe("C:/repo");
    const first = segments[0];
    if (first === undefined) throw new Error("no project segment");
    click(first);
    expect(onSelect).toHaveBeenCalledWith({ kind: "project", id: "p1" });
    view.unmount();
  });

  it("shows only the specification for an opened specification", () => {
    const view = mount(
      h(Breadcrumb, { selected: { kind: "specification", specification, project: null }, onSelect: vi.fn() }),
    );
    expect(view.container.querySelectorAll(".breadcrumb-segment")).toHaveLength(1);
    view.unmount();
  });
});

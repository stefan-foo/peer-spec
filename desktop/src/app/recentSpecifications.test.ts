import { describe, expect, it } from "vitest";

import type {
  CatalogPresentation,
  DocumentReading,
  ProjectRow,
  SpecificationRow,
} from "../generated/bindings";
import { recentInOtherProjects, recentSpecificationCount } from "./recentSpecifications";

function specification(id: string, projectId: string | null, available = true): SpecificationRow {
  return {
    id,
    project_id: projectId,
    title: `title-${id}`,
    path: `/${id}`,
    relative_path: id,
    available,
    modified_at: null,
    last_activity_at: null,
  };
}

function project(id: string, specifications: SpecificationRow[]): ProjectRow {
  return {
    id,
    label: `label-${id}`,
    path: `/${id}`,
    roots: [],
    specifications,
    warnings: [],
    catalog_generation: 1,
    trust: "Trusted",
    design_system: null,
  };
}

const reading = (id: string): DocumentReading => ({
  specification_id: id,
  relative_path: "design.md",
  scroll_position: 0,
});

const presentation = {
  projects: [
    project("a", [specification("a1", "a"), specification("a2", "a")]),
    project("b", [specification("b1", "b"), specification("b2", "b", false)]),
  ],
  standalone_specs: [specification("s1", null)],
} as unknown as CatalogPresentation;

describe("recentInOtherProjects", () => {
  it("lists newest first the available specifications outside the shown project and itself", () => {
    const recent = ["a2", "b2", "s1", "gone", "b1", "a1"].map(reading);
    expect(recentInOtherProjects(recent, presentation, { specificationId: "a1", projectId: "a" })).toEqual([
      { specificationId: "s1", title: "title-s1", projectLabel: null },
      { specificationId: "b1", title: "title-b1", projectLabel: "label-b" },
    ]);
  });

  it("offers a project's specification for a standalone shown specification, but not the shown one", () => {
    const recent = ["s1", "a1"].map(reading);
    expect(recentInOtherProjects(recent, presentation, { specificationId: "s1", projectId: null })).toEqual([
      { specificationId: "a1", title: "title-a1", projectLabel: "label-a" },
    ]);
  });

  it("offers nothing before the catalog is known and stops at the limit", () => {
    expect(recentInOtherProjects([reading("b1")], null, { specificationId: "x", projectId: null })).toEqual(
      [],
    );
    const many = {
      projects: [],
      standalone_specs: Array.from({ length: 9 }, (_, index) => specification(`m${String(index)}`, null)),
    } as unknown as CatalogPresentation;
    const recent = many.standalone_specs.map((entry) => reading(entry.id));
    expect(recentInOtherProjects(recent, many, { specificationId: "x", projectId: null })).toHaveLength(
      recentSpecificationCount,
    );
  });
});

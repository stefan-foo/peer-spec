import { describe, expect, it } from "vitest";

import type { CatalogPresentation, ProjectRow, SpecificationRow } from "../generated/bindings";
import { catalogHoldsOwner } from "./catalog";

const specification = (id: string) => ({ id }) as SpecificationRow;
const project = (id: string, specifications: SpecificationRow[]) => ({ id, specifications }) as ProjectRow;
const catalog = (parts: Partial<CatalogPresentation>) =>
  ({ projects: [], standalone_specs: [], archived: [], ...parts }) as CatalogPresentation;

describe("catalogHoldsOwner", () => {
  it("holds the project of a project discussion only while the project is opened", () => {
    const opened = catalog({ projects: [project("p1", [])] });
    expect(catalogHoldsOwner(opened, { Project: { project_id: "p1" } })).toBe(true);
    expect(catalogHoldsOwner(catalog({}), { Project: { project_id: "p1" } })).toBe(false);
  });

  it("holds a specification wherever the catalog lists it", () => {
    const owner = { Specification: { specification_id: "s1" } };
    expect(catalogHoldsOwner(catalog({ projects: [project("p1", [specification("s1")])] }), owner)).toBe(
      true,
    );
    expect(catalogHoldsOwner(catalog({ standalone_specs: [specification("s1")] }), owner)).toBe(true);
    expect(catalogHoldsOwner(catalog({ archived: [specification("s1")] }), owner)).toBe(true);
    expect(catalogHoldsOwner(catalog({ projects: [project("p1", [])] }), owner)).toBe(false);
  });

  it("does not mistake a project identity for a specification identity", () => {
    const opened = catalog({ projects: [project("same", [])] });
    expect(catalogHoldsOwner(opened, { Specification: { specification_id: "same" } })).toBe(false);
  });
});

// @vitest-environment happy-dom
import { createElement } from "react";
import { afterEach, describe, expect, it } from "vitest";

import { type Mounted, fire, mount, queryOf } from "../../components/mountForTest";
import type { CatalogPresentation, ProjectRow, SpecificationRow } from "../../generated/bindings";
import { chosenSpecification, specificationChoices } from "./homeModel";
import { SpecificationChip } from "./SpecificationChip";

const specification = (id: string, title: string, available = true): SpecificationRow => ({
  id,
  project_id: "p",
  title,
  path: `/repo/.specs/${id}`,
  relative_path: `.specs/${id}`,
  available,
  modified_at: null,
  last_activity_at: null,
  cloud_synced: null,
});

const project = (specifications: SpecificationRow[]): ProjectRow => ({
  id: "p",
  label: "Peer Spec",
  path: "/repo",
  roots: [".specs"],
  specifications,
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  cloud_synced: null,
});

const presentation: CatalogPresentation = {
  catalog_generation: 1,
  projects: [project([specification("a", "Updater"), specification("b", "Gone", false)])],
  standalone_specs: [{ ...specification("c", "Notes"), project_id: null }],
  archived: [],
};

describe("Home's specification choice", () => {
  const choices = specificationChoices(presentation);

  it("lists the open projects' specifications in catalog order, then standalone ones", () => {
    expect(choices).toEqual([
      { id: "a", label: "Updater — Peer Spec", disabled: false },
      { id: "b", label: "Gone — Peer Spec", disabled: true },
      { id: "c", label: "Notes", disabled: false },
    ]);
    expect(specificationChoices(null)).toEqual([]);
  });

  it("defaults to the most recently viewed specification and keeps the person's choice", () => {
    expect(chosenSpecification(choices, null, "c")).toBe("c");
    expect(chosenSpecification(choices, "a", "c")).toBe("a");
    // An unavailable or vanished specification is never chosen; without one the chip asks.
    expect(chosenSpecification(choices, "b", null)).toBeNull();
    expect(chosenSpecification(choices, "gone", "b")).toBeNull();
    expect(chosenSpecification(choices, null, null)).toBeNull();
  });

  let mounted: Mounted | null = null;
  afterEach(() => {
    mounted?.unmount();
    mounted = null;
  });

  it("asks for a specification until one is chosen, and reports the choice", () => {
    const picked: string[] = [];
    mounted = mount(
      createElement(SpecificationChip, {
        choices,
        value: null,
        loading: false,
        onChange: (id: string) => picked.push(id),
      }),
    );
    const select = queryOf(mounted.container, "select", HTMLSelectElement);
    expect(select.getAttribute("aria-label")).toBe("Specification");
    expect(select.selectedOptions[0]?.textContent).toBe("Choose a specification");
    expect([...select.options].find((option) => option.value === "b")?.disabled).toBe(true);
    select.value = "c";
    fire(select, "change");
    expect(picked).toEqual(["c"]);
  });
});

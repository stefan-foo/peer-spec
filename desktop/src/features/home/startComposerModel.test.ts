import { describe, expect, it, vi } from "vitest";

import type { ProjectRow } from "../../generated/bindings";
import { chosenProject, composerProjectAfterSelection, projectMenuActions } from "./startComposerModel";

const project = (id: string, label: string): ProjectRow => ({
  id,
  label,
  path: `C:/work/${label}`,
  roots: [".specs"],
  specifications: [],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
});

const projects = [project("p1", "peer-spec"), project("p2", "catalog-service")];

describe("the start composer's project", () => {
  it("is none until one is chosen, and none again once the chosen project is closed", () => {
    expect(chosenProject(projects, null)).toBeNull();
    expect(chosenProject(projects, "p2")?.label).toBe("catalog-service");
    // A closed project is no longer loaded: Send waits for a choice instead of posting there.
    expect(chosenProject([projects[0] as ProjectRow], "p2")).toBeNull();
  });

  it("follows a project chosen in the sidebar and keeps it for Home, specifications and documents", () => {
    expect(composerProjectAfterSelection(null, { kind: "project", id: "p1" })).toBe("p1");
    expect(composerProjectAfterSelection("p1", { kind: "project", id: "p2" })).toBe("p2");
    expect(composerProjectAfterSelection("p2", null)).toBe("p2");
    expect(composerProjectAfterSelection("p2", { kind: "specification", id: "s1" })).toBe("p2");
    expect(
      composerProjectAfterSelection("p2", { kind: "document", specificationId: "s1", path: "a.md" }),
    ).toBe("p2");
  });
});

describe("the project menu", () => {
  it("lists every loaded project in order with the chosen one checked, then Open project…", () => {
    const choose = vi.fn();
    const open = vi.fn();
    const actions = projectMenuActions(projects, "p2", choose, open);
    expect(actions.map((action) => [action.label, action.checked, action.separated])).toEqual([
      ["peer-spec", false, undefined],
      ["catalog-service", true, undefined],
      ["Open project…", undefined, true],
    ]);
    actions[0]?.onSelect();
    expect(choose).toHaveBeenCalledWith("p1");
    actions[2]?.onSelect();
    expect(open).toHaveBeenCalledOnce();
  });

  it("offers only Open project… without a separator when no project is loaded", () => {
    const actions = projectMenuActions([], null, vi.fn(), vi.fn());
    expect(actions.map((action) => [action.label, action.separated])).toEqual([["Open project…", false]]);
  });
});

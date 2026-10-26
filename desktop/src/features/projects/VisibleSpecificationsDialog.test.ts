// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, query, queryOf } from "../../components/mountForTest";
import type { ProjectRow, SpecificationRow } from "../../generated/bindings";
import { catalogView } from "../../ipc/catalog";
import { projectSpecificationSelections, saveProjectSpecificationSelection } from "../../ipc/projects";
import { VisibleSpecificationsDialog } from "./VisibleSpecificationsDialog";

vi.mock("../../ipc/catalog", () => ({ catalogView: vi.fn() }));
vi.mock("../../ipc/projects", () => ({
  projectSpecificationSelections: vi.fn(),
  saveProjectSpecificationSelection: vi.fn(),
}));

const sort = {
  projects: "Manual",
  specifications: "AlphabeticalAscending",
  manual_project_order: [],
} as const;
const specification = (id: string, title: string, path: string, available: boolean): SpecificationRow => ({
  id,
  project_id: "p",
  title,
  relative_path: path,
  path: `/project/${path}`,
  available,
  modified_at: null,
  last_activity_at: null,
});
const project: ProjectRow = {
  id: "p",
  label: "Project",
  path: "/project",
  roots: [".specs"],
  specifications: [],
  warnings: [],
  catalog_generation: 1,
  trust: "Trusted",
  design_system: null,
};
const currentPath = ".specs/SPEC-901-infra";
const missingPath = ".specs/SPEC-902-update-display-labels";
let view: Mounted;

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(projectSpecificationSelections).mockResolvedValue([]);
  vi.mocked(saveProjectSpecificationSelection).mockResolvedValue(null);
});
afterEach(() => {
  view.unmount();
});

async function open(specifications: SpecificationRow[]) {
  vi.mocked(catalogView).mockResolvedValue({
    catalog_generation: 1,
    projects: [{ ...project, specifications }],
    standalone_specs: [],
    archived: specifications.filter((row) => !row.available),
  });
  const onSaved = vi.fn();
  await act(async () => {
    view = mount(
      h(VisibleSpecificationsDialog, {
        project,
        sort: { ...sort, manual_project_order: [] },
        onSaved,
        onClose: vi.fn(),
      }),
    );
    await Promise.resolve();
  });
  return onSaved;
}

function labels(): string[] {
  return [...view.container.querySelectorAll(".visibility-name")].map((row) => row.textContent);
}

function search(text: string) {
  const input = queryOf(view.container, 'input[type="search"]', HTMLInputElement);
  act(() => {
    Reflect.set(HTMLInputElement.prototype, "value", text, input);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

describe("Visible specifications", () => {
  it.each([false, true])(
    "shows one choice per path, preferring the current source (archive first: %s)",
    async (archiveFirst) => {
      const current = specification("current", "Current infra", currentPath, true);
      const archived = specification("old", "Old infra", currentPath, false);
      const onSaved = await open([
        ...(archiveFirst ? [archived, current] : [current, archived]),
        specification("older", "Older infra", currentPath, false),
        specification("missing", "SPEC-902", missingPath, false),
      ]);
      expect(labels()).toEqual([
        `Current infra${currentPath}`,
        `SPEC-902${missingPath}Source unavailable in this checkout`,
      ]);
      click(query(view.container, '.dialog-check > input[type="checkbox"]'));
      search("902");
      expect(labels()).toEqual([`SPEC-902${missingPath}Source unavailable in this checkout`]);
      click(query(view.container, '.visibility-list input[type="checkbox"]'));
      search("nothing-matches");
      expect(labels()).toEqual([]);
      expect(view.container.textContent).toContain("No matching specifications.");
      search("");
      expect(labels()).toHaveLength(2);
      await act(async () => {
        query(view.container, "form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
        await Promise.resolve();
      });
      expect(saveProjectSpecificationSelection).toHaveBeenCalledWith("p", [currentPath]);
      expect(onSaved).toHaveBeenCalledOnce();
    },
  );

  it("keeps an undiscovered saved path selected and labels its source unavailable", async () => {
    vi.mocked(projectSpecificationSelections).mockResolvedValue([
      { project_id: "p", relative_paths: [missingPath] },
    ]);
    await open([specification("current", "Current infra", currentPath, true)]);
    expect(labels()).toEqual([
      `Current infra${currentPath}`,
      `${missingPath}Source unavailable in this checkout`,
    ]);
    const missing = queryOf(view.container, ".visibility-list li:last-child input", HTMLInputElement);
    expect(missing.checked).toBe(true);
    expect(missing.disabled).toBe(false);
    await act(async () => {
      query(view.container, "form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
      await Promise.resolve();
    });
    expect(saveProjectSpecificationSelection).toHaveBeenCalledWith("p", [missingPath]);
  });
});

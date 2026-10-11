import type {
  CatalogSort,
  PresentationPreferences,
  ProjectSort,
  SpecificationSort,
} from "../../generated/bindings";

/**
 * How the saved presentation preference names each catalog order, and the menu labels. The core
 * defines the orders (`ProjectSort`, `SpecificationSort`) and validates the saved names; this is
 * the same name table the native app keeps in `CatalogSortMenus.swift`.
 */

export const projectSortOptions: readonly { sort: ProjectSort; preference: string; label: string }[] = [
  { sort: "LastUpdate", preference: "last_update", label: "Last update time" },
  { sort: "LastActivity", preference: "last_activity", label: "Last activity" },
  { sort: "Manual", preference: "manual", label: "Manual order" },
];

export const specificationSortOptions: readonly {
  sort: SpecificationSort;
  preference: string;
  label: string;
}[] = [
  { sort: "LastUpdate", preference: "last_update", label: "Last update time" },
  { sort: "LastActivity", preference: "last_activity", label: "Last activity" },
  { sort: "AlphabeticalAscending", preference: "alphabetical_ascending", label: "Alphabetical — ascending" },
  {
    sort: "AlphabeticalDescending",
    preference: "alphabetical_descending",
    label: "Alphabetical — descending",
  },
];

/** The catalog order the saved preferences select, or `undefined` for a name this app does not know. */
export function catalogSortFrom(preferences: PresentationPreferences): CatalogSort | undefined {
  const projects = projectSortOptions.find((option) => option.preference === preferences.project_sort);
  const specifications = specificationSortOptions.find(
    (option) => option.preference === preferences.specification_sort,
  );
  if (
    projects === undefined ||
    specifications === undefined ||
    preferences.manual_project_order === undefined
  ) {
    return undefined;
  }
  return {
    projects: projects.sort,
    specifications: specifications.sort,
    manual_project_order: preferences.manual_project_order,
  };
}

/** Whether two catalog orders are the same, so a read of the saved orders that changed none asks the core nothing. */
export function sameCatalogSort(a: CatalogSort, b: CatalogSort): boolean {
  return (
    a.projects === b.projects &&
    a.specifications === b.specifications &&
    a.manual_project_order.length === b.manual_project_order.length &&
    a.manual_project_order.every((projectId, index) => projectId === b.manual_project_order[index])
  );
}

/** `preferences` with the project order replaced by `sort`. */
export function withProjectSort(
  preferences: PresentationPreferences,
  sort: ProjectSort,
): PresentationPreferences {
  const option = projectSortOptions.find((candidate) => candidate.sort === sort);
  if (option === undefined) {
    throw new Error(`Unknown project order ${sort}`);
  }
  return { ...preferences, project_sort: option.preference };
}

/** `preferences` with the specification order replaced by `sort`. */
export function withSpecificationSort(
  preferences: PresentationPreferences,
  sort: SpecificationSort,
): PresentationPreferences {
  const option = specificationSortOptions.find((candidate) => candidate.sort === sort);
  if (option === undefined) {
    throw new Error(`Unknown specification order ${sort}`);
  }
  return { ...preferences, specification_sort: option.preference };
}

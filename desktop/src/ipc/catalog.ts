import type {
  CatalogPresentation,
  CatalogSort,
  CatalogVisibility,
  DiscussionOwner,
  PresentationPreferences,
  SpecificationRow,
} from "../generated/bindings";
import { call } from "./host";

/** `catalog_view`: the catalog as the core orders, searches and projects it. */
export function catalogView(
  sort: CatalogSort,
  query: string,
  visibility: CatalogVisibility,
): Promise<CatalogPresentation> {
  return call("catalog_view", { sort, query, visibility });
}

/** Any order: the readers of the complete catalog below use only its membership and titles. */
const anyOrder: CatalogSort = {
  projects: "LastUpdate",
  specifications: "LastUpdate",
  manual_project_order: [],
};

/**
 * Every registered specification, from one read of the complete catalog (whether or not its source
 * is available or the sidebar shows it), in no particular order. A closed project's specifications
 * are absent.
 */
export async function completeCatalogRows(): Promise<SpecificationRow[]> {
  return specificationRows(await catalogView(anyOrder, "", "Complete"));
}

function specificationRows(catalog: CatalogPresentation): SpecificationRow[] {
  return [
    ...catalog.projects.flatMap((project) => project.specifications),
    ...catalog.standalone_specs,
    ...catalog.archived,
  ];
}

/**
 * Whether the complete catalog still holds the owner of a discussion: the specification, or the
 * opened project. Closing a project removes it and its specifications from the catalog, and its
 * discussions stay stored until the folder is added again.
 */
export function catalogHoldsOwner(catalog: CatalogPresentation, owner: DiscussionOwner): boolean {
  if ("Specification" in owner) {
    const { specification_id: specificationId } = owner.Specification;
    return specificationRows(catalog).some((row) => row.id === specificationId);
  }
  const { project_id: projectId } = owner.Project;
  return catalog.projects.some((project) => project.id === projectId);
}

/** Whether `owner` is in the complete catalog ({@link catalogHoldsOwner}), from one read of it. */
export async function ownerRegistered(owner: DiscussionOwner): Promise<boolean> {
  return catalogHoldsOwner(await catalogView(anyOrder, "", "Complete"), owner);
}

/** The titles of every registered specification ({@link completeCatalogRows}), by specification id. */
export async function specificationTitles(): Promise<ReadonlyMap<string, string>> {
  const rows = await completeCatalogRows();
  return new Map(rows.map((row) => [row.id, row.title]));
}

/** `moved_manual_order`: the complete manual order after dragging a project to an insertion gap. */
export function movedManualOrder(
  sort: CatalogSort,
  projectId: string,
  destination: number,
): Promise<string[]> {
  return call("moved_manual_order", { sort, project_id: projectId, destination });
}

/** `presentation_preferences`: the saved presentation preferences. */
export function presentationPreferences(): Promise<PresentationPreferences> {
  return call("presentation_preferences");
}

/** `save_presentation_preferences`: replaces the saved presentation preferences. */
export function savePresentationPreferences(preferences: PresentationPreferences): Promise<null> {
  return call("save_presentation_preferences", { preferences });
}

/**
 * Saves a change to the presentation preferences against the values saved at the moment of the
 * change, so a setting changed elsewhere (the appearance, a sidebar order) is not overwritten with
 * an older copy.
 */
export async function updatePresentationPreferences(
  change: (saved: PresentationPreferences) => PresentationPreferences,
): Promise<void> {
  await savePresentationPreferences(change(await presentationPreferences()));
}

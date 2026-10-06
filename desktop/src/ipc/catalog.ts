import type {
  CatalogPresentation,
  CatalogSort,
  CatalogVisibility,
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
  const catalog = await catalogView(anyOrder, "", "Complete");
  return [
    ...catalog.projects.flatMap((project) => project.specifications),
    ...catalog.standalone_specs,
    ...catalog.archived,
  ];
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

import type {
  CatalogPresentation,
  CatalogSort,
  CatalogVisibility,
  PresentationPreferences,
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

/**
 * The title of a registered specification (the complete catalog, whether or not its source is
 * available), or `null` when the catalog does not hold it, for example once its project is closed.
 */
export async function specificationTitle(specificationId: string): Promise<string | null> {
  const catalog = await catalogView(
    { projects: "LastUpdate", specifications: "LastUpdate", manual_project_order: [] },
    "",
    "Complete",
  );
  const rows = [
    ...catalog.projects.flatMap((project) => project.specifications),
    ...catalog.standalone_specs,
    ...catalog.archived,
  ];
  return rows.find((row) => row.id === specificationId)?.title ?? null;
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

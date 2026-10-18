import type {
  CatalogPresentation,
  CatalogSort,
  CatalogVisibility,
  DiscussionOwner,
  DocumentReading,
  PresentationPreferences,
  ProjectRow,
  ReadingHistory,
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

/** The opened project `projectId` as the catalog has it now (its generation included), or `null` once it is closed. */
export async function openedProject(projectId: string): Promise<ProjectRow | null> {
  const catalog = await catalogView(anyOrder, "", "Complete");
  return catalog.projects.find((project) => project.id === projectId) ?? null;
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

/**
 * The window layout fields of the presentation preferences (SPEC-015 DD-03). The Discussions
 * panel keeps the earlier rail's fields: `inline_chat_rail_docked` is pinned and
 * `inline_chat_rail_expanded` is open. `collapsed_projects` lists the collapsed project ids;
 * every other project is expanded. `collapsed_model_providers` lists the providers whose group is
 * collapsed in Settings > Models; every other group is expanded.
 */
export type LayoutPreferences = Required<
  Pick<
    PresentationPreferences,
    | "navigator_pinned"
    | "navigator_width"
    | "inline_chat_rail_docked"
    | "inline_chat_rail_expanded"
    | "discussions_panel_width"
    | "collapsed_projects"
    | "collapsed_model_providers"
  >
>;

/** The reading fields of the presentation preferences (REQ-094.3). */
export type ReadingPreferences = Required<
  Pick<
    PresentationPreferences,
    "reader_font" | "reader_size" | "reader_measure" | "reader_width_percent" | "reader_line_spacing"
  >
>;

/**
 * `value`, which the core always returns. The binding marks the field optional only because the
 * core reads older saved files without it.
 */
function returned<T>(value: T | undefined, field: string): T {
  if (value === undefined) throw new Error(`The saved presentation preferences have no ${field}.`);
  return value;
}

/** The layout fields of saved `preferences`. */
export function layoutPreferencesOf(preferences: PresentationPreferences): LayoutPreferences {
  return {
    navigator_pinned: returned(preferences.navigator_pinned, "navigator_pinned"),
    navigator_width: returned(preferences.navigator_width, "navigator_width"),
    inline_chat_rail_docked: returned(preferences.inline_chat_rail_docked, "inline_chat_rail_docked"),
    inline_chat_rail_expanded: returned(preferences.inline_chat_rail_expanded, "inline_chat_rail_expanded"),
    discussions_panel_width: returned(preferences.discussions_panel_width, "discussions_panel_width"),
    collapsed_projects: returned(preferences.collapsed_projects, "collapsed_projects"),
    collapsed_model_providers: returned(preferences.collapsed_model_providers, "collapsed_model_providers"),
  };
}

/** The reading fields of saved `preferences`. */
export function readingPreferencesOf(preferences: PresentationPreferences): ReadingPreferences {
  return {
    reader_font: returned(preferences.reader_font, "reader_font"),
    reader_size: returned(preferences.reader_size, "reader_size"),
    reader_measure: returned(preferences.reader_measure, "reader_measure"),
    reader_width_percent: preferences.reader_width_percent ?? null,
    reader_line_spacing: returned(preferences.reader_line_spacing, "reader_line_spacing"),
  };
}

/** Saves `change` to the layout fields; the core refuses widths outside their ranges. */
export function updateLayoutPreferences(change: Partial<LayoutPreferences>): Promise<void> {
  return updatePresentationPreferences((saved) => ({ ...saved, ...change }));
}

/**
 * Whether the open block discussion's pin is connected to its passage in the Discussions panel
 * beside the reader (the discussion tether), from saved `preferences`.
 */
export function discussionTetherOf(preferences: PresentationPreferences): boolean {
  return returned(preferences.discussion_tether, "discussion_tether");
}

/** Saves whether the discussion tether is drawn. */
export function updateDiscussionTether(enabled: boolean): Promise<void> {
  return updatePresentationPreferences((saved) => ({ ...saved, discussion_tether: enabled }));
}

/** Saves `change` to the reading fields; the core refuses a size outside 12 to 22 px. */
export function updateReadingPreferences(change: Partial<ReadingPreferences>): Promise<void> {
  return updatePresentationPreferences((saved) => ({ ...saved, ...change }));
}

/** `reading_history`: the documents read most recently, newest first, at most 200. */
export function readingHistory(): Promise<ReadingHistory> {
  return call("reading_history");
}

/**
 * `recent_specifications`: the last document read in each registered specification, newest
 * first: the recent specifications and where each was left.
 */
export function recentSpecifications(): Promise<DocumentReading[]> {
  return call("recent_specifications");
}

/**
 * `record_document_reading`: records where a document was read (`scroll_position` in
 * ten-thousandths of its scrollable height), making it the newest entry of the history.
 */
export function recordDocumentReading(reading: DocumentReading): Promise<null> {
  return call("record_document_reading", { reading });
}

import { specificationLabel } from "../features/projects/specificationLabel";
import type { CatalogPresentation, DocumentReading } from "../generated/bindings";
import { useCatalog } from "../features/projects/useCatalog";
import { useReadingRecords } from "../features/reader/readingRecords";
import type { RecentSpecification } from "./SpecificationSwitcher";

/** How many recent specifications the switcher offers. */
export const recentSpecificationCount = 4;

/**
 * The switcher's recent specifications: the newest readings (one per specification, as the core
 * lists them) of specifications that are open and available and are not in `projectId`, whose own
 * specifications the switcher already lists. The shown specification is never offered.
 */
export function recentInOtherProjects(
  recent: ReadonlyArray<DocumentReading>,
  presentation: CatalogPresentation | null,
  shown: { specificationId: string; projectId: string | null },
): RecentSpecification[] {
  if (presentation === null) return [];
  const entries: RecentSpecification[] = [];
  for (const reading of recent) {
    if (reading.specification_id === shown.specificationId) continue;
    const project = presentation.projects.find((candidate) =>
      candidate.specifications.some((specification) => specification.id === reading.specification_id),
    );
    if (project !== undefined && project.id === shown.projectId) continue;
    const specification = (project?.specifications ?? presentation.standalone_specs).find(
      (candidate) => candidate.id === reading.specification_id,
    );
    if (specification === undefined || !specification.available) continue;
    entries.push({
      specificationId: specification.id,
      title: specificationLabel(specification),
      projectLabel: project?.label ?? null,
    });
    if (entries.length === recentSpecificationCount) break;
  }
  return entries;
}

/** The recent specifications of other projects for the switcher of the shown specification. */
export function useRecentSpecifications(shown: {
  specificationId: string;
  projectId: string | null;
}): RecentSpecification[] {
  const readings = useReadingRecords();
  const catalog = useCatalog("");
  return recentInOtherProjects(readings.recent, catalog.presentation, shown);
}

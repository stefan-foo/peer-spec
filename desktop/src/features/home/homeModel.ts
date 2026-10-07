import type { CatalogPresentation } from "../../generated/bindings";

/**
 * Presentation of Home (SPEC-008, `discussions-direction.md` item 1). Which specifications exist,
 * their order and whether they are available are the core's (`catalog_view`); this file only
 * words them for the specification chip and decides which one the chip shows.
 */

/** One entry of the specification chip. */
export interface SpecificationChoice {
  id: string;
  /** The specification's title, and its project's name when it belongs to one. */
  label: string;
  /** The folder is not at its recorded location, so nothing can be discussed in it now. */
  disabled: boolean;
}

/**
 * The specifications of the open projects, then the opened standalone ones, in the catalog's
 * order (the sidebar's), as the chip lists them.
 */
export function specificationChoices(presentation: CatalogPresentation | null): SpecificationChoice[] {
  if (presentation === null) return [];
  return [
    ...presentation.projects.flatMap((project) =>
      project.specifications.map((specification) => ({
        id: specification.id,
        label: `${specification.title} — ${project.label}`,
        disabled: !specification.available,
      })),
    ),
    ...presentation.standalone_specs.map((specification) => ({
      id: specification.id,
      label: specification.title,
      disabled: !specification.available,
    })),
  ];
}

/**
 * The specification the chip shows: the person's choice on Home, else the specification viewed
 * most recently in this window, as long as it is still listed and available. `null` when neither
 * is: the chip then asks for a choice and nothing can be sent, rather than guessing one.
 */
export function chosenSpecification(
  choices: ReadonlyArray<SpecificationChoice>,
  chosen: string | null,
  lastViewed: string | null,
): string | null {
  const usable = (id: string | null): id is string =>
    id !== null && choices.some((choice) => choice.id === id && !choice.disabled);
  if (usable(chosen)) return chosen;
  if (usable(lastViewed)) return lastViewed;
  return null;
}

import { pluralize } from "../../components/pluralize";
import type { SpecificationMark, SpecificationMarks } from "../../generated/bindings";

/** The marks of the specifications that have one, by specification id. */
export type MarksBySpecification = ReadonlyMap<string, SpecificationMarks>;

function discussions(count: number): string {
  return pluralize(count, "discussion");
}

/**
 * What a specification row's mark says in its tooltip and accessible name, from the core's counts:
 * every non-zero count in the core's priority order ("2 discussions need you · 1 discussion has
 * changes to review").
 */
export function markDescription(marks: SpecificationMarks): string {
  const parts: Record<SpecificationMark, string | null> = {
    NeedsYou:
      marks.needs_you === 0
        ? null
        : `${discussions(marks.needs_you)} ${marks.needs_you === 1 ? "needs" : "need"} you`,
    ChangesToReview:
      marks.changes_to_review === 0
        ? null
        : `${discussions(marks.changes_to_review)} ${marks.changes_to_review === 1 ? "has" : "have"} changes to review`,
    AgentWorking: marks.working === 0 ? null : `Agent working in ${discussions(marks.working)}`,
  };
  const order: SpecificationMark[] = ["NeedsYou", "ChangesToReview", "AgentWorking"];
  return order
    .map((mark) => parts[mark])
    .filter((part): part is string => part !== null)
    .join(" · ");
}

/** The marks indexed by specification id; a specification without a mark is absent. */
export function marksById(marks: readonly SpecificationMarks[]): MarksBySpecification {
  return new Map(marks.map((entry) => [entry.specification_id, entry]));
}

/** Both hold the same marks with the same counts, whatever the order they were read in. */
export function sameMarks(first: MarksBySpecification, second: MarksBySpecification): boolean {
  if (first.size !== second.size) return false;
  for (const [id, held] of first) {
    const other = second.get(id);
    if (
      other === undefined ||
      other.mark !== held.mark ||
      other.needs_you !== held.needs_you ||
      other.changes_to_review !== held.changes_to_review ||
      other.working !== held.working
    ) {
      return false;
    }
  }
  return true;
}

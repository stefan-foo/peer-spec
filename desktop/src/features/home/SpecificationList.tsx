import { useMinuteClock } from "../../components";
import type { SpecificationRow } from "../../generated/bindings";
import { HomeSection } from "./HomeSection";
import { SpecificationMarkView } from "../projects/SpecificationMarkView";
import type { MarksBySpecification } from "../projects/specificationMarks";
import { specificationLines } from "./homeModel";

/**
 * A project page's specifications (REQ-096.2), one line each in the catalog's order: its name,
 * when it last had activity and, when the navigator marks it, its one state mark (needs the
 * person, changes to review, the agent working), drawn as the navigator draws it. Choosing a row shows the specification.
 */
export function SpecificationList({
  specifications,
  marks,
  onOpen,
}: {
  specifications: ReadonlyArray<SpecificationRow>;
  /** The navigator’s state marks by specification id. */
  marks: MarksBySpecification;
  onOpen: (specificationId: string) => void;
}) {
  const now = useMinuteClock();
  if (specifications.length === 0) return null;
  const marksOf = (specificationId: string) => {
    const mark = marks.get(specificationId);
    return mark === undefined ? null : <SpecificationMarkView marks={mark} />;
  };
  return (
    <HomeSection title="Specifications" count={specifications.length}>
      {specificationLines(specifications, now).map((line) => (
        <li key={line.id} className="home-row">
          <button
            type="button"
            className="home-row-line"
            data-unavailable={!line.available || undefined}
            onClick={() => {
              onOpen(line.id);
            }}
          >
            <span className="home-row-title" title={line.title}>
              {line.title}
            </span>
            {marksOf(line.id)}
            <span className="home-row-caption home-row-time" title={line.activity?.full}>
              {line.available ? line.activity?.text : "Unavailable"}
            </span>
          </button>
        </li>
      ))}
    </HomeSection>
  );
}

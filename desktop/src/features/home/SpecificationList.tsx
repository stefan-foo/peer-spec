import { useMinuteClock } from "../../components";
import type { SpecificationRow } from "../../generated/bindings";
import { HomeSection } from "./HomeSection";
import { type SpecificationStateMark, specificationLines } from "./homeModel";

/**
 * A project page's specifications (REQ-096.2), one line each in the catalog's order: its name,
 * when it last had activity and, where the navigator knows one, what marks it (discussions that
 * need the person, changes to review, the agent working). `markOf` is the seam to that source;
 * without it a row carries no mark. Choosing a row shows the specification.
 */
export function SpecificationList({
  specifications,
  markOf = noMark,
  onOpen,
}: {
  specifications: ReadonlyArray<SpecificationRow>;
  markOf?: (specificationId: string) => SpecificationStateMark | null;
  onOpen: (specificationId: string) => void;
}) {
  const now = useMinuteClock();
  if (specifications.length === 0) return null;
  return (
    <HomeSection title="Specifications" count={specifications.length}>
      {specificationLines(specifications, now, markOf).map((line) => (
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
            {line.mark !== null && <Marks mark={line.mark} />}
            <span className="home-row-caption home-row-time" title={line.activity?.full}>
              {line.available ? line.activity?.text : "Unavailable"}
            </span>
          </button>
        </li>
      ))}
    </HomeSection>
  );
}

const noMark = (): null => null;

function Marks({ mark }: { mark: SpecificationStateMark }) {
  return (
    <span className="home-marks">
      {mark.needsYou > 0 && (
        <span className="home-mark" data-tone="attention" title={`${String(mark.needsYou)} need you`}>
          {mark.needsYou}
        </span>
      )}
      {mark.changes > 0 && (
        <span className="home-mark" data-tone="review" title={`${String(mark.changes)} to review`}>
          {mark.changes}
        </span>
      )}
      {mark.working && <span className="composer-progress" role="img" aria-label="Agent working" />}
    </span>
  );
}

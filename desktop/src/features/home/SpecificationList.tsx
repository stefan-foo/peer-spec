import { useMinuteClock } from "../../components";
import { pluralize } from "../../components/pluralize";
import type { SpecificationRow } from "../../generated/bindings";
import { HomeSection } from "./HomeSection";
import type { MarksBySpecification } from "../projects/specificationMarks";
import { specificationLines } from "./homeModel";

import "../projects/projects.css";

/**
 * A project page's specifications (REQ-096.2) as a table in the catalog's order: the name, when it
 * last had activity, how many of its discussions need the person and how many have changes to
 * review, from the same counts the navigator's marks come from (a specification without a mark
 * has none, so those cells are empty). A spinner after the name says an agent is working in it.
 * Choosing a row shows the specification. A project without any says so in one quiet line.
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
  if (specifications.length === 0)
    return (
      <HomeSection title="Specifications" bare>
        <p className="home-empty">No specifications</p>
      </HomeSection>
    );
  return (
    <HomeSection title="Specifications" count={specifications.length} bare>
      <table className="home-table">
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col" className="home-table-activity">
              Last activity
            </th>
            <th scope="col" className="home-table-needs-you">
              Needs you
            </th>
            <th scope="col" className="home-table-changes">
              Changes to review
            </th>
          </tr>
        </thead>
        <tbody>
          {specificationLines(specifications, now).map((line) => {
            const mark = marks.get(line.id);
            return (
              <tr
                key={line.id}
                onClick={() => {
                  onOpen(line.id);
                }}
              >
                <td>
                  <button
                    type="button"
                    className="home-table-open"
                    title={line.title}
                    data-unavailable={!line.available || undefined}
                  >
                    {line.title}
                  </button>
                  {mark !== undefined && mark.working > 0 && (
                    <span
                      className="tree-spinner home-table-working"
                      role="img"
                      aria-label={`Agent working in ${pluralize(mark.working, "discussion")}`}
                    />
                  )}
                </td>
                <td className="home-table-activity" title={line.activity?.full}>
                  {line.available ? line.activity?.text : "Unavailable"}
                </td>
                <td className="home-table-needs-you">
                  {mark !== undefined && mark.needs_you > 0 ? mark.needs_you : null}
                </td>
                <td className="home-table-changes">
                  {mark !== undefined && mark.changes_to_review > 0 ? mark.changes_to_review : null}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </HomeSection>
  );
}

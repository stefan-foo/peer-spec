import { useId, useRef, useState } from "react";
import { Button, useMinuteClock } from "../../components";
import { pluralize } from "../../components/pluralize";
import type { SpecificationRow } from "../../generated/bindings";
import { HomeSection } from "./HomeSection";
import type { MarksBySpecification } from "../projects/specificationMarks";
import { COMPACT_SPECIFICATION_COUNT } from "../projects/treeModel";
import { specificationLines } from "./homeModel";

import "../projects/projects.css";

/**
 * A project page's specifications (REQ-096.2) as a table in the catalog's order: the name, when it
 * last had activity, how many of its discussions need the person and how many have changes to
 * review, from the same counts the navigator's marks come from (a specification without a mark
 * has none, so those cells are empty). A pulsing dot after the name says an agent is working in it.
 * The first five rows are shown initially. Choosing a row shows the specification. A project
 * without any shows nothing.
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
  const tableId = useId();
  const [expanded, setExpanded] = useState(false);
  const focusRevealedRow = useRef(false);
  if (specifications.length === 0) return null;
  const shown = expanded ? specifications : specifications.slice(0, COMPACT_SPECIFICATION_COUNT);
  const remaining = specifications.length - COMPACT_SPECIFICATION_COUNT;
  return (
    <HomeSection title="Specifications" count={specifications.length} bare>
      <table className="home-table" id={tableId}>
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
          {specificationLines(shown, now).map((line, index) => {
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
                    ref={
                      index === COMPACT_SPECIFICATION_COUNT
                        ? (button) => {
                            if (button !== null && focusRevealedRow.current) {
                              focusRevealedRow.current = false;
                              button.focus();
                            }
                          }
                        : undefined
                    }
                  >
                    {line.title}
                  </button>
                  {mark !== undefined && mark.working > 0 && (
                    <span
                      className="ps-pulse-dot home-table-working"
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
      {remaining > 0 && (
        <div className="home-table-disclosure">
          <Button
            size="small"
            variant="borderless"
            aria-controls={tableId}
            aria-expanded={expanded}
            onClick={(event) => {
              // Keyboard navigation continues through the newly revealed rows in table order.
              focusRevealedRow.current = !expanded && event.detail === 0;
              setExpanded(!expanded);
            }}
          >
            {expanded ? "Show less" : `Show ${remaining} more`}
          </Button>
        </div>
      )}
    </HomeSection>
  );
}

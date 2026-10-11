import { type KeyboardEvent, useId, useRef, useState } from "react";

import { Button } from "../../components";
import { nextIndexForKey } from "../../components/indexNavigation";
import { useMinuteClock } from "../../components/useMinuteClock";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { type WaitingStrip as StripModel } from "./homeModel";
import { InboxRow } from "./InboxRow";

/**
 * "Waiting for you": the discussions across specifications that need the person, in the core's
 * order (attention first), each as one line: its kind, title, what it needs (a badge, or the
 * unread dot), the specification it is in and when it last moved. The rows are one roving list:
 * one tab stop, the arrow keys, Home and End move between rows, and Enter or a click opens the
 * discussion where it lives. "Show all N" expands the strip in place. With nothing waiting the
 * caller draws no strip at all. A project page lists its open discussions the same way under its
 * own `title`.
 */
export function WaitingStrip({
  title = "Waiting for you",
  strip,
  expanded,
  onToggleExpanded,
  onOpen,
}: {
  title?: string;
  strip: StripModel;
  expanded: boolean;
  onToggleExpanded: () => void;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const now = useMinuteClock();
  const rows = strip.rows;
  // The row that is the list's tab stop; the focus moves it, and it is clamped when rows leave.
  const [stop, setStop] = useState(0);
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);
  const current = Math.min(stop, rows.length - 1);
  const titleId = useId();

  const navigate = (event: KeyboardEvent<HTMLUListElement>) => {
    const next = nextIndexForKey(event.key, current, rows.length, { axes: "vertical", wrap: false });
    if (next === undefined) return;
    event.preventDefault();
    setStop(next);
    buttons.current[next]?.focus();
  };

  return (
    <section className="home-waiting" aria-labelledby={titleId}>
      <div className="home-waiting-heading">
        <h2 id={titleId}>{title}</h2>
        <span className="home-waiting-spacer" />
        {(strip.showAll || strip.showFewer) && (
          <Button size="small" variant="borderless" aria-expanded={expanded} onClick={onToggleExpanded}>
            {strip.showAll ? `Show all ${String(strip.total)}` : "Show fewer"}
          </Button>
        )}
      </div>
      <ul className="home-waiting-list" onKeyDown={navigate}>
        {rows.map((item, index) => (
          <li key={item.discussion.id}>
            <InboxRow
              item={item}
              now={now}
              onOpen={onOpen}
              ref={(element) => {
                buttons.current[index] = element;
              }}
              tabIndex={index === current ? 0 : -1}
              onFocus={() => {
                setStop(index);
              }}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}

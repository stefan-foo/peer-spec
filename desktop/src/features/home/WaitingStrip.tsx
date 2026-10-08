import { type KeyboardEvent, useRef, useState } from "react";

import { Button, Icon } from "../../components";
import { nextIndexForKey } from "../../components/indexNavigation";
import { useMinuteClock } from "../../components/useMinuteClock";
import type { WaitingDiscussion } from "../../ipc/discussions";
import { type WaitingStrip as StripModel, waitingRow } from "./homeModel";

/**
 * "Waiting for you": the discussions across specifications that need the person, in the core's
 * order (attention first), each as one line: its kind, title, what it needs (a badge, or the
 * unread dot), the specification it is in and when it last moved. The rows are one roving list:
 * one tab stop, the arrow keys, Home and End move between rows, and Enter or a click opens the
 * discussion where it lives. "Show all N" expands the strip in place. With nothing waiting the
 * caller draws no strip at all.
 */
export function WaitingStrip({
  strip,
  count,
  expanded,
  onToggleExpanded,
  onOpen,
}: {
  strip: StripModel;
  /** Every discussion that waits, which may exceed the rows read. */
  count: number;
  expanded: boolean;
  onToggleExpanded: () => void;
  onOpen: (item: WaitingDiscussion) => void;
}) {
  const now = useMinuteClock();
  const rows = strip.rows;
  // The row that is the list's tab stop; the focus moves it, and it is clamped when rows leave.
  const [stop, setStop] = useState(0);
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);
  const current = Math.min(stop, rows.length - 1);

  const navigate = (event: KeyboardEvent<HTMLUListElement>) => {
    const next = nextIndexForKey(event.key, current, rows.length, { axes: "vertical", wrap: false });
    if (next === undefined) return;
    event.preventDefault();
    setStop(next);
    buttons.current[next]?.focus();
  };

  return (
    <section className="home-waiting" aria-labelledby="home-waiting-title">
      <div className="home-waiting-heading">
        <h2 id="home-waiting-title">Waiting for you</h2>
        <span className="home-waiting-spacer" />
        {(strip.showAll || strip.showFewer) && (
          <Button size="small" variant="borderless" aria-expanded={expanded} onClick={onToggleExpanded}>
            {strip.showAll ? `Show all ${String(count)}` : "Show fewer"}
          </Button>
        )}
      </div>
      <ul className="home-waiting-list" onKeyDown={navigate}>
        {rows.map((item, index) => {
          const row = waitingRow(item, now);
          return (
            <li key={row.id}>
              <button
                type="button"
                ref={(element) => {
                  buttons.current[index] = element;
                }}
                className="home-waiting-row"
                tabIndex={index === current ? 0 : -1}
                aria-label={row.spoken}
                onFocus={() => {
                  setStop(index);
                }}
                onClick={() => {
                  onOpen(item);
                }}
              >
                <span className="home-waiting-kind">
                  <Icon name={row.icon} size={14} />
                </span>
                <span className="home-waiting-title" title={row.title}>
                  {row.title}
                </span>
                <span className="home-waiting-specification" title={row.specificationTitle}>
                  {row.specificationTitle}
                </span>
                {row.badge !== null && (
                  <span
                    className="home-waiting-badge"
                    data-tone={row.badge.tone}
                    title={row.badge.description}
                  >
                    <Icon name={row.badge.icon} size={12} />
                    {row.badge.label}
                  </span>
                )}
                {row.unread && <span className="home-waiting-unread" title="Unread messages" />}
                <span className="home-waiting-time" title={row.time?.full}>
                  {row.time?.text}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

import { calendarDaysBetween, shortDate } from "../../components/localTime";
import type { VersionEntry } from "../../generated/bindings";

/** The person of this device's own changes, as the core records it. */
const ownPersonId = "self";

/** Consecutive own changes of one person this close together are one group (REQ-240.1). */
const groupWindowMilliseconds = 10 * 60_000;

/** One line of the list: a single version, or consecutive own changes folded into an expandable group. */
export type VersionRow =
  | { kind: "entry"; entry: VersionEntry }
  | { kind: "group"; id: number; entries: readonly VersionEntry[] };

/** The rows of one local day, newest first. */
export interface VersionDay {
  label: string;
  rows: readonly VersionRow[];
}

const timeOfDay = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });

function instantOf(entry: VersionEntry): number {
  return Date.parse(entry.recorded_at);
}

/** Who made the change, as the list names them. */
export function versionAuthor(entry: VersionEntry): string {
  if (entry.kind === "AgentChange") return "Agent";
  return entry.person_id === ownPersonId ? "You" : "Someone";
}

/** "14:32", in the device's local time. */
export function versionTime(recordedAt: string): string {
  return timeOfDay.format(new Date(recordedAt));
}

/** "Today", "Yesterday" or the date ("21 Oct") of a local day. */
export function dayLabel(recordedAt: string, now: Date): string {
  const instant = new Date(recordedAt);
  const days = calendarDaysBetween(instant.getTime(), now.getTime());
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return shortDate(instant, now);
}

/** The time a version view names: "today 14:32", "yesterday 09:10", "21 Oct 14:32". */
export function viewingTime(recordedAt: string, now: Date): string {
  const day = dayLabel(recordedAt, now);
  const named = day === "Today" || day === "Yesterday" ? day.toLowerCase() : day;
  return `${named} ${versionTime(recordedAt)}`;
}

/** Whether `older` continues the group that `newer` is in. */
function continuesGroup(newer: VersionEntry, older: VersionEntry): boolean {
  return (
    newer.kind === "OwnChange" &&
    older.kind === "OwnChange" &&
    newer.person_id === older.person_id &&
    instantOf(newer) - instantOf(older) <= groupWindowMilliseconds
  );
}

/**
 * Folds the kept versions (newest first) into rows: consecutive own changes of one person, each
 * within ten minutes of the next, form a group of two or more; everything else is a row of its
 * own. Rows are then sectioned by the local day of their newest version.
 */
export function versionDays(entries: readonly VersionEntry[], now: Date): VersionDay[] {
  const rows: VersionRow[] = [];
  let run: VersionEntry[] = [];
  const flush = () => {
    const [first, ...rest] = run;
    if (first !== undefined) {
      rows.push(rest.length === 0 ? { kind: "entry", entry: first } : { kind: "group", id: first.entry_id, entries: run });
    }
    run = [];
  };
  for (const entry of entries) {
    const last = run[run.length - 1];
    if (last !== undefined && !continuesGroup(last, entry)) flush();
    run.push(entry);
  }
  flush();

  const days: { label: string; rows: VersionRow[] }[] = [];
  for (const row of rows) {
    const newest = row.kind === "entry" ? row.entry : row.entries[0];
    if (newest === undefined) continue;
    const label = dayLabel(newest.recorded_at, now);
    const day = days[days.length - 1];
    if (day?.label === label) day.rows.push(row);
    else days.push({ label, rows: [row] });
  }
  return days;
}

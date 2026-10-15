/**
 * Local calendar arithmetic and the short date words that the relative times of the window share
 * (the discussion list, the transcript headers, the notification inbox). Each feature keeps its
 * own format; this holds only what they spell alike. The formatters follow the user's locale and
 * are built once, not per row or message.
 */

const dayMilliseconds = 24 * 60 * 60_000;

const dayAndMonth = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const dayMonthAndYear = new Intl.DateTimeFormat(undefined, {
  day: "numeric",
  month: "short",
  year: "numeric",
});

/** Local midnight of an instant, in milliseconds since the Unix epoch. */
function startOfLocalDay(instant: number): number {
  const date = new Date(instant);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** Calendar days from the local day of `earlier` to the local day of `later`. */
export function calendarDaysBetween(earlier: number, later: number): number {
  // Rounded: a day across a daylight saving change is 23 or 25 hours long.
  return Math.round((startOfLocalDay(later) - startOfLocalDay(earlier)) / dayMilliseconds);
}

/** The local day and month of `instant` ("3 Oct"), with the year when it is not the year of `now`. */
export function shortDate(instant: Date, now: Date): string {
  return (instant.getFullYear() === now.getFullYear() ? dayAndMonth : dayMonthAndYear).format(instant);
}

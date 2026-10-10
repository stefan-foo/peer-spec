/**
 * Local calendar arithmetic and the short date words that the relative times of the window share
 * (the discussion list, the transcript headers, the notification inbox). Each feature keeps its
 * own format; this holds only what they spell alike. The formatters follow the user's locale and
 * are built once, not per row or message.
 */

const dayMilliseconds = 24 * 60 * 60_000;

/** Relative times in words ("5 minutes ago", "yesterday"), in the user's language. */
export const relativeTime = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
const dayAndMonth = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
const dayMonthAndYear = new Intl.DateTimeFormat(undefined, {
  day: "numeric",
  month: "short",
  year: "numeric",
});

/** Local midnight of an instant, in milliseconds since the Unix epoch. */
export function startOfLocalDay(instant: number): number {
  const date = new Date(instant);
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

/** Calendar days from the local day of `earlier` to the local day of `later`. */
export function calendarDaysBetween(earlier: number, later: number): number {
  // Rounded: a day across a daylight saving change is 23 or 25 hours long.
  return Math.round((startOfLocalDay(later) - startOfLocalDay(earlier)) / dayMilliseconds);
}

/** "Yesterday" in the user's language, capitalized to start a label. */
export function yesterdayWord(): string {
  return sentenceStart(relativeTime.format(-1, "day"));
}

/** `text` with its first letter capitalized, as a label starts. */
export function sentenceStart(text: string): string {
  return text.charAt(0).toLocaleUpperCase() + text.slice(1);
}

/** The local day and month of `instant` ("3 Oct"), with the year when it is not the year of `now`. */
export function shortDate(instant: Date, now: Date): string {
  return (instant.getFullYear() === now.getFullYear() ? dayAndMonth : dayMonthAndYear).format(instant);
}

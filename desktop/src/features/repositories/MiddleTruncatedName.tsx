import type { ReactNode } from "react";

/** A name shorter than this is never split. */
const splitFrom = 24;

/** How many trailing characters stay visible when the middle of a long name is cut. */
const tailLength = 12;

/** `text[start, end)` with the part inside `[matchStart, matchEnd)` marked. */
function marked(text: string, start: number, matchStart: number, matchEnd: number): ReactNode {
  const end = start + text.length;
  const from = Math.max(start, matchStart);
  const to = Math.min(end, matchEnd);
  if (matchStart < 0 || from >= to) return text;
  return (
    <>
      {text.slice(0, from - start)}
      <mark>{text.slice(from - start, to - start)}</mark>
      {text.slice(to - start)}
    </>
  );
}

/**
 * A branch name on one line that, when it does not fit, loses its middle ("feature/descr…e-ABC-123")
 * so the end that tells names apart stays visible. The full name is the tooltip and the only text
 * assistive technology reads. `match` marks the first occurrence of the search text.
 */
export function MiddleTruncatedName({ text, match = "" }: { text: string; match?: string }) {
  const needle = match.trim();
  const matchStart = needle === "" ? -1 : text.toLocaleLowerCase().indexOf(needle.toLocaleLowerCase());
  const matchEnd = matchStart + needle.length;
  const split = text.length > splitFrom ? text.length - tailLength : text.length;
  return (
    <span className="repository-name" title={text}>
      <span className="ps-visually-hidden">{text}</span>
      <span className="repository-name-head" aria-hidden="true">
        {marked(text.slice(0, split), 0, matchStart, matchEnd)}
      </span>
      {split < text.length && (
        <span className="repository-name-tail" aria-hidden="true">
          {marked(text.slice(split), split, matchStart, matchEnd)}
        </span>
      )}
    </span>
  );
}

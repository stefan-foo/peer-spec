import type { ReactElement } from "react";

import "./PathText.css";

/**
 * Splits `path` so that the end, the last two segments, can stay visible while the start is
 * shortened. A path with fewer segments is all tail.
 */
export function splitPathTail(path: string): { head: string; tail: string } {
  // A trailing separator belongs to the last segment, not to a segment of its own.
  const searchEnd = /[\\/]$/.test(path) ? path.length - 1 : path.length;
  const lastSeparator = Math.max(path.lastIndexOf("\\", searchEnd - 1), path.lastIndexOf("/", searchEnd - 1));
  if (lastSeparator <= 0) {
    return { head: "", tail: path };
  }
  const previousSeparator = Math.max(
    path.lastIndexOf("\\", lastSeparator - 1),
    path.lastIndexOf("/", lastSeparator - 1),
  );
  if (previousSeparator <= 0) {
    return { head: "", tail: path };
  }
  return { head: path.slice(0, previousSeparator), tail: path.slice(previousSeparator) };
}

/**
 * A file path on one line in the monospace style. When it does not fit, the start is shortened
 * with an ellipsis and the last two segments stay; the tooltip and a text selection carry the whole
 * path.
 */
export function PathText({ path }: { path: string }): ReactElement {
  const { head, tail } = splitPathTail(path);
  return (
    <span className="settings-path" title={path}>
      <span className="settings-path-head">{head}</span>
      <span className="settings-path-tail">{tail}</span>
    </span>
  );
}

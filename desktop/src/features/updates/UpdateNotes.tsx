import type { ReactElement } from "react";

/** Release notes as plain text, scrollable when long. */
export function UpdateNotes({ notes }: { notes: string }): ReactElement {
  return <pre className="update-notes">{notes}</pre>;
}

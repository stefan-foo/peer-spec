import type { ReactElement } from "react";

import { InlineNotice } from "../../components";
import type { WorkspaceNote } from "../../generated/bindings";

function warningTexts(note: WorkspaceNote): string[] {
  switch (note.kind) {
    case "Recreated":
      return ["The agent’s copy was missing and was made again; earlier unreviewed edits in it are lost"];
    case "NotReapplied":
      return [
        ...note.blocking.map((file) => `Not carried over: ${file} changed in the specification`),
        ...note.skipped.map((file) => `Not carried over because another file could not be: ${file}`),
      ];
    default:
      return [];
  }
}

/** Warn when the agent’s copy was recreated or edits could not be carried over. */
export function WorkspaceNotices({ notes }: { notes: readonly WorkspaceNote[] }): ReactElement {
  return (
    <>
      {notes.flatMap(warningTexts).map((text) => (
        <InlineNotice key={text} severity="warning">
          {text}
        </InlineNotice>
      ))}
    </>
  );
}

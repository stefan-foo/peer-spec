import type { ReactElement } from "react";

import { InlineNotice } from "../../components";
import type { EditingState } from "./useEditing";

import "./activity.css";

/** Why the activity could not be read or a command failed, with the way to dismiss a failed command. */
export function EditingFailures({ editing }: { editing: EditingState }): ReactElement | null {
  const { loadFailure, commandFailure, actions } = editing;
  if (loadFailure === null && commandFailure === null) return null;
  return (
    <div className="editing-failures">
      {loadFailure !== null && <InlineNotice title="Couldn’t read the activity">{loadFailure}</InlineNotice>}
      {commandFailure !== null && (
        <InlineNotice
          onDismiss={() => {
            actions?.dismissCommandFailure();
          }}
        >
          {commandFailure}
        </InlineNotice>
      )}
    </div>
  );
}

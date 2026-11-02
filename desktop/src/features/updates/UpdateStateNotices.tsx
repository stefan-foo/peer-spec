import type { ReactElement } from "react";

import { InlineNotice } from "../../components";
import type { UpdateState } from "../../generated/bindings";
import { UpdateProgress } from "./UpdateProgress";
import { updateFailureTitle } from "./updateModel";

/** The running download's progress and the notice of a failed step, as far as `state` has them. */
export function UpdateStateNotices({ state }: { state: UpdateState }): ReactElement {
  return (
    <>
      <UpdateProgress state={state} />
      {state.kind === "failed" && (
        <InlineNotice title={updateFailureTitle(state.stage)}>{state.message}</InlineNotice>
      )}
    </>
  );
}

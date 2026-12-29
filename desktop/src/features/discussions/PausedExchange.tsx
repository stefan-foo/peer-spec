import { type ReactElement, useState } from "react";

import { Button } from "../../components";

/** The end of a transcript whose two agents wait for the person before they go on. */
export function PausedExchange({ onContinue }: { onContinue: () => Promise<void> }): ReactElement {
  const [continuing, setContinuing] = useState(false);
  return (
    <div className="discussion-exchange-paused">
      <span>The agents paused</span>
      <Button
        size="small"
        disabled={continuing}
        onClick={() => {
          setContinuing(true);
          void onContinue().finally(() => {
            setContinuing(false);
          });
        }}
      >
        Let them continue
      </Button>
    </div>
  );
}

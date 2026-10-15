import type { ReactElement } from "react";

import { PopUpButton, type PopUpOption } from "../../components";
import type { DiscussionVisibility } from "../../generated/bindings";

const options: ReadonlyArray<PopUpOption<DiscussionVisibility>> = [
  { value: "Everyone", label: "Everyone" },
  { value: "OnlyMe", label: "Only me" },
];

/**
 * "Visible to: Everyone / Only me" of a new discussion (SPEC-018 REQ-116.1). The composer shows it
 * only where the core offers the choice (`offers_visibility_choice`: an unposted discussion of a
 * specification that is shared now or joined); the draft holds the choice and the core applies it.
 */
export function VisibilityChoice({
  value,
  disabled,
  onChange,
}: {
  value: DiscussionVisibility;
  disabled: boolean;
  onChange: (visibility: DiscussionVisibility) => void;
}): ReactElement {
  return (
    <span className="composer-visibility">
      <span className="composer-visibility-caption" aria-hidden="true">
        Visible to
      </span>
      <PopUpButton<DiscussionVisibility>
        label="Visible to"
        size="small"
        options={options}
        value={value}
        disabled={disabled}
        onChange={onChange}
      />
    </span>
  );
}

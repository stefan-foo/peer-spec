import type { ReactElement } from "react";

import { type AvatarEntry, avatarTooltip, initials } from "./collaborationModel";

/**
 * One person as initials in a circle. A dot marks a person who is connected now; the tooltip says
 * who it is and which file they have open ("‹Name› · viewing ‹file›").
 */
export function Avatar({ entry }: { entry: AvatarEntry }): ReactElement {
  const tooltip = avatarTooltip(entry);
  return (
    <span
      className="avatar"
      role="img"
      aria-label={tooltip}
      title={tooltip}
      data-connected={entry.connected || undefined}
      data-self={entry.isSelf || undefined}
    >
      <span className="avatar-initials" aria-hidden="true">
        {initials(entry.name)}
      </span>
    </span>
  );
}

/** The people of a shared specification, as overlapping avatars. */
export function AvatarRow({ entries }: { entries: ReadonlyArray<AvatarEntry> }): ReactElement {
  return (
    <span className="avatar-row" role="group" aria-label="People in this specification">
      {entries.map((entry) => (
        <Avatar key={entry.key} entry={entry} />
      ))}
    </span>
  );
}

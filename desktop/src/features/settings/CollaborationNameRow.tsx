import { type ReactElement, useEffect, useState } from "react";

import { useDisplayName } from "../collaboration/useSharing";
import { SettingsRow } from "./SettingsRow";
import { useSavedChoice } from "./savedChoice";

/**
 * "Your name": what hosts and guests see in the Share dialog, the avatar row and discussion
 * authors. Until the person chooses one the field shows the operating-system user as a
 * suggestion; the name is saved when the field loses focus or Return is pressed, and the core
 * validates it (1 to 128 bytes, not blank).
 */
export function CollaborationNameRow(): ReactElement {
  const displayName = useDisplayName();
  const choice = useSavedChoice<string>(displayName.save);
  // What the person typed since the last commit; otherwise the stored name (the suggestion until one is saved).
  const [typed, setTyped] = useState<string | null>(null);
  const text = typed ?? choice.value ?? "";
  const { load } = choice;
  const { loaded, saved, suggestion } = displayName;

  useEffect(() => {
    if (loaded) load(saved ?? suggestion);
  }, [loaded, saved, suggestion, load]);

  const commit = () => {
    const name = text.trim();
    // A blank name is not a name: the stored one is shown again.
    setTyped(null);
    if (name !== "" && name !== choice.value) choice.choose(name);
  };

  return (
    <SettingsRow
      label="Your name"
      info={{
        title: "About your name",
        details:
          "The name other people see when you share or join a specification: in the people list and as the author of your messages. A change applies to the next share or join.",
      }}
      status={choice.status}
      onRetry={choice.retry}
    >
      <input
        className="settings-text-input"
        type="text"
        autoComplete="off"
        aria-label="Your name"
        value={text}
        disabled={choice.busy}
        onChange={(event) => {
          setTyped(event.target.value);
        }}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
        }}
      />
    </SettingsRow>
  );
}

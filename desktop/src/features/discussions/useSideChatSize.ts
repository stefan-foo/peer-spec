import { useCallback, useRef, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import { layoutPreferencesOf, updateLayoutPreferences } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";
import { defaultSideChatSize, type SideChatSize, savedSideChatSize } from "./sideChatModel";

/**
 * The size of side chats on this device (SPEC-033 REQ-254.1), one of the window layout preferences the
 * core keeps (`side_chat_width`, `side_chat_height`). It is the core's default until the preferences
 * are read, and follows a save from any window. `save` shows a size at once and saves it; a resize
 * calls it when a drag ends. A read or save that fails goes to `onFailure`, and the size shown stays.
 */
export function useSideChatSize(
  onFailure: (message: string) => void,
): readonly [SideChatSize, (size: SideChatSize) => void] {
  const [size, setSize] = useState<SideChatSize>(defaultSideChatSize);
  // A size being saved, which a read that finishes before the save does not replace.
  const saving = useRef<SideChatSize | null>(null);

  usePresentationPreferences(
    (preferences) => {
      if (saving.current !== null) return;
      const layout = layoutPreferencesOf(preferences);
      const next = { width: layout.side_chat_width, height: layout.side_chat_height };
      setSize((previous) =>
        previous.width === next.width && previous.height === next.height ? previous : next,
      );
    },
    (description) => {
      onFailure(`The side chat size could not be read, so the default size is shown: ${description}`);
    },
  );

  const save = useCallback(
    (requested: SideChatSize) => {
      const next = savedSideChatSize(requested);
      setSize(next);
      if (!hasHost()) return;
      saving.current = next;
      updateLayoutPreferences({ side_chat_width: next.width, side_chat_height: next.height }).then(
        () => {
          if (saving.current === next) saving.current = null;
        },
        (error: unknown) => {
          if (saving.current === next) saving.current = null;
          onFailure(`The side chat size could not be saved: ${describeFailure(error)}`);
        },
      );
    },
    [onFailure],
  );
  return [size, save];
}

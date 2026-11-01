import { useCallback, useState } from "react";

import { defaultSideChatSize, parseSideChatSize, type SideChatSize } from "./sideChatModel";

/** Where this device keeps the size of side chats (the `sideChatSize` interface preference, SPEC-033 REQ-254.1). */
const storageKey = "peerSpec.sideChatSize";

function savedSize(): SideChatSize {
  return parseSideChatSize(window.localStorage.getItem(storageKey)) ?? defaultSideChatSize;
}

/**
 * The size of side chats on this device. It is an interface preference of the device, not stored in
 * the core: it is saved when a resize drag ends and read for every later side chat. Where the
 * device's storage refuses it, the size lasts until the window closes.
 */
export function useSideChatSize(): readonly [SideChatSize, (size: SideChatSize) => void] {
  const [size, setSize] = useState<SideChatSize>(() => {
    try {
      return savedSize();
    } catch {
      return defaultSideChatSize;
    }
  });
  const save = useCallback((next: SideChatSize) => {
    setSize(next);
    try {
      window.localStorage.setItem(storageKey, JSON.stringify(next));
    } catch {
      // Storage is unavailable (a blocked profile): the size stays for this window only.
    }
  }, []);
  return [size, save];
}

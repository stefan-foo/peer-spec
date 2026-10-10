import { listen } from "@tauri-apps/api/event";

import { hasHost } from "./host";

/**
 * The host's application menu forwards the action a user chose (or its accelerator triggered) as
 * this event, with the action id as payload (`crates/peer-spec-desktop/src/menu.rs`). The main
 * window may listen (`capabilities/app-commands.json`); it cannot emit.
 */
const APP_COMMAND_EVENT = "app-command";

/**
 * Calls `handler` with the id of each menu action. Resolves to the function that stops listening;
 * outside the host (a plain browser during development) there is no menu and it does nothing.
 */
export async function listenAppCommands(handler: (id: string) => void): Promise<() => void> {
  if (!hasHost()) {
    return () => undefined;
  }
  return listen<string>(APP_COMMAND_EVENT, (event) => {
    handler(event.payload);
  });
}

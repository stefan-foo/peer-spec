import { Channel } from "@tauri-apps/api/core";

import type { ChangeFeedEvent } from "../generated/bindings";
import { call } from "./host";

/** `latest_change_sequence`: read it before loading snapshots, then follow changes after it. */
export function latestChangeSequence(): Promise<number> {
  return call("latest_change_sequence");
}

/**
 * `follow_changes`: starts this window's change-feed loop after `afterSequence`. The host
 * delivers every batch of notices to `onEvent` in order, until the window closes or the feed ends.
 * Calling it again replaces the window's loop.
 */
export async function followChanges(
  afterSequence: number,
  onEvent: (event: ChangeFeedEvent) => void,
): Promise<void> {
  const notices = new Channel<ChangeFeedEvent>(onEvent);
  await call("follow_changes", { after_sequence: afterSequence, notices });
}

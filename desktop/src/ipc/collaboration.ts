import type { CollaborationState } from "../generated/bindings";
import { call } from "./host";

/** Reads the optional capability without starting networking or discovering a provider. */
export function collaborationState(): Promise<CollaborationState> {
  return call("collaboration_state");
}

/** The core fences and stops owned work, persists the choice and returns its visible state. */
export function setCollaborationEnabled(enabled: boolean): Promise<CollaborationState> {
  return call("set_collaboration_enabled", { enabled });
}

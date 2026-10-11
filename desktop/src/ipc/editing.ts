import type { AgentEditPreferences, EditingOptions } from "../generated/bindings";
import { call } from "./host";

/** `agent_edit_preferences`: the saved approval default for agent edits. */
export function agentEditPreferences(): Promise<AgentEditPreferences> {
  return call("agent_edit_preferences");
}

/** `save_agent_edit_preferences`: replaces the approval default for requests made from now on. */
export function saveAgentEditPreferences(preferences: AgentEditPreferences): Promise<null> {
  return call("save_agent_edit_preferences", { preferences });
}

/** `editing_options`: the app defaults for how specifications run agent edits. */
export function editingOptions(): Promise<EditingOptions> {
  return call("editing_options");
}

/** `save_editing_options`: replaces the app defaults (the whole value) for jobs submitted from now on. */
export function saveEditingOptions(options: EditingOptions): Promise<null> {
  return call("save_editing_options", { options });
}

/** The tail of the queued {@link updateEditingOptions} calls. */
let editingOptionsUpdates: Promise<unknown> = Promise.resolve();

/**
 * Changes one part of the app defaults: reads the saved value, applies `change` and saves the
 * result, because the core replaces the whole value. Reading again at each change means a field
 * changed elsewhere since the page opened is not overwritten with an older copy. Updates run one
 * at a time, so two rows changed in quick succession cannot both read the same value and the later
 * save undo the earlier one.
 */
export function updateEditingOptions(change: (saved: EditingOptions) => EditingOptions): Promise<void> {
  const update = editingOptionsUpdates.then(async () => {
    await saveEditingOptions(change(await editingOptions()));
  });
  // The queue only orders the updates; each caller still receives its own failure.
  editingOptionsUpdates = update.catch(() => undefined);
  return update;
}

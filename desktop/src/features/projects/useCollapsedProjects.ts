import { type CollapsedSet, type CollapsedSetField, useCollapsedSet } from "../../app/useCollapsedSet";
import type { PresentationPreferences } from "../../generated/bindings";

/** The projects the person collapsed in the navigator, and what changes that set. */
export type CollapsedProjects = CollapsedSet<string>;

const collapsedProjects: CollapsedSetField<string> = {
  read: (layout) => layout.collapsed_projects,
  write: (collapsed) => ({ collapsed_projects: collapsed }),
  noun: "projects",
};

/**
 * The navigator's collapsed projects (REQ-087.5, D15), kept in the saved presentation preferences
 * (`collapsed_projects`). Only the person's own toggles save: a project shown for the selected
 * specification is not a choice (the sidebar keeps that apart).
 */
export function useCollapsedProjects(
  preferences: PresentationPreferences | null,
  onFailure: (message: string) => void,
): CollapsedProjects {
  return useCollapsedSet(collapsedProjects, preferences, onFailure);
}

import type { MenuItemAction } from "../../components";
import type { ProjectRow } from "../../generated/bindings";
import type { CatalogSelection } from "../projects/treeModel";

/**
 * Presentation of Home's start composer (SPEC-014 D11, REQ-076.3–076.5): which project it posts
 * to, what its project menu lists and why Send waits. Which projects are loaded and in what order
 * is the core's catalog; posting, modes and send availability are the composer's (the core's
 * `composer_state`). This file only chooses among loaded projects and words the menu.
 */

/** Why Send waits on Home while no project is chosen; also the Send button's tooltip. */
export const chooseProjectReason = "Choose a project to send";

/**
 * The chosen project among the loaded ones, or `null` when none is chosen or the chosen one is no
 * longer loaded (it was closed): the composer then asks for a project again instead of posting to
 * a project the sidebar no longer shows.
 */
export function chosenProject(
  projects: ReadonlyArray<ProjectRow>,
  projectId: string | null,
): ProjectRow | null {
  if (projectId === null) return null;
  return projects.find((project) => project.id === projectId) ?? null;
}

/**
 * The composer's project after the sidebar selection changed: choosing a project row chooses it
 * here too; choosing Home, a specification or a document keeps the last chosen project.
 */
export function composerProjectAfterSelection(
  current: string | null,
  selection: CatalogSelection | null,
): string | null {
  return selection?.kind === "project" ? selection.id : current;
}

/**
 * The project menu, as Claude Code's and Codex's folder menu without a Recent section: every
 * loaded project in the sidebar's order, the chosen one checked, then "Open project…" (the Add
 * project flow) after a separator.
 */
export function projectMenuActions(
  projects: ReadonlyArray<ProjectRow>,
  chosenId: string | null,
  onChoose: (projectId: string) => void,
  onOpenProject: () => void,
): MenuItemAction[] {
  return [
    ...projects.map<MenuItemAction>((project) => ({
      id: project.id,
      label: project.label,
      checked: project.id === chosenId,
      onSelect: () => {
        onChoose(project.id);
      },
    })),
    { id: "open-project", label: "Open project…", separated: projects.length > 0, onSelect: onOpenProject },
  ];
}

import type {
  AddProjectResult,
  CatalogSnapshot,
  ChosenFolder,
  CreationPlan,
  DesignSystem,
  ProjectSpecificationSelection,
  ProjectTrust,
  SpecificationRow,
} from "../generated/bindings";
import { call } from "./host";

/** `add_project`: registers a folder with the user's trust answer and discovers its specifications; cancellable. */
export function addProject(
  operationId: string,
  path: string,
  label: string,
  trust: ProjectTrust,
): Promise<AddProjectResult> {
  return call("add_project", { operation_id: operationId, path, label, trust });
}

/** `set_project_trust`: trusts a project or withdraws trust; the core enforces it. */
export function setProjectTrust(projectId: string, trust: ProjectTrust): Promise<CatalogSnapshot> {
  return call("set_project_trust", { project_id: projectId, trust });
}

/**
 * `set_design_system`: "Use as design system" with a specification of the project that holds
 * designs, or "Stop using as design system" with `null` (SPEC-024 D56, D67). Returns the catalog
 * with the project's new `design_system`; a specification without designs is refused.
 */
export function setDesignSystem(projectId: string, specificationId: string | null): Promise<CatalogSnapshot> {
  return call("set_design_system", { project_id: projectId, specification_id: specificationId });
}

/**
 * `design_system`: the project's design system (its specification, the revisions of `tokens.css`,
 * `components.js` and `gallery.html`, its components with their gallery fragments and its tokens),
 * or `null` when the project has none. Reads files only.
 */
export function designSystem(projectId: string): Promise<DesignSystem | null> {
  return call("design_system", { project_id: projectId });
}

/** `reveal_project`: shows an opened project's folder in the file manager. */
export function revealProject(projectId: string): Promise<null> {
  return call("reveal_project", { project_id: projectId });
}

/** `refresh_project`: rediscovers one project's specifications; cancellable. */
export function refreshProject(operationId: string, projectId: string): Promise<CatalogSnapshot> {
  return call("refresh_project", { operation_id: operationId, project_id: projectId });
}

/** `rename_project`: saves a project's label against the displayed generation. */
export function renameProject(
  projectId: string,
  label: string,
  expectedGeneration: number,
): Promise<CatalogSnapshot> {
  return call("rename_project", { project_id: projectId, label, expected_generation: expectedGeneration });
}

/** `remove_project`: closes a project; its files and local history are kept. */
export function removeProject(projectId: string, expectedGeneration: number): Promise<CatalogSnapshot> {
  return call("remove_project", { project_id: projectId, expected_generation: expectedGeneration });
}

/** `rename_specification`: saves an explicit specification name; the folder is not renamed. */
export function renameSpecification(specificationId: string, title: string): Promise<CatalogSnapshot> {
  return call("rename_specification", { specification_id: specificationId, title });
}

/** `choose_project_folder`: the native folder dialog (named by `title`); `null` when cancelled. */
export function chooseProjectFolder(title?: string): Promise<ChosenFolder | null> {
  return call("choose_project_folder", { title: title ?? null });
}

/** `complete_project_location`: project-relative folders that complete `prefix`, each ending in `/`. */
export function completeProjectLocation(projectId: string, prefix: string): Promise<string[]> {
  return call("complete_project_location", { project_id: projectId, prefix });
}

/** `set_project_roots`: saves a project's specification locations and rescans; cancellable. */
export function setProjectRoots(
  operationId: string,
  projectId: string,
  roots: string[],
): Promise<CatalogSnapshot> {
  return call("set_project_roots", { operation_id: operationId, project_id: projectId, roots });
}

/** `preview_creation`: the destination and parent folders a new specification would create. */
export function previewCreation(projectId: string, root: string, folder: string): Promise<CreationPlan> {
  return call("preview_creation", { project_id: projectId, root, folder });
}

/** `create_specification`: creates the specification an earlier preview described. */
export function createSpecification(
  projectId: string,
  root: string,
  title: string,
  folder: string,
  planId: string,
): Promise<SpecificationRow> {
  return call("create_specification", { project_id: projectId, root, title, folder, plan_id: planId });
}

/** `repair_specification`: points a specification at a folder with its recorded identity. */
export function repairSpecification(specificationId: string, path: string): Promise<SpecificationRow> {
  return call("repair_specification", { specification_id: specificationId, path });
}

/** `project_specification_selections`: the saved visible subsets; a project without one shows all. */
export function projectSpecificationSelections(): Promise<ProjectSpecificationSelection[]> {
  return call("project_specification_selections");
}

/** `save_project_specification_selection`: the visible specifications by path; `null` shows all. */
export function saveProjectSpecificationSelection(
  projectId: string,
  relativePaths: string[] | null,
): Promise<null> {
  return call("save_project_specification_selection", {
    project_id: projectId,
    relative_paths: relativePaths,
  });
}

/** `cancel_operation`: cancels a long operation started under `operationId`. */
export function cancelOperation(operationId: string): Promise<null> {
  return call("cancel_operation", { operation_id: operationId });
}

/** A fresh identifier for one long operation. */
export function newOperationId(): string {
  return crypto.randomUUID();
}

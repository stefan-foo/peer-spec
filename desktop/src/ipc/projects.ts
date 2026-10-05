import type { AddProjectResult, CatalogSnapshot, ChosenFolder, ProjectTrust } from "../generated/bindings";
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

/** `choose_project_folder`: the native folder dialog; `null` when the user cancelled. */
export function chooseProjectFolder(): Promise<ChosenFolder | null> {
  return call("choose_project_folder");
}

/** `cancel_operation`: cancels a long operation started under `operationId`. */
export function cancelOperation(operationId: string): Promise<null> {
  return call("cancel_operation", { operation_id: operationId });
}

/** A fresh identifier for one long operation. */
export function newOperationId(): string {
  return crypto.randomUUID();
}

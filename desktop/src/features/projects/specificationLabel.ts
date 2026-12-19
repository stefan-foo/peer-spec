import type { SpecificationRow } from "../../generated/bindings";

/** Distinguish matching OpenSpec names without changing titles, identities or catalog order. */
export function specificationLabel(specification: SpecificationRow): string {
  const { title, relative_path } = specification;
  if (specification.project_id === null) return title;
  const parts = relative_path.split("/");
  if (parts.length !== 3 || parts[0] !== "openspec") return title;
  if (parts[1] === "specs") return title + " · Current";
  if (parts[1] === "changes") return title + (parts[2] === "archive" ? " · OpenSpec" : " · Change");
  return title;
}

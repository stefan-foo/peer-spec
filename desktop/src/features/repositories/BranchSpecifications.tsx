import { useEffect, useState } from "react";

import type { RepositoryBranchPreview } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { repositoryBranchPreview } from "../../ipc/repositories";

type Preview =
  | { kind: "loading" }
  | { kind: "loaded"; preview: RepositoryBranchPreview }
  | { kind: "failed"; message: string };

/**
 * How many specifications a branch commits, read from Git objects and not from a checkout, for the
 * row that is selected. Its tooltip lists them. It reads again when the branch or the repository
 * revision changes (its owner keys it by both), and says nothing while loading.
 */
export function BranchSpecifications({
  projectId,
  reference,
  revision,
}: {
  projectId: string;
  reference: string;
  revision: string;
}) {
  const [preview, setPreview] = useState<Preview>({ kind: "loading" });
  useEffect(() => {
    let current = true;
    repositoryBranchPreview(projectId, reference).then(
      (loaded) => {
        if (current) setPreview({ kind: "loaded", preview: loaded });
      },
      (error: unknown) => {
        if (current) setPreview({ kind: "failed", message: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [projectId, reference, revision]);
  if (preview.kind === "loading") return null;
  if (preview.kind === "failed") {
    return (
      <span className="repository-row-status" title={preview.message}>
        Not readable
      </span>
    );
  }
  const { relative_paths: paths } = preview.preview;
  return (
    <span className="repository-row-status" title={paths.join("\n")}>
      {paths.length === 0
        ? "No specifications"
        : `${String(paths.length)} ${paths.length === 1 ? "specification" : "specifications"}`}
    </span>
  );
}

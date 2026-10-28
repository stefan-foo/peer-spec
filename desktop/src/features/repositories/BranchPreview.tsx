import { useEffect, useState } from "react";
import { InlineNotice } from "../../components";
import type { RepositoryBranchPreview } from "../../generated/bindings";
import { repositoryBranchPreview } from "../../ipc/repositories";
import { describeFailure } from "../../ipc/host";
import { shortCommit } from "./repositoryModel";
type Preview =
  | { kind: "loading" }
  | { kind: "loaded"; preview: RepositoryBranchPreview }
  | { kind: "failed"; message: string };

/**
 * What the selected branch commits: its specifications, from Git objects, not a checkout. Keyed
 * by branch and repository revision, so it reads again when either changes.
 */
export function BranchPreview({ projectId, reference }: { projectId: string; reference: string }) {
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
  }, [projectId, reference]);
  if (preview.kind === "loading") {
    return <p className="repository-caption">Reading specifications…</p>;
  }
  if (preview.kind === "failed") {
    return <InlineNotice>{preview.message}</InlineNotice>;
  }
  const { head, relative_paths: paths } = preview.preview;
  return (
    <div className="repository-preview">
      <span className="repository-caption">
        {paths.length === 0
          ? `No specifications at ${shortCommit(head)}`
          : `${String(paths.length)} ${paths.length === 1 ? "specification" : "specifications"} at ${shortCommit(head)}`}
      </span>
      {paths.length > 0 && (
        <ul className="repository-preview-list" aria-label="Specifications on this branch">
          {paths.map((path) => (
            <li key={path} title={path}>
              {path}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

import { useEffect, useState } from "react";

import { ModalDialog, SelectableList } from "../../components";
import type {
  RepositoryChange,
  RepositoryChangeDiff,
  RepositoryChangeKind,
  RepositoryChanges,
} from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { repositoryChangeDiff, repositoryChanges } from "../../ipc/repositories";
import { ProposalDiffBlock } from "../review/ProposalDiff";

/** The letter Git tools show for each kind, and the word for its tooltip and screen readers. */
const kinds: Readonly<Record<RepositoryChangeKind, { letter: string; word: string }>> = {
  Modified: { letter: "M", word: "Modified" },
  Added: { letter: "A", word: "Added" },
  Deleted: { letter: "D", word: "Deleted" },
  Renamed: { letter: "R", word: "Renamed" },
  Untracked: { letter: "?", word: "Not in Git yet" },
  Conflicted: { letter: "!", word: "Merge conflict" },
};

/** What is known of the uncommitted files; `null` until they were read once. */
export interface ChangesState {
  loaded: RepositoryChanges | null;
  failure: string | null;
}

/**
 * The checkout's uncommitted files, read again whenever `snapshot` is a new read of the repository
 * and the panel is visible.
 */
export function useRepositoryChanges(projectId: string, snapshot: unknown, visible: boolean): ChangesState {
  const [state, setState] = useState<ChangesState>({ loaded: null, failure: null });
  useEffect(() => {
    if (!visible || snapshot === null || snapshot === undefined) return;
    let live = true;
    repositoryChanges(projectId).then(
      (loaded) => {
        if (live) setState({ loaded, failure: null });
      },
      (error: unknown) => {
        if (live) setState((current) => ({ ...current, failure: describeFailure(error) }));
      },
    );
    return () => {
      live = false;
    };
  }, [projectId, snapshot, visible]);
  return state;
}

/** The uncommitted files as rows: the kind's letter, the file name, then its folder. */
export function ChangedFileList({
  label,
  changes,
  selected,
  onSelect,
  onOpen,
}: {
  label: string;
  changes: readonly RepositoryChange[];
  selected: string | undefined;
  onSelect: (path: string) => void;
  /** A click or Return on a file, where the list only leads to its changes. */
  onOpen?: (path: string) => void;
}) {
  return (
    <div
      className="repository-files"
      onKeyDown={(event) => {
        if (event.key !== "Enter" || onOpen === undefined) return;
        const path = selected ?? changes[0]?.path;
        if (path === undefined) return;
        event.preventDefault();
        onOpen(path);
      }}
    >
      <SelectableList
        label={label}
        items={changes}
        getId={(change) => change.path}
        selectedId={selected}
        onSelect={onSelect}
        {...(onOpen === undefined ? {} : { onActivate: onOpen })}
        emptyContent={<span className="repository-empty">No changes</span>}
        renderItem={(change) => {
          const { letter, word } = kinds[change.kind];
          const [folder, name] = splitPath(change.path);
          return (
            <div
              className="repository-file"
              title={
                change.previous_path === null
                  ? `${word}: ${change.path}`
                  : `${word}: ${change.previous_path} → ${change.path}`
              }
            >
              <span className="repository-file-kind" data-kind={change.kind} aria-hidden="true">
                {letter}
              </span>
              <span className="ps-visually-hidden">{word}: </span>
              <span className="repository-file-name">{name}</span>
              {folder !== "" && (
                <span className="repository-caption repository-path-start">
                  <bdi>{folder}</bdi>
                </span>
              )}
            </div>
          );
        }}
      />
    </div>
  );
}

/** The folder and the last name of a `/`-separated path; a folder's own trailing `/` stays with its name. */
function splitPath(path: string): [folder: string, name: string] {
  const end = path.lastIndexOf("/", path.length - 2);
  return [path.slice(0, Math.max(end, 0)), path.slice(end + 1)];
}

/** The uncommitted files beside what changed in the selected one. Reads only. */
export function ChangesDialog({
  projectId,
  changes,
  initialPath,
  onClose,
}: {
  projectId: string;
  changes: readonly RepositoryChange[];
  initialPath: string;
  onClose: () => void;
}) {
  const [path, setPath] = useState(initialPath);
  return (
    <ModalDialog
      title="Uncommitted changes"
      onCancel={onClose}
      dismissOnOutsidePress
      className="repository-changes-dialog"
    >
      <div className="repository-changes-body">
        <ChangedFileList label="Changed files" changes={changes} selected={path} onSelect={setPath} />
        <FileChanges key={path} projectId={projectId} path={path} />
      </div>
    </ModalDialog>
  );
}

function FileChanges({ projectId, path }: { projectId: string; path: string }) {
  const [diff, setDiff] = useState<RepositoryChangeDiff | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    repositoryChangeDiff(projectId, path).then(
      (loaded) => {
        if (live) setDiff(loaded);
      },
      (error: unknown) => {
        if (live) setFailure(describeFailure(error));
      },
    );
    return () => {
      live = false;
    };
  }, [projectId, path]);
  const note = failure ?? diff?.note ?? null;
  return (
    <section className="repository-file-changes" aria-label={`Changes in ${path}`}>
      <header className="repository-file-path">{path}</header>
      {note !== null && (
        <p className="repository-reading" role="status">
          {note}
        </p>
      )}
      {diff?.hunks.map((hunk, index) => (
        <ProposalDiffBlock key={index} rows={hunk.rows} label={`Change ${String(index + 1)} in ${path}`} />
      ))}
    </section>
  );
}

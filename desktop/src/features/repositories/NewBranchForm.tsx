import type { RepositoryBranch } from "../../generated/bindings";
import { Button } from "../../components";
import { SourceBranchPicker } from "./SourceBranchPicker";

/**
 * The name of a new branch and the branch it starts from, shown in place of the branch list;
 * creating checks the new branch out.
 */
export function NewBranchForm({
  branches,
  source,
  onSourceChange,
  name,
  onNameChange,
  working,
  onCancel,
  onSubmit,
}: {
  branches: readonly RepositoryBranch[];
  /** The start point's reference. */
  source: string;
  onSourceChange: (reference: string) => void;
  name: string;
  onNameChange: (name: string) => void;
  working: boolean;
  onCancel: () => void;
  onSubmit: () => void;
}) {
  return (
    <form
      className="repository-new-branch"
      onSubmit={(event) => {
        event.preventDefault();
        if (name.trim() !== "") onSubmit();
      }}
    >
      <input
        type="text"
        className="repository-text-field"
        aria-label="New branch name"
        placeholder="New branch name"
        autoComplete="off"
        spellCheck={false}
        autoFocus
        value={name}
        disabled={working}
        onChange={(event) => {
          onNameChange(event.target.value);
        }}
      />
      <div className="repository-new-branch-source">
        <span>From</span>
        <SourceBranchPicker
          id="new-branch-source"
          branches={branches}
          reference={source}
          onChange={onSourceChange}
        />
      </div>
      <div className="dialog-actions">
        <Button disabled={working} onClick={onCancel}>
          Cancel
        </Button>
        <Button submit variant="prominent" disabled={working || name.trim() === ""}>
          Create and check out
        </Button>
      </div>
    </form>
  );
}

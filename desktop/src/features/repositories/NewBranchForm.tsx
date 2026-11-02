import type { RepositoryBranch } from "../../generated/bindings";
import { SourceBranchPicker } from "./SourceBranchPicker";

/** The form's id, for the popover's submit button, which sits in its footer row. */
export const newBranchFormId = "new-branch-form";

/**
 * The popover's one multi-step flow besides a worktree: a name and the branch it starts from,
 * shown in place of the list. Its Cancel and Create and check out buttons are the popover's footer
 * row, where Git's progress shows too; creating checks the new branch out.
 */
export function NewBranchForm({
  branches,
  source,
  onSourceChange,
  name,
  onNameChange,
  working,
  onSubmit,
}: {
  branches: readonly RepositoryBranch[];
  /** The start point's reference. */
  source: string;
  onSourceChange: (reference: string) => void;
  name: string;
  onNameChange: (name: string) => void;
  working: boolean;
  onSubmit: () => void;
}) {
  return (
    <form
      id={newBranchFormId}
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
    </form>
  );
}

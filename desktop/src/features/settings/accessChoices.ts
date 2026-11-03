import type { Access } from "../../generated/bindings";

/**
 * The three levels of agent access (SPEC-035 D1), in the order both menus offer them: the
 * composer's Access chip and Settings › Agent › Access. `title` is the entry's tooltip.
 */
export const accessChoices: ReadonlyArray<{ value: Access; label: string; title: string }> = [
  {
    value: "review_changes",
    label: "Review changes",
    title: "The agent edits a private copy. You accept or reject its proposal.",
  },
  {
    value: "edit_automatically",
    label: "Edit automatically",
    title: "The agent edits your files directly. You can undo its turn.",
  },
  {
    value: "full_access",
    label: "Full access",
    title:
      "As Edit automatically, and the agent may also run commands and write outside the project without asking.",
  },
];

/** The name of `access` as the menus show it. */
export function accessLabel(access: Access): string {
  return accessChoices.find((choice) => choice.value === access)?.label ?? access;
}

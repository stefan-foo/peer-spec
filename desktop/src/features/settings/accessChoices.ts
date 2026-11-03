import type { IconName } from "../../components";
import type { Access } from "../../generated/bindings";

/**
 * The three levels of agent access (SPEC-035 D1), in the order both menus offer them: the
 * composer's Access chip and Settings › Agent › Access. `title` is the entry's tooltip, `icon`
 * marks the level in both menus and the chip, and `short` is the chip's name when it has room.
 */
export const accessChoices: ReadonlyArray<{
  value: Access;
  label: string;
  short: string;
  icon: IconName;
  title: string;
}> = [
  {
    value: "review_changes",
    label: "Review changes",
    short: "Review",
    icon: "accessReview",
    title: "The agent edits a private copy. You accept or reject its proposal.",
  },
  {
    value: "edit_automatically",
    label: "Edit automatically",
    short: "Auto",
    icon: "accessEdit",
    title: "The agent edits your files directly. You can undo its turn.",
  },
  {
    value: "full_access",
    label: "Full access",
    short: "Full access",
    icon: "accessFull",
    title:
      "As Edit automatically, and the agent may also run commands and write outside the project without asking.",
  },
];

/** The level `access` names, as the menus and the chip show it. */
export function accessChoice(access: Access): (typeof accessChoices)[number] {
  const choice = accessChoices.find((candidate) => candidate.value === access);
  if (choice === undefined) throw new Error(`Unknown access level ${access}`);
  return choice;
}

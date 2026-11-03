import type { IconName } from "../../components";
import type { AgentMode, SpecificationChanges } from "../../generated/bindings";

/** One choice of the composer's Access menu and of Settings, with its icon and tooltip. */
interface AccessOption<V extends string> {
  value: V;
  label: string;
  icon: IconName;
  title: string;
}

/**
 * The modes (who answers the agent's requests outside its provider's rules), in the order the
 * composer's Access menu and Settings › Providers offer them. Whether a provider offers a mode is
 * the core's answer.
 */
export const modeChoices: ReadonlyArray<AccessOption<AgentMode>> = [
  {
    value: "ask",
    label: "Ask",
    icon: "approvalAsk",
    title: "The agent asks you before it acts outside its rules.",
  },
  {
    value: "auto_review",
    label: "Auto review",
    icon: "approvalAutoReview",
    title: "The provider’s own reviewer decides what the agent asks.",
  },
  {
    value: "full_access",
    label: "Full access",
    icon: "accessFull",
    title: "The agent runs commands and writes outside the project without asking.",
  },
];

/**
 * What happens to the agent's changes of a specification, in the order the Access menu and
 * Settings › Agent offer them.
 */
export const specificationChangesChoices: ReadonlyArray<AccessOption<SpecificationChanges>> = [
  {
    value: "review",
    label: "Review first",
    icon: "accessReview",
    title: "The agent edits a private copy. You accept or reject its proposal.",
  },
  {
    value: "apply_directly",
    label: "Apply directly",
    icon: "accessEdit",
    title: "The agent edits the specification directly. You can undo its turn.",
  },
];

function choiceOf<V extends string>(choices: ReadonlyArray<AccessOption<V>>, value: V): AccessOption<V> {
  const choice = choices.find((candidate) => candidate.value === value);
  if (choice === undefined) throw new Error(`Unknown access choice ${value}`);
  return choice;
}

/** The mode `mode` names, as the menus and the chip show it. */
export function modeChoice(mode: AgentMode): AccessOption<AgentMode> {
  return choiceOf(modeChoices, mode);
}

/** The specification changes `value` names, as the menus show them. */
export function specificationChangesChoice(value: SpecificationChanges): AccessOption<SpecificationChanges> {
  return choiceOf(specificationChangesChoices, value);
}

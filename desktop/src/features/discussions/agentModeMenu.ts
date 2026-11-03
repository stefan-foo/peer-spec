import type { MenuItemAction } from "../../components";
import { modeChoices } from "../editing/editingModel";
import type { EditingState } from "../editing/useEditing";

/**
 * The specification's agent mode as radio entries of a menu (SPEC-015 REQ-089.5, REQ-099.4): the
 * Discussions panel's ⋯ menu and the One session strip offer the same choices. The selected mode is
 * checked, with "After current work" while the core has not applied it yet, or "App default" when
 * it follows Settings. Choosing another mode asks the core, which applies it once work settles.
 */
export function agentModeActions(editing: EditingState): MenuItemAction[] {
  const { activity, busy, actions } = editing;
  return modeChoices.map((choice) => ({
    id: choice.value,
    label: choice.label,
    description: choice.description,
    checked: activity?.selected_mode === choice.value,
    disabled: activity === null || busy,
    detail:
      activity?.selected_mode !== choice.value
        ? undefined
        : activity.mode_change_pending
          ? "After current work"
          : activity.uses_app_default
            ? "App default"
            : undefined,
    onSelect: () => {
      if (activity === null || choice.value === activity.selected_mode) return;
      void actions?.selectMode(choice.value);
    },
  }));
}

import { createElement } from "react";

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

/**
 * The specification's "Auto-accept edits" in the same menu (SPEC-015, prototype `.smenu`): a switch
 * row whose second line says whether it follows the app default (Settings › Agent › Edits) or
 * overrides it, and, while it overrides, "Use app default" to follow it again. The core resolves the
 * effective value (`EditingActivity.automatically_apply_edits`); a change applies to edits admitted
 * afterwards.
 */
export function autoAcceptActions(editing: EditingState): MenuItemAction[] {
  const { activity, busy, actions } = editing;
  if (activity === null) return [];
  const effective = activity.automatically_apply_edits;
  const override = activity.automatically_apply_edits_override;
  const entries: MenuItemAction[] = [
    {
      id: "auto-accept",
      label: "Auto-accept edits",
      checked: effective,
      checkKind: "checkbox",
      separated: true,
      description:
        override === null ? `App default: ${effective ? "on" : "off"}` : "Overrides the app default",
      trailing: createElement(
        "span",
        { className: "ps-switch", "data-checked": effective, "aria-hidden": true },
        createElement("span", { className: "ps-switch-thumb" }),
      ),
      disabled: busy,
      keepOpen: true,
      onSelect: () => {
        void actions?.setAutoAccept(!effective);
      },
    },
  ];
  if (override !== null) {
    entries.push({
      id: "auto-accept-default",
      label: "Use app default",
      disabled: busy,
      onSelect: () => {
        void actions?.setAutoAccept(null);
      },
    });
  }
  return entries;
}

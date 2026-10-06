import { type KeyboardEvent, type ReactElement, useEffect, useId, useRef, useState } from "react";

import { Button, Icon, IconButton, PopUpButton, useReturnFocusOnClose } from "../../components";
import type { ConflictPolicy, EditingOptions } from "../../generated/bindings";
import { conflictChoices, conflictInfo } from "../settings/agentEdits";
import { SettingsRow } from "../settings/SettingsRow";
import type { EditingState } from "./useEditing";

import "../settings/settings.css";

/**
 * Activity settings (`agent.md` §3): the options this specification's future requests use, kept as
 * a draft until Save, so Cancel discards every change. "Use app default" saves no override and
 * closes. The conflict handling applies in every mode. The Single worker options are not offered
 * in the desktop app (decision 4); a save keeps their saved values. The core validates the options
 * and keeps queued requests on the choices they were submitted with.
 */
export function ActivityOptions({
  editing,
  onClose,
}: {
  editing: EditingState;
  onClose: () => void;
}): ReactElement | null {
  const { activity, actions, busy } = editing;
  const titleId = useId();
  const panel = useRef<HTMLDivElement>(null);
  const returnFocus = useReturnFocusOnClose();
  const saved = activity?.options ?? null;
  const [draft, setDraft] = useState<EditingOptions | null>(saved);
  // The draft follows the saved options while it has not been changed; a change in progress stays.
  const savedKey = saved === null ? null : JSON.stringify(saved);
  const [seen, setSeen] = useState(savedKey);
  if (savedKey !== seen) {
    if (saved !== null && (seen === null || JSON.stringify(draft) === seen)) setDraft(saved);
    setSeen(savedKey);
  }

  useEffect(() => {
    panel.current?.querySelector<HTMLElement>("select")?.focus();
  }, []);

  if (activity === null || draft === null) return null;

  const close = (): void => {
    returnFocus();
    onClose();
  };
  const save = (): void => {
    void actions?.saveOptions(draft).then((took) => {
      if (took) close();
    });
  };
  const useAppDefault = (): void => {
    void actions?.saveOptions(null).then((took) => {
      if (took) close();
    });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>): void => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    close();
  };

  return (
    <div
      ref={panel}
      className="activity-options"
      role="dialog"
      aria-labelledby={titleId}
      onKeyDown={onKeyDown}
    >
      <div className="activity-options-header">
        <h3 id={titleId} className="activity-options-title">
          Activity settings
        </h3>
        <IconButton
          variant="borderless"
          size="small"
          label="Close settings"
          icon={<Icon name="close" size={14} />}
          onClick={close}
        />
      </div>
      <div className="activity-options-source">
        <span className="activity-caption">
          {activity.uses_app_default ? "Using app default" : "Settings for this specification"}
        </span>
        {!activity.uses_app_default && (
          <Button size="small" variant="borderless" disabled={busy} onClick={useAppDefault}>
            Use app default
          </Button>
        )}
      </div>
      <SettingsRow label="Conflict handling" info={conflictInfo}>
        <PopUpButton<ConflictPolicy>
          label="Conflict handling"
          options={conflictChoices}
          value={draft.conflict_policy}
          disabled={busy}
          onChange={(policy) => {
            setDraft({ ...draft, conflict_policy: policy });
          }}
        />
      </SettingsRow>
      <hr className="activity-rule" />
      <div className="activity-options-footer">
        {busy && <span className="settings-spinner" role="status" aria-label="Saving" />}
        <span className="activity-pane-spacer" />
        <Button disabled={busy} onClick={close}>
          Cancel
        </Button>
        <Button variant="prominent" disabled={busy} onClick={save}>
          Save
        </Button>
      </div>
    </div>
  );
}

import { type ReactElement, useEffect } from "react";

import { InlineNotice, Switch, Tooltip } from "../../components";
import { shortDate, timeOfDay } from "../../components/localTime";
import type { UpdateStatus } from "../../generated/bindings";
import { GuardedButton } from "../settings/GuardedButton";
import { useSavedChoice } from "../settings/savedChoice";
import { SettingsRow } from "../settings/SettingsRow";
import { SettingsSection } from "../settings/SettingsSection";
import { UpdateInstallButton } from "./UpdateInstallButton";
import { UpdateNotes } from "./UpdateNotes";
import { UpdateStateNotices } from "./UpdateStateNotices";
import { checkNow, setAutomaticChecks } from "./updateActions";
import { carriedUpdate, useUpdateStatus } from "./updateStatusStore";
import { updateNotes, updateStateText, updatesUnavailableReason } from "./updateModel";
import { useUpdateAction } from "./useUpdateAction";

import "./updates.css";

const searchTerms = ["Updates", "Check now", "Install and restart", "Download", "Version"] as const;

function lastChecked(status: UpdateStatus): string | undefined {
  if (status.last_checked_at === null) return undefined;
  const instant = new Date(status.last_checked_at);
  return `Last checked ${shortDate(instant, new Date())}, ${timeOfDay(instant)}`;
}

/** The switch of automatic checks, saved at once; its tooltip says why a build cannot use it. */
function AutomaticChecksRow({ status, unavailable }: { status: UpdateStatus; unavailable: string | null }) {
  const label = "Check for updates automatically";
  const choice = useSavedChoice<boolean>(setAutomaticChecks);
  const { load } = choice;
  const stored = status.automatic_checks;
  useEffect(() => {
    if (stored !== null) load(stored);
  }, [stored, load]);
  const control = (
    <Switch
      label={label}
      checked={choice.value === true}
      disabled={choice.busy || unavailable !== null}
      onChange={choice.choose}
    />
  );
  return (
    <SettingsRow label={label} status={choice.status} onRetry={choice.retry}>
      {unavailable === null ? (
        control
      ) : (
        <Tooltip<HTMLSpanElement> label={unavailable}>
          {({ ref, describedBy }) => (
            <span ref={ref} aria-describedby={describedBy}>
              {control}
            </span>
          )}
        </Tooltip>
      )}
    </SettingsRow>
  );
}

/**
 * Settings → About → Updates (SPEC-013 D9): the updater's state in one line, Check now, the
 * automatic-check switch, and for an update its notes and Install and restart (Download where the
 * build cannot install itself). The host owns the state; nothing here starts a check by itself.
 * Where the host reports no status (a plain browser during development) the section is not shown.
 */
export function UpdatesSection(): ReactElement | null {
  const status = useUpdateStatus();
  const action = useUpdateAction();
  if (status === null) return null;

  const unavailable = updatesUnavailableReason(status);
  const update = carriedUpdate(status);
  const state = status.state;
  const notes = update === null ? null : updateNotes(update);
  const working = state.kind === "checking" || state.kind === "downloading" || state.kind === "installing";
  return (
    <SettingsSection title="Updates">
      <SettingsRow
        label={updateStateText(status)}
        description={lastChecked(status)}
        searchTerms={searchTerms}
      >
        <GuardedButton
          refusal={unavailable}
          disabled={working || action.busy}
          onClick={() => {
            action.run(checkNow);
          }}
        >
          Check now
        </GuardedButton>
        {update !== null && <UpdateInstallButton status={status} action={action} />}
      </SettingsRow>
      <UpdateStateNotices state={state} />
      {action.failure !== null && <InlineNotice>{action.failure}</InlineNotice>}
      {notes !== null && (
        <details className="settings-details">
          <summary>Release notes</summary>
          <UpdateNotes notes={notes} />
        </details>
      )}
      <AutomaticChecksRow status={status} unavailable={unavailable} />
    </SettingsSection>
  );
}

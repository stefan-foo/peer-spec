import type { ReactElement } from "react";

import { SettingsPage } from "./SettingsPage";

/**
 * A page whose settings are not available yet. It says so in one calm sentence and offers no
 * controls, so nothing pretends to work.
 */
export function PendingSettings({ title, text }: { title: string; text: string }): ReactElement {
  return (
    <SettingsPage title={title}>
      <p className="settings-lead">{text}</p>
    </SettingsPage>
  );
}

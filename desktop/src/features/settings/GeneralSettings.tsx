import type { ReactElement } from "react";

import type { AppearanceModel } from "../../theme/useAppearance";
import { AppearanceSettings } from "./AppearanceSettings";
import { CollaborationSettings } from "./CollaborationSettings";
import { DiscussionTabsSettings } from "./DiscussionTabsSettings";
import { SettingsPage } from "./SettingsPage";

/** The General page: how Peer Spec looks and how discussion tabs behave. */
export function GeneralSettings({ appearance }: { appearance: AppearanceModel }): ReactElement {
  return (
    <SettingsPage title="General">
      <AppearanceSettings appearance={appearance} />
      <hr className="settings-rule" />
      <DiscussionTabsSettings />
      <hr className="settings-rule" />
      <CollaborationSettings />
    </SettingsPage>
  );
}

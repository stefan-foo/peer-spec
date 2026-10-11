import type { ReactElement } from "react";

import type { AppearanceModel } from "../../theme/useAppearance";
import { AppearanceSettings } from "./AppearanceSettings";
import { CollaborationSettings } from "./CollaborationSettings";
import { ReadingSettings } from "./ReadingSettings";
import { SettingsPage } from "./SettingsPage";

/** The General page: how Peer Spec looks and reads, and collaboration. */
export function GeneralSettings({ appearance }: { appearance: AppearanceModel }): ReactElement {
  return (
    <SettingsPage title="General">
      <AppearanceSettings appearance={appearance} />
      <hr className="settings-rule" />
      <ReadingSettings />
      <hr className="settings-rule" />
      <CollaborationSettings />
    </SettingsPage>
  );
}

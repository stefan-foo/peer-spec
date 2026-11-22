import type { ReactElement } from "react";

import type { AppearanceModel } from "../../theme/useAppearance";
import { AppearanceSettings } from "./AppearanceSettings";
import { CollaborationSettings } from "./CollaborationSettings";
import { DictationSettings } from "./DictationSettings";
import { ExternalEditorSettings } from "./ExternalEditorSettings";
import { ReadingSettings } from "./ReadingSettings";
import { SettingsPage } from "./SettingsPage";

/** The General page: how Peer Spec looks and reads, which editor opens files, and collaboration. */
export function GeneralSettings({ appearance }: { appearance: AppearanceModel }): ReactElement {
  return (
    <SettingsPage title="General">
      <AppearanceSettings appearance={appearance} />
      <ReadingSettings />
      <DictationSettings />
      <ExternalEditorSettings />
      <CollaborationSettings />
    </SettingsPage>
  );
}

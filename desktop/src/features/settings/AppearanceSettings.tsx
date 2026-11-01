import { InlineNotice, SegmentedControl } from "../../components";
import { type AppearancePreference, appearanceOptions } from "../../theme/appearance";
import type { AppearanceModel } from "../../theme/useAppearance";
import { SettingsRow } from "./SettingsRow";
import { SettingsSection } from "./SettingsSection";

/** General's appearance choice, using the same compact form grid and segmented control as the prototype. */
export function AppearanceSettings({ appearance }: { appearance: AppearanceModel }) {
  return (
    <SettingsSection title="Appearance" description="Match the system, or always use a light or dark theme.">
      <SettingsRow
        label="Theme"
        searchTerms={["Appearance", ...appearanceOptions.map((option) => option.label)]}
        status={appearance.saved ? { kind: "saved" } : { kind: "idle" }}
      >
        <SegmentedControl<AppearancePreference>
          label="Appearance"
          segments={appearanceOptions}
          value={appearance.preference}
          onChange={appearance.setPreference}
        />
      </SettingsRow>
      {appearance.failure !== null && <InlineNotice>{appearance.failure}</InlineNotice>}
    </SettingsSection>
  );
}

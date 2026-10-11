import { InlineNotice, SegmentedControl } from "../../components";
import { type AppearancePreference, appearanceOptions } from "../../theme/appearance";
import type { AppearanceModel } from "../../theme/useAppearance";
import { SettingsRow } from "./SettingsRow";

/** General's appearance choice, using the same compact form grid and segmented control as the prototype. */
export function AppearanceSettings({ appearance }: { appearance: AppearanceModel }) {
  return (
    <>
      <div className="settings-heading">
        <h3>Appearance</h3>
      </div>
      <SettingsRow
        label="Theme"
        searchTerms={["Appearance", ...appearanceOptions.map((option) => option.label)]}
      >
        <SegmentedControl<AppearancePreference>
          label="Appearance"
          segments={appearanceOptions}
          value={appearance.preference}
          onChange={appearance.setPreference}
        />
      </SettingsRow>
      {appearance.failure !== null && <InlineNotice>{appearance.failure}</InlineNotice>}
    </>
  );
}

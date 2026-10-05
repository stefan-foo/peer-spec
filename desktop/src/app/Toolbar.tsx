import { type AppearancePreference, appearanceOptions, parseAppearancePreference } from "../theme/appearance";

interface ToolbarProps {
  appearance: AppearancePreference;
  onAppearanceChange: (preference: AppearancePreference) => void;
  sidebarVisible: boolean;
  onToggleSidebar: () => void;
}

/** Window toolbar. The appearance control moves to Settings with T2.7. */
export function Toolbar({ appearance, onAppearanceChange, sidebarVisible, onToggleSidebar }: ToolbarProps) {
  return (
    <header className="toolbar" role="toolbar" aria-label="Main toolbar">
      <button
        type="button"
        className="toolbar-button"
        aria-pressed={sidebarVisible}
        onClick={onToggleSidebar}
      >
        {sidebarVisible ? "Hide sidebar" : "Show sidebar"}
      </button>
      <span className="toolbar-title">Peer Spec</span>
      <label className="toolbar-field">
        <span>Appearance</span>
        <select
          value={appearance}
          onChange={(event) => {
            const preference = parseAppearancePreference(event.target.value);
            if (preference !== undefined) {
              onAppearanceChange(preference);
            }
          }}
        >
          {appearanceOptions.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </label>
    </header>
  );
}

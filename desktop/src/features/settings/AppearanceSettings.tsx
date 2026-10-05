import { Icon, InlineNotice } from "../../components";
import { type AppearancePreference, appearanceOptions } from "../../theme/appearance";
import type { AppearanceModel } from "../../theme/useAppearance";

/** A small workbench illustration; fixed colors depict each choice independently of the theme. */
function AppearancePreview({ choice }: { choice: AppearancePreference }) {
  const window = (theme: "light" | "dark") => (
    <div className="appearance-window" data-preview={theme}>
      <div className="appearance-window-bar" />
      <div className="appearance-window-body">
        <div className="appearance-window-sidebar" />
        <div className="appearance-window-page">
          <span />
          <span />
          <span />
        </div>
      </div>
    </div>
  );
  if (choice === "system") {
    return (
      <div className="appearance-preview appearance-preview-split" aria-hidden="true">
        {window("light")}
        <div className="appearance-preview-dark-half">{window("dark")}</div>
      </div>
    );
  }
  return (
    <div className="appearance-preview" aria-hidden="true">
      {window(choice)}
    </div>
  );
}

/** The Appearance pane: System, Light and Dark as preview cards, like the native Settings. */
export function AppearanceSettings({ appearance }: { appearance: AppearanceModel }) {
  return (
    <div className="settings-pane-body">
      <p className="settings-lead">Choose how Peer Spec looks.</p>
      <div className="appearance-choices" role="radiogroup" aria-label="Appearance">
        {appearanceOptions.map((option) => {
          const selected = appearance.preference === option.value;
          return (
            <button
              key={option.value}
              type="button"
              role="radio"
              aria-checked={selected}
              className="appearance-choice"
              data-selected={selected}
              onClick={() => {
                appearance.setPreference(option.value);
              }}
            >
              <span className="appearance-card">
                <AppearancePreview choice={option.value} />
              </span>
              <span className="appearance-label">
                <Icon name={selected ? "selected" : "unselected"} size={14} filled={selected} />
                {option.label}
              </span>
            </button>
          );
        })}
      </div>
      <hr className="settings-rule" />
      <p className="settings-note">
        <Icon name="desktop" size={14} />
        System follows your computer&apos;s appearance automatically.
      </p>
      {appearance.failure !== null && <InlineNotice>{appearance.failure}</InlineNotice>}
    </div>
  );
}

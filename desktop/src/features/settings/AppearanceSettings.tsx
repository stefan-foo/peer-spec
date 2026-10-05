import { type KeyboardEvent, useRef } from "react";

import { Icon, InlineNotice, nextIndexForKey } from "../../components";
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

/**
 * The Appearance section of General: System, Light and Dark as preview cards, like the native
 * Settings. The cards are one radio group: the selected card is the one tab stop and the arrow
 * keys, Home and End move and select, as in the segmented control.
 */
export function AppearanceSettings({ appearance }: { appearance: AppearanceModel }) {
  const groupRef = useRef<HTMLDivElement>(null);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    const current = appearanceOptions.findIndex((option) => option.value === appearance.preference);
    const next = nextIndexForKey(event.key, current, appearanceOptions.length, { axes: "both", wrap: true });
    const target = next === undefined ? undefined : appearanceOptions[next];
    if (next === undefined || target === undefined) return;
    event.preventDefault();
    appearance.setPreference(target.value);
    // The newly selected radio takes focus.
    groupRef.current?.querySelectorAll<HTMLElement>("[role='radio']")[next]?.focus();
  };

  return (
    <>
      <div className="settings-heading">
        <h3>Appearance</h3>
      </div>
      <p className="settings-lead">Choose how Peer Spec looks.</p>
      <div
        ref={groupRef}
        className="appearance-choices"
        role="radiogroup"
        aria-label="Appearance"
        onKeyDown={handleKeyDown}
      >
        {appearanceOptions.map((option) => {
          const selected = appearance.preference === option.value;
          return (
            <button
              key={option.value}
              type="button"
              role="radio"
              aria-checked={selected}
              tabIndex={selected ? 0 : -1}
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
      <p className="settings-note">
        <Icon name="desktop" size={14} />
        System follows your computer&apos;s appearance automatically.
      </p>
      {appearance.failure !== null && <InlineNotice>{appearance.failure}</InlineNotice>}
    </>
  );
}

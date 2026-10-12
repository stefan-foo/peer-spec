import { useState } from "react";

import { Icon, type IconName, MenuButton } from "../components";
import { type AppearancePreference, appearanceOptions } from "../theme/appearance";
import type { AppearanceModel } from "../theme/useAppearance";

/** The button's glyph for each preference: a desktop follows the system, else a sun or a moon. */
const preferenceIcons: Readonly<Record<AppearancePreference, IconName>> = {
  system: "desktop",
  light: "lightTheme",
  dark: "darkTheme",
};

/**
 * The theme control of the navigator's footer, next to the branch: a menu button with the three
 * appearance choices (System, Light, Dark), the current one checked and drawn on the button. It is
 * the same saved preference as Settings › General › Theme, so a choice here applies at once and is
 * saved there.
 */
export function ThemeMenu({ appearance }: { appearance: AppearanceModel }) {
  const [open, setOpen] = useState(false);
  return (
    <MenuButton
      label="Theme"
      icon={<Icon name={preferenceIcons[appearance.preference]} />}
      variant="toolbar"
      size="regular"
      align="start"
      open={open}
      onOpenChange={setOpen}
      actions={appearanceOptions.map((option) => ({
        label: option.label,
        checked: appearance.preference === option.value,
        onSelect: () => {
          appearance.setPreference(option.value);
        },
      }))}
    />
  );
}

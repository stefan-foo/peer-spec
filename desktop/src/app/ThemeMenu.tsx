import { useState } from "react";

import { Icon, MenuButton } from "../components";
import { appearanceOptions } from "../theme/appearance";
import type { AppearanceModel } from "../theme/useAppearance";

/**
 * The theme control of the navigator's footer, next to the branch: a menu button with the three
 * appearance choices (System, Light, Dark), the current one checked. It is the same saved
 * preference as Settings › General › Theme, so a choice here applies at once and is saved there.
 */
export function ThemeMenu({ appearance }: { appearance: AppearanceModel }) {
  const [open, setOpen] = useState(false);
  return (
    <MenuButton
      label="Theme"
      icon={<Icon name="appearance" />}
      size="small"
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

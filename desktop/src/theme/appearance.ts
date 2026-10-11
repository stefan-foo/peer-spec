/**
 * Appearance selection: the user's preference (light, dark or follow the system) and the theme it
 * resolves to. The resolved theme is written to the root element as `data-theme`, which selects
 * the palette in tokens.css.
 *
 * The preference is presentation state of this window only until settings persistence lands
 * (T2.7); it is not stored.
 */

/** What the user chose. */
export type AppearancePreference = "system" | "light" | "dark";

/** The palette in effect. */
export type Theme = "light" | "dark";

/** Preferences in menu order, with their sentence-case labels. */
export const appearanceOptions: ReadonlyArray<{ value: AppearancePreference; label: string }> = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

/** The theme for `preference`, given whether the system currently prefers a dark appearance. */
export function resolveTheme(preference: AppearancePreference, systemPrefersDark: boolean): Theme {
  switch (preference) {
    case "light":
      return "light";
    case "dark":
      return "dark";
    case "system":
      return systemPrefersDark ? "dark" : "light";
  }
}

/**
 * Parses a preference value from a control. Returns `undefined` for anything that is not a known
 * preference, so the caller keeps its current preference instead of silently switching.
 */
export function parseAppearancePreference(value: string): AppearancePreference | undefined {
  return appearanceOptions.find((option) => option.value === value)?.value;
}

export const darkSchemeQuery = "(prefers-color-scheme: dark)";

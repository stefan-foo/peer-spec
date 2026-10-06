import type { AppearanceModel } from "../theme/useAppearance";
import { useSettingsChanged } from "./useSettingsChanged";

/**
 * Reads the appearance again when another window saved it. It shows nothing and needs the window's
 * `WorkbenchDataProvider`.
 */
export function AppearanceSync({ appearance }: { appearance: AppearanceModel }): null {
  useSettingsChanged("Presentation", appearance.reload);
  return null;
}

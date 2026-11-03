import type { PageExportAction } from "../../app/usePageExport";
import type { MenuAction, MenuItemAction } from "../../components";
import type { DesignExport } from "./DesignMode";

/** An Export entry: disabled with the reason as its tooltip while it cannot run. */
function exportEntry(label: string, action: PageExportAction): MenuItemAction {
  return { label, disabled: action.disabled, title: action.unavailable ?? undefined, onSelect: action.onSelect };
}

/**
 * The Export submenu (PNG…, PDF… and Print…, SPEC-034 D9) over the actions the shown design registers
 * with design mode, for the Design menu and for the design bar's "…" menu in full screen.
 */
export function exportSubmenu(designExport: DesignExport): MenuAction {
  return {
    label: "Export",
    submenu: [
      exportEntry("PNG…", designExport.png),
      exportEntry("PDF…", designExport.pdf),
      exportEntry("Print…", designExport.print),
    ],
  };
}

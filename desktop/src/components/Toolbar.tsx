import type { ReactElement, ReactNode } from "react";

import "./Toolbar.css";

/** Props of {@link Toolbar}. */
export interface ToolbarProps {
  /** The accessible name, for example "Workbench". */
  label: string;
  children: ReactNode;
}

/**
 * The window toolbar: a 52 px bar with the title at the start and groups of controls. Compose it
 * from {@link ToolbarGroup}, {@link ToolbarTitle} and {@link ToolbarSpacer}. Its controls are ordinary
 * tab stops, in reading order.
 */
export function Toolbar({ label, children }: ToolbarProps): ReactElement {
  return (
    <div className="ps-toolbar" role="toolbar" aria-label={label}>
      {children}
    </div>
  );
}

/** Controls that belong together, spaced 8 px apart. */
export function ToolbarGroup({ children }: { children: ReactNode }): ReactElement {
  return (
    <div className="ps-toolbar-group" role="group">
      {children}
    </div>
  );
}

/** The window or location title in headline weight; long text truncates in the middle of the bar. */
export function ToolbarTitle({ children }: { children: ReactNode }): ReactElement {
  return <div className="ps-toolbar-title">{children}</div>;
}

/** Pushes the following groups to the end of the toolbar. */
export function ToolbarSpacer(): ReactElement {
  return <div className="ps-toolbar-spacer" aria-hidden="true" />;
}

import type { ReactElement, ReactNode } from "react";

/** Props of {@link SettingsPage}. */
export interface SettingsPageProps {
  /** The page's name, for the scrolling region's accessible name. */
  title: string;
  /** The page needs the wider fluid column (Providers: a list beside its details) instead of 720 px. */
  wide?: boolean;
  /** A footer pinned below the scrolling content, such as `DraftFooter`. */
  footer?: ReactNode;
  children: ReactNode;
}

/**
 * The frame of one Settings page: its content scrolls inside the panel (the panel never grows past
 * the window or clips), and an optional footer stays in view. The scrolling region is focusable so
 * keyboard users can scroll a page that has no controls to tab to. A page is 720 px at most, or,
 * when `wide`, as wide as its content needs up to 1040 px (REQ-141.2).
 */
export function SettingsPage({ title, wide = false, footer, children }: SettingsPageProps): ReactElement {
  return (
    <>
      <div className="settings-page-scroll" role="region" aria-label={title} tabIndex={0}>
        <div className="settings-pane-body" data-wide={wide || undefined}>
          {children}
        </div>
      </div>
      {footer}
    </>
  );
}

import { type ReactElement, type ReactNode, useId } from "react";

import { InfoButton } from "../../components";

/** Props of {@link SettingsSection}. */
export interface SettingsSectionProps {
  /** The section's heading, in sentence case. */
  title: string;
  /** One muted line under the heading that says what the section holds. */
  description?: string;
  /** Longer explanation behind a small info icon, for the cases one line cannot carry. */
  info?: { title: string; details: string };
  /** Controls at the end of the heading line, such as Refresh models. */
  actions?: ReactNode;
  /** The section's rows, tables and notices; a section may be its heading and description alone. */
  children?: ReactNode;
}

/**
 * One section of a Settings page (VS Code's layout, SPEC-015 proposal 6.6): the heading, one muted
 * line of description, then the section's rows, tables and notices. Sections of a page are spaced
 * apart by the page (`.settings-pane-body`), so a page needs no rules between them.
 */
export function SettingsSection({
  title,
  description,
  info,
  actions,
  children,
}: SettingsSectionProps): ReactElement {
  const headingId = useId();
  return (
    <section className="settings-section" aria-labelledby={headingId}>
      <div className="settings-section-header">
        <h3 id={headingId}>{title}</h3>
        {info !== undefined && <InfoButton title={info.title} details={info.details} />}
        <span className="settings-spacer" />
        {actions}
      </div>
      {description !== undefined && <p className="settings-section-description">{description}</p>}
      {children}
    </section>
  );
}

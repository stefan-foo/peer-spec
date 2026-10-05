import { useEffect, useId, useRef, useState } from "react";

import { Icon, IconButton, type IconName, SelectableList } from "../../components";
import type { HostState } from "../../ipc/appInfo";
import type { AppearanceModel } from "../../theme/useAppearance";
import { AboutSettings } from "./AboutSettings";
import { AppearanceSettings } from "./AppearanceSettings";
import { StorageSettings } from "./StorageSettings";

import "./settings.css";

type SectionId = "appearance" | "storage" | "about";

const sections: ReadonlyArray<{ id: SectionId; title: string; icon: IconName }> = [
  { id: "appearance", title: "Appearance", icon: "appearance" },
  { id: "storage", title: "Storage", icon: "storage" },
  { id: "about", title: "About", icon: "information" },
];

interface SettingsDialogProps {
  appearance: AppearanceModel;
  host: HostState;
  onClose: () => void;
}

/**
 * Settings as an in-window modal panel (720 x 480, left navigation 175 wide, content padding 24),
 * after the native Settings window. Agent and provider sections arrive with their features.
 */
export function SettingsDialog({ appearance, host, onClose }: SettingsDialogProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [section, setSection] = useState<SectionId>("appearance");

  useEffect(() => {
    const dialog = dialogRef.current;
    if (dialog !== null && !dialog.open) {
      dialog.showModal();
    }
    return () => {
      dialog?.close();
    };
  }, []);

  const current = sections.find((candidate) => candidate.id === section) ?? sections[0];

  return (
    <dialog
      ref={dialogRef}
      className="settings-dialog"
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <nav className="settings-nav" aria-label="Settings sections">
        <SelectableList
          label="Settings sections"
          items={sections}
          getId={(item) => item.id}
          selectedId={section}
          onSelect={(id) => {
            setSection(id as SectionId);
          }}
          renderItem={(item) => (
            <span className="settings-nav-row">
              <Icon name={item.icon} size={14} />
              {item.title}
            </span>
          )}
        />
      </nav>
      <section className="settings-content">
        <header className="settings-header">
          <h2 id={titleId}>{current?.title}</h2>
          <IconButton label="Close settings" icon={<Icon name="close" />} onClick={onClose} />
        </header>
        {section === "appearance" && <AppearanceSettings appearance={appearance} />}
        {section === "storage" && (
          <StorageSettings dataDirectory={host.kind === "ready" ? host.info.data_directory : null} />
        )}
        {section === "about" && <AboutSettings host={host} />}
      </section>
    </dialog>
  );
}

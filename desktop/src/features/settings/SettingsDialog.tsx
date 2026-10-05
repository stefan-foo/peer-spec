import { type ReactElement, useId, useRef, useState } from "react";

import { Icon, IconButton, type IconName, SelectableList, useModalDialog } from "../../components";
import type { HostState } from "../../ipc/appInfo";
import type { AppearanceModel } from "../../theme/useAppearance";
import { AboutSettings } from "./AboutSettings";
import { useDirtyGuard } from "./DirtyGuard";
import { DraftRegistryContext, useDraftRegistry } from "./drafts";
import { GeneralSettings } from "./GeneralSettings";
import { PendingSettings } from "./PendingSettings";
import { StorageSettings } from "./StorageSettings";

import "./settings.css";

/** What a page needs from the application. */
interface PageContext {
  appearance: AppearanceModel;
  host: HostState;
}

interface PageDefinition {
  id: string;
  title: string;
  icon: IconName;
  /** Draws a separator above this page in the navigation. */
  startsGroup?: boolean;
  content: (context: PageContext) => ReactElement;
}

/**
 * A page that is not built yet: one calm sentence that states what is true, no controls. The
 * sentence goes away with the page's real content.
 */
function pending(title: string, text: string): PageDefinition["content"] {
  return () => <PendingSettings title={title} text={text} />;
}

/** The pages in navigation order: General, then the agent pages, then storage and About. */
const pages: ReadonlyArray<PageDefinition> = [
  {
    id: "general",
    title: "General",
    icon: "settings",
    content: ({ appearance }) => <GeneralSettings appearance={appearance} />,
  },
  {
    id: "agent",
    title: "Agent",
    icon: "agent",
    startsGroup: true,
    content: pending("Agent", "Agent settings appear here when the agent is set up on this computer."),
  },
  {
    id: "agent-edits",
    title: "Agent edits",
    icon: "rename",
    content: pending(
      "Agent edits",
      "Settings for agent edits appear here when the agent is set up on this computer.",
    ),
  },
  {
    id: "agent-safety",
    title: "Agent safety",
    icon: "archive",
    content: pending(
      "Agent safety",
      "Agent safety settings appear here when the agent is set up on this computer.",
    ),
  },
  {
    id: "prompts",
    title: "Prompts",
    icon: "inlineDiscussion",
    content: pending("Prompts", "Prompt settings appear here when the agent is set up on this computer."),
  },
  {
    id: "storage",
    title: "Storage and diagnostics",
    icon: "storage",
    startsGroup: true,
    content: ({ host }) => (
      <StorageSettings dataDirectory={host.kind === "ready" ? host.info.data_directory : null} />
    ),
  },
  { id: "about", title: "About", icon: "information", content: ({ host }) => <AboutSettings host={host} /> },
];

interface SettingsDialogProps {
  appearance: AppearanceModel;
  host: HostState;
  onClose: () => void;
}

/**
 * Settings as an in-window modal panel: 720 x 560, never taller than the window minus 48, so the
 * page content scrolls inside the panel instead of clipping; left navigation 175 wide, content
 * padding 24. Choice controls save when they change (`SettingsRow`); a page with a text draft
 * registers it with the dialog, stays mounted while the draft is unsaved, shows a dot in the
 * navigation, and closing the dialog then asks to Save, Discard or Cancel.
 */
export function SettingsDialog({ appearance, host, onClose }: SettingsDialogProps): ReactElement {
  const titleId = useId();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [pageId, setPageId] = useState("general");
  const registry = useDraftRegistry();
  const guard = useDirtyGuard(registry, onClose, setPageId);
  useModalDialog(dialogRef);

  const current = pages.find((candidate) => candidate.id === pageId) ?? pages[0];

  return (
    <dialog
      ref={dialogRef}
      className="modal-sheet settings-dialog"
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        guard.requestClose();
      }}
    >
      <nav className="settings-nav" aria-label="Settings pages">
        <SelectableList
          label="Settings pages"
          items={pages}
          getId={(item) => item.id}
          selectedId={pageId}
          startsGroup={(item) => item.startsGroup === true}
          onSelect={setPageId}
          renderItem={(item) => (
            <span className="settings-nav-row">
              <Icon name={item.icon} size={14} />
              <span className="settings-nav-title">{item.title}</span>
              {registry.dirtyIds.has(item.id) && (
                <span className="settings-dirty-dot" role="img" aria-label="Unsaved changes" />
              )}
            </span>
          )}
        />
      </nav>
      <section className="settings-content">
        <header className="settings-header">
          <h2 id={titleId}>{current?.title}</h2>
          <IconButton label="Close settings" icon={<Icon name="close" />} onClick={guard.requestClose} />
        </header>
        <DraftRegistryContext value={registry}>
          {pages.map((page) => {
            // A page with an unsaved draft stays mounted while another page is shown.
            const shown = page.id === pageId;
            return shown || registry.dirtyIds.has(page.id) ? (
              <div key={page.id} className="settings-page" hidden={!shown}>
                {page.content({ appearance, host })}
              </div>
            ) : null;
          })}
        </DraftRegistryContext>
      </section>
      {guard.question}
    </dialog>
  );
}

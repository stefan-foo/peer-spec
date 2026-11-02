import { type ReactElement, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { dragRegion } from "../../app/TitleBar";
import { WindowControls } from "../../app/WindowControls";
import { windowChromeFor } from "../../app/windowChrome";
import { Icon, IconButton, SelectableList } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import type { HostState } from "../../ipc/appInfo";
import { currentPlatform } from "../../theme/platform";
import type { AppearanceModel } from "../../theme/useAppearance";
import { AboutSettings } from "./AboutSettings";
import { AgentPage } from "./AgentPage";
import { useDirtyGuard } from "./DirtyGuard";
import { DraftRegistryContext, useDraftRegistry } from "./drafts";
import { ExtensionsSettings, extensionsSearchTerms } from "./ExtensionsSettings";
import { GeneralSettings } from "./GeneralSettings";
import { ModelsPage, modelsPageSearchTerms } from "./ModelsPage";
import { PromptsSettings } from "./PromptsSettings";
import { ProvidersPage, providersSearchTerms } from "./ProvidersPage";
import { SettingsSearchContext, matchesQuery, normalizedQuery, sectionMatches } from "./settingsSearch";
import { StorageSettings } from "./StorageSettings";

import "./settings.css";

const chrome = windowChromeFor(currentPlatform);

/** What a section needs from the application. */
interface SectionContext {
  appearance: AppearanceModel;
  host: HostState;
  /** Shows the Providers page with that provider selected. */
  openProvider: (provider: ProviderKind) => void;
  /** The provider the Providers page is asked to select; a new object for each ask. */
  providerRequest: ProviderRequest | undefined;
}

/** A request to show one provider's row on the Providers page. */
export interface ProviderRequest {
  provider: ProviderKind;
}

interface SectionDefinition {
  id: string;
  title: string;
  /** Draws a separator above this section in the list. */
  startsGroup?: boolean;
  /** Listed indented under the section before it, for a page that belongs to that section. */
  nested?: boolean;
  /** The names of its settings, which the search matches besides the title. */
  names: readonly string[];
  content: (context: SectionContext) => ReactElement;
}

/** The sections in list order (REQ-094.2, SPEC-021 D1). */
const sections: ReadonlyArray<SectionDefinition> = [
  {
    id: "general",
    title: "General",
    names: [
      "Appearance",
      "Theme",
      "System",
      "Light",
      "Dark",
      "Reading",
      "Font",
      "Size",
      "Line width",
      "Discussion width",
      "Custom width",
      "Line spacing",
      "Connect open discussion to its passage",
      "Collaboration",
      "Enable collaboration",
      "Your name",
    ],
    content: ({ appearance }) => <GeneralSettings appearance={appearance} />,
  },
  {
    id: "providers",
    title: "Providers",
    startsGroup: true,
    names: providersSearchTerms,
    content: ({ providerRequest }) => <ProvidersPage request={providerRequest} />,
  },
  {
    id: "models",
    title: "Models",
    names: modelsPageSearchTerms,
    content: ({ openProvider }) => <ModelsPage onOpenProvider={openProvider} />,
  },
  {
    id: "agent",
    title: "Agent",
    names: [
      "Edits",
      "Auto-accept edits",
      "Conflict handling",
      "Agent mode for new specifications",
      "One session",
      "Other people",
      "Let others talk to my agent",
      "Ask me each time",
      "Without asking",
    ],
    content: () => <AgentPage />,
  },
  {
    id: "prompts",
    title: "Prompts",
    nested: true,
    names: [
      "Comment prompts",
      "/ask messages",
      "Messages to your agent",
      "Steer",
      "Prompt refiner instructions",
    ],
    content: () => <PromptsSettings />,
  },
  {
    id: "extensions",
    title: "Extensions",
    startsGroup: true,
    names: extensionsSearchTerms,
    content: () => <ExtensionsSettings />,
  },
  {
    id: "storage",
    title: "Storage and diagnostics",
    names: [
      "Local storage",
      "Local history",
      "Clear history",
      "Diagnostics",
      "Debug diagnostics",
      "Diagnostics bundle",
      "Export",
    ],
    content: ({ host }) => (
      <StorageSettings dataDirectory={host.kind === "ready" ? host.info.data_directory : null} />
    ),
  },
  {
    id: "about",
    title: "About",
    names: [
      "Version",
      "Updates",
      "Check now",
      "Check for updates automatically",
      "Install and restart",
      "What Peer Spec connects to",
      "Network",
    ],
    content: ({ host }) => <AboutSettings host={host} />,
  },
];

/** Whether an Escape press belongs to a dialog or an open menu rather than to leaving Settings. */
function escapeBelongsToOverlay(event: KeyboardEvent): boolean {
  if (event.defaultPrevented) return true;
  if (event.target instanceof Element && event.target.closest("dialog") !== null) return true;
  return document.querySelector("[role='menu']") !== null;
}

/** Props of {@link SettingsView}. */
export interface SettingsViewProps {
  appearance: AppearanceModel;
  host: HostState;
  onClose: () => void;
}

/**
 * Settings as a full-window view above the mounted workspace (D5, DD-09), with its own title bar
 * (Back, the title, the window buttons), a section list with a search field, and the chosen section
 * to the right. The workspace stays loaded underneath and returns as it was. Choice controls save
 * when they change (`SettingsRow`); a page with a text draft registers it with the view, stays
 * mounted while the draft is unsaved and shows a dot in the list, and leaving with Back or Escape
 * then asks to Save, Discard or Cancel. Escape first clears a search. The search lists the sections
 * whose title or settings match and hides the rows of a section that do not.
 */
export function SettingsView({ appearance, host, onClose }: SettingsViewProps): ReactElement {
  const titleId = useId();
  const viewRef = useRef<HTMLDivElement>(null);
  const [pageId, setPageId] = useState("general");
  const [search, setSearch] = useState("");
  const [providerRequest, setProviderRequest] = useState<ProviderRequest | undefined>(undefined);
  const registry = useDraftRegistry();
  const guard = useDirtyGuard(registry, onClose, (failedPageId) => {
    setSearch("");
    setPageId(failedPageId);
  });
  const query = normalizedQuery(search);
  const openProvider = (provider: ProviderKind): void => {
    setSearch("");
    setPageId("providers");
    setProviderRequest({ provider });
  };

  const listed = useMemo(
    () => sections.filter((section) => sectionMatches(query, section.title, section.names)),
    [query],
  );
  const current = listed.find((section) => section.id === pageId) ?? listed[0];

  // Capture focus before making the workspace inert: Chromium can blur an inert control.
  // Modal dialogs stay usable in the top layer, including the draft and Quit questions.
  useEffect(() => {
    const previous = document.activeElement;
    const made = [...document.body.children].filter(
      (child): child is HTMLElement =>
        child instanceof HTMLElement &&
        child !== viewRef.current &&
        !(child instanceof HTMLDialogElement) &&
        !child.inert,
    );
    for (const child of made) child.inert = true;
    viewRef.current?.querySelector<HTMLElement>(".settings-nav .ps-list")?.focus();
    return () => {
      for (const child of made) child.inert = false;
      if (previous instanceof HTMLElement) previous.focus();
    };
  }, []);

  const latest = useRef({ requestClose: guard.requestClose, search });
  useEffect(() => {
    latest.current = { requestClose: guard.requestClose, search };
  });
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key !== "Escape" || escapeBelongsToOverlay(event)) return;
      event.preventDefault();
      if (latest.current.search !== "") {
        setSearch("");
      } else {
        latest.current.requestClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  return createPortal(
    <div ref={viewRef} className="settings-view" data-chrome={chrome} role="region" aria-labelledby={titleId}>
      <header className="titlebar settings-titlebar" {...dragRegion(chrome)}>
        <div className="settings-titlebar-content">
          <IconButton
            variant="toolbar"
            label="Back"
            shortcut="Esc"
            icon={<Icon name="back" />}
            onClick={guard.requestClose}
          />
          <h1 id={titleId} className="settings-title">
            Settings
          </h1>
        </div>
        {chrome === "custom" && <WindowControls />}
      </header>
      <div className="settings-body">
        <nav className="settings-nav" aria-label="Settings sections">
          <label className="settings-search">
            <Icon name="search" size={14} />
            <input
              type="search"
              aria-label="Search settings"
              placeholder="Search settings"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value);
              }}
            />
          </label>
          <SelectableList
            label="Settings sections"
            items={listed}
            getId={(item) => item.id}
            selectedId={current?.id}
            startsGroup={(item) => item.startsGroup === true && query === ""}
            onSelect={setPageId}
            renderItem={(item) => (
              <span
                className="settings-nav-row"
                data-nested={(item.nested === true && query === "") || undefined}
              >
                <span className="settings-nav-title" title={item.title}>
                  {item.title}
                </span>
                {registry.dirtyIds.has(item.id) && (
                  <span className="settings-dirty-dot" role="img" aria-label="Unsaved changes" />
                )}
              </span>
            )}
          />
        </nav>
        <section className="settings-content">
          {current === undefined ? (
            <p className="settings-empty" role="status">
              No settings match “{search.trim()}”.
            </p>
          ) : (
            <header className="settings-header">
              <h2>{current.title}</h2>
            </header>
          )}
          <DraftRegistryContext value={registry}>
            {sections.map((section) => {
              // A page with an unsaved draft stays mounted while another page is shown.
              const shown = section.id === current?.id;
              return shown || registry.dirtyIds.has(section.id) ? (
                <div key={section.id} className="settings-page" hidden={!shown}>
                  <SettingsSearchContext value={{ query, titleMatches: matchesQuery(query, section.title) }}>
                    {section.content({ appearance, host, openProvider, providerRequest })}
                  </SettingsSearchContext>
                </div>
              ) : null;
            })}
          </DraftRegistryContext>
        </section>
      </div>
      {guard.question}
    </div>,
    document.body,
  );
}

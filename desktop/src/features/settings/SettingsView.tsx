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
import { secondAgentSearchTerms } from "./SecondAgentSettings";
import { ExtensionsSettings, extensionsSearchTerms } from "./ExtensionsSettings";
import { dictationSearchTerms } from "./DictationSettings";
import { GeneralSettings } from "./GeneralSettings";
import { PhoneSettings, phoneSearchTerms, type PhoneAddressDraft } from "./PhoneSettings";
import { ModelsPage, modelsPageSearchTerms } from "./ModelsPage";
import { ProvidersPage, providersSearchTerms } from "./ProvidersPage";
import { SettingsSearchContext, matchesQuery, normalizedQuery, sectionMatches } from "./settingsSearch";
import { StorageSettings } from "./StorageSettings";

import "./settings.css";

const chrome = windowChromeFor(currentPlatform);

/** What a section needs from the application. */
interface SectionContext {
  phoneAddresses: PhoneAddressDraft;
  changePhoneAddresses: (addresses: PhoneAddressDraft) => void;
  onPhonePairing?: (() => void) | undefined;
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
      ...dictationSearchTerms,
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
    id: "remote-control",
    title: "Remote control",
    names: phoneSearchTerms,
    content: ({ onPhonePairing, phoneAddresses, changePhoneAddresses }) => (
      <PhoneSettings addresses={phoneAddresses} changeAddresses={changePhoneAddresses} onPairing={onPhonePairing} />
    ),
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
      "Instructions",
      ...secondAgentSearchTerms,
      "Other people",
      "Let others talk to my agent",
      "Ask me each time",
      "Without asking",
    ],
    content: () => <AgentPage />,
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
      "What PeerSpec connects to",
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
  onPhonePairing?: (() => void) | undefined;
  appearance: AppearanceModel;
  host: HostState;
  onClose: () => void;
}

/**
 * Settings as a full-window view above the mounted workspace (D5, DD-09), with its own title bar
 * (Back, the title, the window buttons), a section list with a search field, and the chosen section
 * to the right. The workspace stays loaded underneath and returns as it was. Choice controls save
 * when they change (`SettingsRow`); a page with a text draft registers it with the view, stays
 * Escape first clears a search. The search lists the sections
 * whose title or settings match and hides the rows of a section that do not.
 */
export function SettingsView({ appearance, host, onClose, onPhonePairing }: SettingsViewProps): ReactElement {
  const titleId = useId();
  const viewRef = useRef<HTMLDivElement>(null);
  const [pageId, setPageId] = useState("general");
  const [phoneAddresses, changePhoneAddresses] = useState<PhoneAddressDraft>({ computer: "", phone: "" });
  const [search, setSearch] = useState("");
  const [providerRequest, setProviderRequest] = useState<ProviderRequest | undefined>(undefined);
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
  // Modal dialogs stay usable in the top layer, including the Quit question.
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

  const latest = useRef({ requestClose: onClose, search });
  useEffect(() => {
    latest.current = { requestClose: onClose, search };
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
            onClick={onClose}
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
              <span className="settings-nav-row">
                <span className="settings-nav-title" title={item.title}>
                  {item.title}
                </span>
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
          {sections.map((section) =>
            section.id === current?.id ? (
              <div key={section.id} className="settings-page">
                <SettingsSearchContext value={{ query, titleMatches: matchesQuery(query, section.title) }}>
                  {section.content({
                    appearance,
                    host,
                    openProvider,
                    providerRequest,
                    onPhonePairing,
                    phoneAddresses,
                    changePhoneAddresses,
                  })}
                </SettingsSearchContext>
              </div>
            ) : null,
          )}
        </section>
      </div>
    </div>,
    document.body,
  );
}

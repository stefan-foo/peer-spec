import { type ReactElement, type RefObject, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { dragRegion } from "../../app/TitleBar";
import { WindowControls } from "../../app/WindowControls";
import { windowChromeFor } from "../../app/windowChrome";
import { Icon, IconButton, type IconName, SelectableList } from "../../components";
import type { HostState } from "../../ipc/appInfo";
import { currentPlatform } from "../../theme/platform";
import type { AppearanceModel } from "../../theme/useAppearance";
import { AboutSettings } from "./AboutSettings";
import { AgentPage } from "./AgentPage";
import { useDirtyGuard } from "./DirtyGuard";
import { DraftRegistryContext, useDraftRegistry } from "./drafts";
import { GeneralSettings } from "./GeneralSettings";
import { providersSearchTerms } from "./AgentSettings";
import { PromptsSettings } from "./PromptsSettings";
import { SettingsSearchContext, matchesQuery, normalizedQuery, sectionMatches } from "./settingsSearch";
import { protectionSearchTerms } from "./ProtectionStatus";
import { StorageSettings } from "./StorageSettings";

import "./settings.css";

const chrome = windowChromeFor(currentPlatform);

/** What a section needs from the application. */
interface SectionContext {
  appearance: AppearanceModel;
  host: HostState;
}

interface SectionDefinition {
  id: string;
  title: string;
  icon: IconName;
  /** Draws a separator above this section in the list. */
  startsGroup?: boolean;
  /** The names of its settings, which the search matches besides the title. */
  names: readonly string[];
  content: (context: SectionContext) => ReactElement;
}

/** The sections in list order (REQ-094.2). */
const sections: ReadonlyArray<SectionDefinition> = [
  {
    id: "general",
    title: "General",
    icon: "settings",
    names: [
      "Appearance",
      "Theme",
      "Light",
      "Dark",
      "Reading",
      "Font",
      "Size",
      "Line width",
      "Line spacing",
      "Collaboration",
      "Enable collaboration",
      "Your name",
    ],
    content: ({ appearance }) => <GeneralSettings appearance={appearance} />,
  },
  {
    id: "agent",
    title: "Agent",
    icon: "agent",
    startsGroup: true,
    names: [
      ...providersSearchTerms,
      "Models",
      "Discussions",
      "Prompt refiner",
      "Diagram repair",
      "Advanced",
      "Reasoning levels",
      "Edits",
      "Auto-accept agent changes",
      "Conflict handling",
      "Default for new specifications",
      "One session",
      "Safety",
      "MCP servers",
      "Plugins",
      "Skills",
      "Web search",
      ...protectionSearchTerms,
    ],
    content: () => <AgentPage />,
  },
  {
    id: "prompts",
    title: "Prompts",
    icon: "inlineDiscussion",
    names: ["Comment prompts", "Ask", "Request edit", "Steer", "Prompt refiner instructions"],
    content: () => <PromptsSettings />,
  },
  {
    id: "storage",
    title: "Storage and diagnostics",
    icon: "storage",
    startsGroup: true,
    names: ["Local storage", "Diagnostics", "Debug diagnostics", "Diagnostics bundle", "Export"],
    content: ({ host }) => (
      <StorageSettings dataDirectory={host.kind === "ready" ? host.info.data_directory : null} />
    ),
  },
  {
    id: "about",
    title: "About",
    icon: "information",
    names: ["Version", "What Peer Spec connects to", "Network"],
    content: ({ host }) => <AboutSettings host={host} />,
  },
];

/**
 * Makes the view's siblings inert while it is mounted, so the workspace underneath (still mounted,
 * keeping its state) receives no focus or pointer input. Modal dialogs are left alone: they sit in
 * the top layer above the view and must stay usable.
 */
function useInertSiblings(view: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const own = view.current;
    const parent = own?.parentElement;
    if (own == null || parent == null) return;
    const made = [...parent.children].filter(
      (child): child is HTMLElement =>
        child instanceof HTMLElement &&
        child !== own &&
        !(child instanceof HTMLDialogElement) &&
        !child.inert,
    );
    for (const child of made) child.inert = true;
    return () => {
      for (const child of made) child.inert = false;
    };
  }, [view]);
}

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
  const registry = useDraftRegistry();
  const guard = useDirtyGuard(registry, onClose, setPageId);
  const query = normalizedQuery(search);
  useInertSiblings(viewRef);

  const listed = useMemo(
    () => sections.filter((section) => sectionMatches(query, section.title, section.names)),
    [query],
  );
  const current = listed.find((section) => section.id === pageId) ?? listed[0];

  // Focus moves into the section list and returns to what had it when the view closes.
  useEffect(() => {
    const previous = document.activeElement;
    viewRef.current?.querySelector<HTMLElement>(".settings-nav .ps-list")?.focus();
    return () => {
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
            icon={
              <span className="settings-back-icon">
                <Icon name="disclosure" />
              </span>
            }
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
              <span className="settings-nav-row">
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
            <>
              <header className="settings-header">
                <h2>{current.title}</h2>
              </header>
              <DraftRegistryContext value={registry}>
                {sections.map((section) => {
                  // A page with an unsaved draft stays mounted while another page is shown.
                  const shown = section.id === current.id;
                  return shown || registry.dirtyIds.has(section.id) ? (
                    <div key={section.id} className="settings-page" hidden={!shown}>
                      <SettingsSearchContext
                        value={{ query, titleMatches: matchesQuery(query, section.title) }}
                      >
                        {section.content({ appearance, host })}
                      </SettingsSearchContext>
                    </div>
                  ) : null;
                })}
              </DraftRegistryContext>
            </>
          )}
        </section>
      </div>
      {guard.question}
    </div>,
    document.body,
  );
}

import { InlineNotice } from "../../components";
import type { HostState } from "../../ipc/appInfo";
import { UpdatesSection } from "../updates/UpdatesSection";
import { SettingsPage } from "./SettingsPage";
import { SettingsSection } from "./SettingsSection";

/** The Chromium line of About, or the note that the system owns the engine's version. */
function engineVersion(info: { version: string | null; cef_version: string | null }): string {
  if (info.version === null) {
    return "Version provided by the operating system";
  }
  return info.cef_version === null ? info.version : `${info.version} (CEF ${info.cef_version})`;
}

/**
 * The About pane: versions, updates (SPEC-013) and what network traffic PeerSpec makes or does not
 * control (REQ-058.5). The disclosure stays visible because it is a statement about privacy, not an
 * optional explanation.
 */
export function AboutSettings({ host }: { host: HostState }) {
  return (
    <SettingsPage title="About">
      <SettingsSection title="Version">
        {host.kind === "ready" ? (
          <dl className="settings-facts">
            <dt>PeerSpec</dt>
            <dd>{host.info.version}</dd>
            <dt>Interface</dt>
            <dd>{host.info.interface}</dd>
            <dt>Web engine</dt>
            <dd>
              {host.info.web_engine.name}
              <span className="settings-secondary"> · {engineVersion(host.info.web_engine)}</span>
            </dd>
          </dl>
        ) : (
          <InlineNotice severity="warning">Version information is not available.</InlineNotice>
        )}
      </SettingsSection>
      <UpdatesSection />
      <SettingsSection title="Privacy">
        <details className="settings-network">
          <summary>What PeerSpec connects to</summary>
          <p className="settings-text">
            PeerSpec sends no telemetry or crash reports. It uses the network for Git operations, update
            checks and sharing features you enable. Remote control advertises your PC on your selected
            network while it is on. You can stop it in Settings → Remote control.
          </p>
          <ul className="settings-list">
            <li>
              <strong>Agent provider.</strong> Only when you start an agent turn, your agent provider sends
              your prompts and the document context it needs to its model provider (for ChatGPT, OpenAI unless
              your Codex CLI configuration says otherwise). The tools and integrations it uses, such as web
              search, MCP servers and plugins, may make their own requests, following that provider’s
              configuration.
            </li>
            <li>
              <strong>Web engine.</strong>{" "}
              {host.kind === "ready" && host.info.web_engine.version === null
                ? "The operating system's WebKit shows documents and may make its own background requests, such as certificate checks."
                : "PeerSpec disables Chromium extensions, component updates, Safe Browsing, sync and usage reporting. Chromium can still make background requests to Google. Spell checking may download a dictionary for a language the system does not provide."}
            </li>
          </ul>
        </details>
      </SettingsSection>
      <SettingsSection title="Licenses">
        <p className="settings-text">
          The third-party notices and the software bill of materials are in the THIRD_PARTY_NOTICES folder of
          the installation folder.
        </p>
      </SettingsSection>
    </SettingsPage>
  );
}

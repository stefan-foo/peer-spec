import { type ReactElement, useEffect, useState } from "react";

import { Icon, MenuButton, Switch } from "../../components";
import type { InstalledPlugin } from "../../generated/bindings";
import { setPluginEnabled } from "../../ipc/plugins";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** Props of {@link ExtensionRow}. */
export interface ExtensionRowProps {
  plugin: InstalledPlugin;
  /** Asks to uninstall the extension; the page confirms. */
  onUninstall: (plugin: InstalledPlugin) => void;
}

/**
 * One installed extension, like a row of an extension list: its name, "version · publisher", a
 * one-line description and a problem as status text, then the switch and a "…" menu. The switch
 * saves at once like every choice row; a refused change keeps the core's message and a Retry
 * under the row. The page reads the list again after the save's change notice.
 */
export function ExtensionRow({ plugin, onUninstall }: ExtensionRowProps): ReactElement {
  const [menuOpen, setMenuOpen] = useState(false);
  const choice = useSavedChoice<boolean>(async (enabled) => {
    await setPluginEnabled(plugin.id, enabled);
  });
  const { load } = choice;
  useEffect(() => {
    load(plugin.enabled);
  }, [plugin.enabled, load]);

  return (
    <div className="extension-row" data-extension-id={plugin.id} data-enabled={plugin.enabled || undefined}>
      <SettingsRow
        label={plugin.name}
        searchTerms={[plugin.publisher, plugin.id, ...plugin.viewers]}
        status={choice.status}
        onRetry={choice.retry}
        description={
          <>
            <span className="extension-line">{`${plugin.version} · ${plugin.publisher}`}</span>
            {plugin.description !== null && (
              <span className="extension-line extension-description" title={plugin.description}>
                {plugin.description}
              </span>
            )}
            {plugin.problem !== null && (
              <span className="extension-line extension-problem" role="status" title={plugin.problem}>
                {plugin.problem}
              </span>
            )}
          </>
        }
      >
        <Switch
          label={`Turn on ${plugin.name}`}
          checked={choice.value === true}
          disabled={choice.busy}
          onChange={choice.choose}
        />
        <MenuButton
          label={`Actions for ${plugin.name}`}
          icon={<Icon name="more" />}
          open={menuOpen}
          onOpenChange={setMenuOpen}
          actions={[
            {
              label: "Uninstall…",
              onSelect: () => {
                onUninstall(plugin);
              },
            },
          ]}
        />
      </SettingsRow>
    </div>
  );
}

import { useState } from "react";

import { Icon, type MenuAction, MenuButton } from "../components";
import { commandShortcutLabel, isAppCommandAvailable, runAppCommand } from "./appCommands";

/**
 * The title bar's application menu on Windows and Linux (macOS has the native application menu):
 * Settings, Git branches and worktrees, Add project and Quit. It is where Settings lives on these
 * platforms (the navigator's footer holds the theme menu, not Settings). Every entry runs the application
 * command the keyboard and the palette run, so it does what they do; Git branches and worktrees is
 * unavailable while the selected project has no Git repository (or none is selected).
 */
export function AppMenu() {
  const [open, setOpen] = useState(false);
  // Read when the menu opens, so an entry reflects what the navigator can do now.
  const actions: MenuAction[] = [
    {
      label: "Settings",
      shortcut: commandShortcutLabel("open_settings"),
      onSelect: () => {
        runAppCommand("open_settings");
      },
    },
    {
      label: "Git branches and worktrees…",
      disabled: !isAppCommandAvailable("show_repositories"),
      onSelect: () => {
        runAppCommand("show_repositories");
      },
    },
    {
      label: "Add project…",
      separated: true,
      shortcut: commandShortcutLabel("add_project"),
      disabled: !isAppCommandAvailable("add_project"),
      onSelect: () => {
        runAppCommand("add_project");
      },
    },
    {
      label: "Quit Peer Spec",
      separated: true,
      shortcut: commandShortcutLabel("quit"),
      onSelect: () => {
        runAppCommand("quit");
      },
    },
  ];
  return (
    <MenuButton
      variant="toolbar"
      size="regular"
      label="App menu"
      icon={<Icon name="more" />}
      open={open}
      onOpenChange={setOpen}
      align="start"
      actions={actions}
    />
  );
}

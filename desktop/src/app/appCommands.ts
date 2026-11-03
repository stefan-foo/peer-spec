import { useEffect } from "react";

import { listenAppCommands } from "../ipc/appCommands";
import { type Shortcut, currentPlatform, shortcutLabel } from "../theme/platform";

/**
 * The application's commands and their one keymap (T2.7, D36). The primary modifier is Cmd on
 * macOS and Ctrl elsewhere. A command runs the same handler whether it came from the keyboard, the
 * host's application menu (`crates/peer-spec-desktop/src/menu.rs`, which lists the same
 * accelerators) or a click on the control that registered it, so every route behaves alike.
 */
export type AppCommand =
  | "add_project"
  | "add_specification"
  | "join_specification"
  | "rename_project"
  | "close_project"
  | "refresh_project"
  | "search_projects"
  | "toggle_sidebar"
  | "toggle_discussions_panel"
  | "expand_thread"
  | "toggle_discussion_list"
  | "switch_specification"
  | "show_repositories"
  | "show_notifications"
  | "show_activity"
  | "find_in_document"
  | "find_next"
  | "find_previous"
  | "read_mode"
  | "source_mode"
  | "next_file"
  | "previous_file"
  | "zoom_in"
  | "zoom_out"
  | "zoom_actual"
  | "toggle_design_full_screen"
  | "toggle_design_tray"
  | "version_history"
  | "design_properties"
  | "open_settings"
  | "open_palette"
  | "quit";

/** The shortcut of each command. Change it together with `menu.rs`. */
export const appCommandShortcuts: Readonly<Record<AppCommand, Shortcut>> = {
  add_project: { key: "o", shift: true },
  add_specification: { key: "n" },
  join_specification: { key: "j", shift: true },
  rename_project: { key: "r", shift: true },
  close_project: { key: "delete", shift: true },
  refresh_project: { key: "r" },
  search_projects: { key: "f", shift: true },
  toggle_sidebar: { key: "b" },
  toggle_discussions_panel: { key: "d", shift: true },
  expand_thread: { key: "enter", shift: true },
  toggle_discussion_list: { key: "b", alt: true },
  switch_specification: { key: "p" },
  show_repositories: { key: "b", shift: true },
  // View menu accelerators, kept in sync with `menu.rs`.
  show_notifications: { key: "a", shift: true },
  show_activity: { key: "n", shift: true },
  find_in_document: { key: "f" },
  find_next: { key: "g" },
  find_previous: { key: "g", shift: true },
  read_mode: { key: "1" },
  source_mode: { key: "2" },
  // The Control key on every OS: Cmd+Tab is the macOS app switcher.
  next_file: { key: "tab", control: true },
  previous_file: { key: "tab", control: true, shift: true },
  zoom_in: { key: "=" },
  zoom_out: { key: "-" },
  zoom_actual: { key: "0" },
  // F11 on Windows and Linux, Ctrl+Cmd+F on macOS (REQ-175.3), as `menu.rs` lists it.
  toggle_design_full_screen:
    currentPlatform === "macos" ? { key: "f", control: true, command: true } : { key: "f11", bare: true },
  toggle_design_tray: { key: "j" },
  version_history: { key: "h", shift: true },
  design_properties: { key: "\\" },
  open_settings: { key: "," },
  open_palette: { key: "k" },
  quit: { key: "q" },
};

/** The name of each command in the command palette, as the menus spell it (sentence case). */
export const appCommandLabels: Readonly<Record<AppCommand, string>> = {
  add_project: "Add project…",
  add_specification: "Add specification…",
  join_specification: "Join shared specification…",
  rename_project: "Rename project…",
  close_project: "Close project",
  refresh_project: "Refresh project",
  search_projects: "Search projects and specifications",
  toggle_sidebar: "Toggle navigator",
  expand_thread: "Expand thread",
  toggle_discussion_list: "Show or hide discussion list",
  toggle_discussions_panel: "Show or hide discussions",
  switch_specification: "Switch specification…",
  show_repositories: "Git branches and worktrees…",
  show_notifications: "Agent work",
  show_activity: "Show edit history",
  find_in_document: "Find in document",
  find_next: "Find next",
  find_previous: "Find previous",
  read_mode: "Read",
  source_mode: "Source",
  next_file: "Next file",
  previous_file: "Previous file",
  zoom_in: "Zoom in",
  zoom_out: "Zoom out",
  zoom_actual: "Actual size",
  toggle_design_full_screen: "Design full screen",
  toggle_design_tray: "Design tray",
  version_history: "Version history…",
  design_properties: "Design properties",
  open_settings: "Settings",
  open_palette: "Command palette",
  quit: "Quit Peer Spec",
};

/**
 * A second key that triggers a command: Zoom in is Ctrl+= and also Ctrl++, which a keyboard types
 * with Shift (the shortcut label shows the unshifted one, as menus do).
 */
const alternativeKeys: Readonly<Partial<Record<AppCommand, string>>> = { zoom_in: "+" };

const commands = Object.keys(appCommandShortcuts) as AppCommand[];

/** The shortcut of `command` as this platform spells it (`Ctrl+Shift+O`, `⇧⌘O`). */
export function commandShortcutLabel(command: AppCommand): string {
  return shortcutLabel(appCommandShortcuts[command], currentPlatform);
}

function isAppCommand(id: string): id is AppCommand {
  return (commands as readonly string[]).includes(id);
}

/** The command a key press triggers, or `undefined` when it triggers none. */
export function commandForKeyboardEvent(event: KeyboardEvent): AppCommand | undefined {
  // AltGr reports Ctrl and Alt on Windows; it types characters and is not a shortcut.
  if (event.getModifierState("AltGraph")) {
    return undefined;
  }
  const modified = event.ctrlKey || event.metaKey;
  return commands.find((command) => {
    const shortcut = appCommandShortcuts[command];
    // A function key on its own (F11) is a shortcut without a modifier.
    if (shortcut.bare === true) {
      return !modified && !event.altKey && !event.shiftKey && event.key.toLowerCase() === shortcut.key;
    }
    if (!modified) {
      return false;
    }
    // Control and Command together (Ctrl+Cmd+F).
    if (shortcut.control === true && shortcut.command === true) {
      if (!(event.ctrlKey && event.metaKey)) {
        return false;
      }
    } else if (shortcut.control === true && !(event.ctrlKey && !event.metaKey)) {
      // A Control-key shortcut is not the primary modifier of the platform (Cmd on macOS).
      return false;
    }
    if (event.key === alternativeKeys[command] && !event.altKey) {
      return true;
    }
    return (
      event.shiftKey === (shortcut.shift === true) &&
      event.altKey === (shortcut.alt === true) &&
      // The key or its physical position: Alt can change the character a key types.
      (event.key.toLowerCase() === shortcut.key ||
        event.code === `Key${shortcut.key.toUpperCase()}` ||
        // The Delete key of a Mac keyboard reports Backspace.
        (shortcut.key === "delete" && event.key === "Backspace" && currentPlatform === "macos"))
    );
  });
}

const handlers = new Map<AppCommand, () => void>();

/** Where a command came from. */
type CommandSource = "keyboard" | "menu" | "interface";

/**
 * A native accelerator can reach the interface twice, as the menu action and as the key press
 * itself. The same command from the keyboard and the menu within this many milliseconds is one
 * request.
 */
const SAME_REQUEST_MILLISECONDS = 120;
let lastRequest: { command: AppCommand; source: CommandSource; at: number } | null = null;

/** Makes `handler` the one that runs `command`, until the returned function is called. */
function register(command: AppCommand, handler: () => void): () => void {
  handlers.set(command, handler);
  return () => {
    if (handlers.get(command) === handler) {
      handlers.delete(command);
    }
  };
}

/**
 * Whether a modal dialog (a sheet or the command palette) is open. Every dialog of the
 * interface is a modal `<dialog>`, which owns the keyboard while it is open.
 */
function modalDialogOpen(): boolean {
  return document.querySelector("dialog[open]") !== null;
}

function run(requested: AppCommand, source: CommandSource): void {
  // Settings keeps the workspace mounted; its commands must not mutate that workspace underneath.
  if (
    requested !== "quit" &&
    requested !== "open_settings" &&
    document.querySelector(".settings-view") !== null
  ) {
    return;
  }
  // A modal dialog suspends the application's shortcuts and menu commands, so nothing acts behind
  // it. Quit still works: it asks about unsaved work in a dialog of its own. The dialog's own
  // controls (the palette running a command it was asked for) are `interface` requests.
  if (source !== "interface" && requested !== "quit" && modalDialogOpen()) {
    return;
  }
  // As in the native app, Find searches the projects while the project tree (the only tree) has focus.
  const inCatalogTree = (document.activeElement?.closest('[role="tree"]') ?? null) !== null;
  const command = requested === "find_in_document" && inCatalogTree ? "search_projects" : requested;
  const at = performance.now();
  const duplicate =
    lastRequest !== null &&
    lastRequest.command === command &&
    lastRequest.source !== source &&
    at - lastRequest.at < SAME_REQUEST_MILLISECONDS;
  lastRequest = { command, source, at };
  if (!duplicate) {
    handlers.get(command)?.();
  }
}

/** Runs `command` for a control of the interface (a menu entry) that has no handler of its own. */
export function runAppCommand(command: AppCommand): void {
  run(command, "interface");
}

/**
 * Runs the shortcut of a key press the document frame forwarded: keys pressed inside its opaque
 * frame do not reach this window's listener, yet Ctrl+Tab or Ctrl+F must work while the document has
 * the focus.
 */
export function runForwardedShortcut(press: KeyboardEventInit): void {
  const command = commandForKeyboardEvent(new KeyboardEvent("keydown", press));
  if (command !== undefined) {
    run(command, "keyboard");
  }
}

/** Whether a mounted, enabled control handles `command` now; the palette lists only such commands. */
export function isAppCommandAvailable(command: AppCommand): boolean {
  return handlers.has(command);
}

/**
 * Registers `handler` for `command` while the calling component is mounted and `enabled`; the
 * latest registration wins. A command that cannot act now (no project selected, one file only) is
 * not registered, so the palette does not offer it and its shortcut does nothing.
 */
export function useAppCommand(command: AppCommand, handler: () => void, enabled = true): void {
  useEffect(() => (enabled ? register(command, handler) : undefined), [command, handler, enabled]);
}

/**
 * Calls `handler` for each press of the quit shortcut until the returned function is called. The
 * listener is on the capture phase of the window, so no focused control can shadow it: a menu
 * button, a tree row or the focus a closed popover leaves behind stops the propagation of the keys
 * it owns, and a listener on the bubble phase would never see Ctrl+Q then. Quit must work from any
 * focus state.
 */
export function listenForQuitShortcut(handler: () => void): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (commandForKeyboardEvent(event) === "quit") {
      event.preventDefault();
      handler();
    }
  };
  window.addEventListener("keydown", onKeyDown, true);
  return () => {
    window.removeEventListener("keydown", onKeyDown, true);
  };
}

/**
 * Starts delivering commands from the keyboard and from the host menu. Mount once, in the main
 * window. A shortcut is always taken (for example Ctrl+R must not reload the web view), whether or
 * not a control handles it right now. Quit is taken before any control sees the key
 * ({@link listenForQuitShortcut}); the other shortcuts, on the bubble phase, yield to a control
 * that handles its own keys.
 */
export function useAppCommandSources(): void {
  useEffect(() => {
    const stopQuitShortcut = listenForQuitShortcut(() => {
      run("quit", "keyboard");
    });
    const onKeyDown = (event: KeyboardEvent) => {
      const command = commandForKeyboardEvent(event);
      if (command !== undefined && command !== "quit") {
        event.preventDefault();
        run(command, "keyboard");
      }
    };
    window.addEventListener("keydown", onKeyDown);

    let stopListening: (() => void) | null = null;
    let active = true;
    void listenAppCommands((id) => {
      if (isAppCommand(id)) {
        run(id, "menu");
      }
    }).then((stop) => {
      if (active) {
        stopListening = stop;
      } else {
        stop();
      }
    });
    return () => {
      active = false;
      stopQuitShortcut();
      window.removeEventListener("keydown", onKeyDown);
      stopListening?.();
    };
  }, []);
}

// @vitest-environment happy-dom
import { act, createElement as h, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { MenuButton } from "../components/MenuButton";
import { click, mount, pressKey, query } from "../components/mountForTest";
import { SettingsView } from "../features/settings/SettingsView";
import {
  appCommandLabels,
  appCommandShortcuts,
  isAppCommandAvailable,
  listenForQuitShortcut,
  runAppCommand,
  runForwardedShortcut,
  useAppCommand,
  useAppCommandSources,
} from "./appCommands";

let menuCommand: (id: string) => void;
vi.mock("../ipc/appCommands", () => ({
  listenAppCommands: (listener: (id: string) => void) => {
    menuCommand = listener;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("../features/settings/GeneralSettings", () => ({ GeneralSettings: () => null }));
vi.mock("../features/settings/AgentPage", () => ({ AgentPage: () => null }));
vi.mock("../features/settings/PromptsSettings", () => ({ PromptsSettings: () => null }));
vi.mock("../features/settings/StorageSettings", () => ({ StorageSettings: () => null }));
vi.mock("../features/settings/AboutSettings", () => ({ AboutSettings: () => null }));
vi.mock("./TitleBar", () => ({ dragRegion: () => ({}) }));
vi.mock("./WindowControls", () => ({ WindowControls: () => null }));

describe("Add specification command", () => {
  it("has a unique shortcut and reaches the registered action", () => {
    const handler = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("add_specification", handler);
      return h("button");
    }
    const view = mount(h(Commands));
    const shortcut = appCommandShortcuts.add_specification;
    expect(
      Object.values(appCommandShortcuts).filter(
        (value) => JSON.stringify(value) === JSON.stringify(shortcut),
      ),
    ).toHaveLength(1);
    pressKey(view.container, "n", { ctrlKey: true });
    expect(handler).toHaveBeenCalledOnce();
    pressKey(view.container, "n", { ctrlKey: true, shiftKey: true });
    expect(handler).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("A disabled command", () => {
  it("is not available to the palette and does nothing when its shortcut is pressed", () => {
    const handler = vi.fn();
    function Commands({ enabled }: { enabled: boolean }) {
      useAppCommandSources();
      useAppCommand("rename_project", handler, enabled);
      return h("button");
    }
    const view = mount(h(Commands, { enabled: false }));
    expect(isAppCommandAvailable("rename_project")).toBe(false);
    pressKey(view.container, "r", { ctrlKey: true, shiftKey: true });
    expect(handler).not.toHaveBeenCalled();
    view.rerender(h(Commands, { enabled: true }));
    expect(isAppCommandAvailable("rename_project")).toBe(true);
    pressKey(view.container, "r", { ctrlKey: true, shiftKey: true });
    expect(handler).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("An open modal dialog", () => {
  it("suspends the shortcuts behind it but not Quit, and releases them when it closes", () => {
    const addSpecification = vi.fn();
    const quit = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("add_specification", addSpecification);
      useAppCommand("quit", quit);
      return h("button");
    }
    const view = mount(h(Commands));
    const dialog = document.createElement("dialog");
    dialog.setAttribute("open", "");
    document.body.append(dialog);

    pressKey(view.container, "n", { ctrlKey: true });
    expect(addSpecification).not.toHaveBeenCalled();
    pressKey(view.container, "q", { ctrlKey: true });
    expect(quit).toHaveBeenCalledOnce();

    dialog.remove();
    pressKey(view.container, "n", { ctrlKey: true });
    expect(addSpecification).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("Quit", () => {
  it("works with the focus on a menu button, whose key handler stops every key", () => {
    const quit = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("quit", quit);
      return h(MenuButton, {
        label: "View",
        icon: h("span", null, "…"),
        open: false,
        onOpenChange: () => undefined,
        actions: [{ label: "Read", onSelect: () => undefined }],
      });
    }
    const view = mount(h(Commands));
    const button = view.container.querySelector("button");
    if (button === null) throw new Error("the menu button is missing");
    button.focus();

    const press = pressKey(button, "q", { ctrlKey: true });
    expect(quit).toHaveBeenCalledOnce();
    expect(press.defaultPrevented).toBe(true);
    view.unmount();
  });

  it("is taken once before the application mounts and stops with its listener", () => {
    const quit = vi.fn();
    const stop = listenForQuitShortcut(quit);
    pressKey(document.body, "q", { ctrlKey: true });
    pressKey(document.body, "q");
    expect(quit).toHaveBeenCalledOnce();
    stop();
    pressKey(document.body, "q", { ctrlKey: true });
    expect(quit).toHaveBeenCalledOnce();
  });
});

describe("Open palette command", () => {
  it("is Ctrl+K, collides with no other shortcut and is named", () => {
    const handler = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("open_palette", handler);
      return h("button");
    }
    const view = mount(h(Commands));
    const taken = Object.values(appCommandShortcuts).filter(
      (value) => JSON.stringify(value) === JSON.stringify(appCommandShortcuts.open_palette),
    );
    expect(taken).toHaveLength(1);
    expect(appCommandLabels.open_palette).toBe("Command palette");
    pressKey(view.container, "k", { ctrlKey: true });
    expect(handler).toHaveBeenCalledOnce();
    pressKey(view.container, "k", { ctrlKey: true, shiftKey: true });
    expect(handler).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("Agent work and edit history shortcuts", () => {
  it("routes Ctrl+Shift+A and Ctrl+Shift+N separately, with no command collisions", () => {
    const agentWork = vi.fn();
    const editHistory = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("show_notifications", agentWork);
      useAppCommand("show_activity", editHistory);
      return h("button");
    }
    const view = mount(h(Commands));
    const shortcuts = Object.values(appCommandShortcuts).map((shortcut) =>
      JSON.stringify([
        shortcut.key,
        shortcut.shift === true,
        shortcut.alt === true,
        shortcut.control === true,
      ]),
    );
    expect(new Set(shortcuts).size).toBe(shortcuts.length);
    pressKey(view.container, "a", { ctrlKey: true, shiftKey: true });
    expect(agentWork).toHaveBeenCalledOnce();
    expect(editHistory).not.toHaveBeenCalled();
    pressKey(view.container, "n", { ctrlKey: true, shiftKey: true });
    expect(editHistory).toHaveBeenCalledOnce();
    expect(agentWork).toHaveBeenCalledOnce();
    expect(appCommandLabels.show_notifications).toBe("Agent work");
    expect(appCommandLabels.show_activity).toBe("Show edit history");
    view.unmount();
  });
});

describe("The Settings page", () => {
  it("suspends keyboard, host-menu and interface commands while keeping Quit available, then releases them", () => {
    const toggle = vi.fn();
    const quit = vi.fn();
    function Commands() {
      const [open, setOpen] = useState(true);
      useAppCommandSources();
      useAppCommand("toggle_sidebar", toggle);
      useAppCommand("quit", quit);
      return open
        ? h(SettingsView, {
            appearance: { preference: "system", saved: false, failure: null, reload: vi.fn(), setPreference: vi.fn() },
            host: { kind: "loading" },
            onClose: () => {
              setOpen(false);
            },
          })
        : h("button");
    }
    const view = mount(h(Commands));
    const settings = query(document.body, '[role="region"][aria-labelledby]');
    pressKey(settings, "b", { ctrlKey: true });
    expect(toggle).not.toHaveBeenCalled();
    act(() => {
      menuCommand("toggle_sidebar");
    });
    runAppCommand("toggle_sidebar");
    expect(toggle).not.toHaveBeenCalled();
    pressKey(settings, "q", { ctrlKey: true });
    expect(quit).toHaveBeenCalledOnce();
    click(query(document.body, 'button[aria-label="Back"]'));
    pressKey(view.container, "b", { ctrlKey: true });
    expect(toggle).toHaveBeenCalledOnce();
    view.unmount();
  });
});

describe("Next and previous file commands", () => {
  it("are Ctrl+Tab and Ctrl+Shift+Tab on every platform, collide with nothing and are named", () => {
    const next = vi.fn();
    const previous = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("next_file", next);
      useAppCommand("previous_file", previous);
      return h("button");
    }
    const view = mount(h(Commands));
    for (const shortcut of [appCommandShortcuts.next_file, appCommandShortcuts.previous_file]) {
      expect(
        Object.values(appCommandShortcuts).filter(
          (value) => JSON.stringify(value) === JSON.stringify(shortcut),
        ),
      ).toHaveLength(1);
    }
    expect(appCommandLabels.next_file).toBe("Next file");
    expect(appCommandLabels.previous_file).toBe("Previous file");
    pressKey(view.container, "Tab", { ctrlKey: true });
    expect(next).toHaveBeenCalledOnce();
    expect(previous).not.toHaveBeenCalled();
    pressKey(view.container, "Tab", { ctrlKey: true, shiftKey: true });
    expect(previous).toHaveBeenCalledOnce();
    expect(next).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("ignores Cmd+Tab (the macOS app switcher) and a plain Tab", () => {
    const next = vi.fn();
    function Commands() {
      useAppCommandSources();
      useAppCommand("next_file", next);
      return h("button");
    }
    const view = mount(h(Commands));
    pressKey(view.container, "Tab", { metaKey: true });
    pressKey(view.container, "Tab");
    expect(next).not.toHaveBeenCalled();
    view.unmount();
  });

  it("also run when the document frame, which has the focus, forwards the key press", () => {
    const next = vi.fn();
    function Commands() {
      useAppCommand("next_file", next);
      return h("button");
    }
    const view = mount(h(Commands));
    runForwardedShortcut({ key: "Tab", code: "Tab", ctrlKey: true });
    expect(next).toHaveBeenCalledOnce();
    runForwardedShortcut({ key: "Tab", code: "Tab", metaKey: true });
    expect(next).toHaveBeenCalledOnce();
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { act, createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey } from "../components/mountForTest";
import { type AppCommand, appCommandShortcuts, useAppCommand, useAppCommandSources } from "./appCommands";

let menuCommand: (id: string) => void;
vi.mock("../ipc/appCommands", () => ({
  listenAppCommands: (listener: (id: string) => void) => {
    menuCommand = listener;
    return Promise.resolve(() => undefined);
  },
}));
vi.mock("../theme/platform", async (original) => ({
  ...(await original<typeof import("../theme/platform")>()),
  currentPlatform: "macos",
}));

const frameCommands: AppCommand[] = [
  "open_palette",
  "switch_specification",
  "toggle_discussions_panel",
  "expand_thread",
  "show_repositories",
];

describe("macOS app shortcuts", () => {
  it.each(frameCommands)(
    "runs %s from Command keys and its native menu, without double activation",
    (command) => {
      const handler = vi.fn();
      function Commands() {
        useAppCommandSources();
        useAppCommand(command, handler);
        return h("textarea");
      }
      const view = mount(h(Commands));
      try {
        const shortcut = appCommandShortcuts[command];
        pressKey(view.container.querySelector("textarea") as HTMLTextAreaElement, shortcut.key, {
          metaKey: true,
          shiftKey: shortcut.shift === true,
        });
        act(() => {
          menuCommand(command);
        });
        expect(handler).toHaveBeenCalledOnce();
      } finally {
        view.unmount();
      }
    },
  );

  it("registers native accelerators for every shell command so shortcuts work with document frame focus", () => {
    const menu = readFileSync(resolve("../crates/peer-spec-desktop/src/menu.rs"), "utf8");
    const constants = new Map(
      [...menu.matchAll(/const (\w+): &str = "(\w+)";/g)].map((match) => [match[1], match[2]]),
    );
    const accelerators = new Map(
      [...menu.matchAll(/MenuItem::with_id\(\s*app,\s*(\w+),\s*"[^"]+",\s*true,\s*Some\("([^"]+)"\)/g)].map(
        // The accelerator is a Rust string literal: unescape it ("CmdOrCtrl+\\" is Cmd+\).
        (match) => [constants.get(match[1]), match[2]?.replace(/\\(.)/g, "$1")],
      ),
    );
    for (const [command, shortcut] of Object.entries(appCommandShortcuts)) {
      if (command === "close_project") {
        // macOS names Delete Backspace; the host selects it at compile time.
        expect(menu).toContain('let close_accelerator = "CmdOrCtrl+Shift+Backspace"');
        continue;
      }
      if (command === "toggle_design_full_screen") {
        // F11, or Ctrl+Cmd+F on macOS; the host selects it at compile time.
        expect(menu).toContain('let design_full_screen_accelerator = "Ctrl+Cmd+F"');
        expect(menu).toContain('let design_full_screen_accelerator = "F11"');
        continue;
      }
      const key =
        shortcut.key.length === 1 ? shortcut.key.toUpperCase() : shortcut.key === "enter" ? "Enter" : "Tab";
      expect(accelerators.get(command), command).toBe(
        `${shortcut.control === true ? "Ctrl" : "CmdOrCtrl"}+${shortcut.alt === true ? "Alt+" : ""}${shortcut.shift === true ? "Shift+" : ""}${key}`,
      );
    }
  });
});

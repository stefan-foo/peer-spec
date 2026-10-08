// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey } from "../components/mountForTest";
import { appCommandLabels, appCommandShortcuts, useAppCommand, useAppCommandSources } from "./appCommands";

vi.mock("../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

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

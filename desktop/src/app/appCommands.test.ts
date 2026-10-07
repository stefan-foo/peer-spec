// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { mount, pressKey } from "../components/mountForTest";
import { appCommandShortcuts, useAppCommand, useAppCommandSources } from "./appCommands";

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

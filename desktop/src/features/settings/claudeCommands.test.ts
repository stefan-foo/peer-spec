// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query } from "../../components/mountForTest";
import type { ClaudeCodeCommands } from "../../generated/bindings";
import { claudeCommandsInfo, claudeCommandsLabel, claudeCommandsTag } from "./claudeCommands";
import { ClaudeCommandsRow } from "./ClaudeCommandsRow";

const ipc = vi.hoisted(() => ({
  read: vi.fn<() => Promise<ClaudeCodeCommands>>(),
  save: vi.fn<(enabled: boolean) => Promise<null>>(),
}));
vi.mock("../../ipc/agentSettings", () => ({
  claudeCodeCommands: ipc.read,
  saveClaudeCodeCommands: ipc.save,
}));

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

describe("the commands setting wording", () => {
  it("says commands are unconfined where the core reports no sandbox", () => {
    expect(claudeCommandsInfo(false).details).toContain("not sandboxed on this computer");
    expect(claudeCommandsInfo(false).details).toContain("outside the specification copy");
    expect(claudeCommandsInfo(true).details).toContain("sandbox");
    expect(claudeCommandsInfo(true).details).not.toContain("not sandboxed");
  });

  it("tags only commands that are on without a sandbox", () => {
    expect(claudeCommandsTag({ enabled: true, sandboxed: false }, true)).toBe("Not sandboxed");
    expect(claudeCommandsTag({ enabled: true, sandboxed: false }, false)).toBeUndefined();
    expect(claudeCommandsTag({ enabled: true, sandboxed: true }, true)).toBeUndefined();
  });
});

describe("the Allow Claude Code to run commands row", () => {
  beforeEach(() => {
    ipc.read.mockReset();
    ipc.save.mockReset();
  });

  it("shows the saved value, on by default, and saves a change at once", async () => {
    ipc.read.mockResolvedValue({ enabled: true, sandboxed: false });
    ipc.save.mockResolvedValue(null);
    const view = mount(h(ClaudeCommandsRow));
    await settle();
    const selector = `[aria-label="${claudeCommandsLabel}"]`;
    expect(query(view.container, selector).getAttribute("aria-checked")).toBe("true");
    expect(view.container.textContent).toContain("Not sandboxed");
    expect(view.container.textContent).toContain("not sandboxed on this computer");

    click(query(view.container, selector));
    await settle();
    expect(ipc.save).toHaveBeenCalledExactlyOnceWith(false);
    expect(query(view.container, selector).getAttribute("aria-checked")).toBe("false");
    expect(view.container.querySelector(".settings-tag")).toBeNull();
    view.unmount();
  });

  it("shows a failed read instead of a switch that would save blindly", async () => {
    ipc.read.mockRejectedValue(new Error("unreadable"));
    const view = mount(h(ClaudeCommandsRow));
    await settle();
    expect(query(view.container, `[aria-label="${claudeCommandsLabel}"]`)).toHaveProperty("disabled", true);
    expect(view.container.textContent).toContain("unreadable");
    view.unmount();
  });
});

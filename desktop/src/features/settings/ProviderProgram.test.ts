// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount } from "../../components/mountForTest";
import type { ProviderStatus } from "../../generated/bindings";
import { ProviderProgram, type ProviderProgramProps } from "./ProviderProgram";

vi.mock("../../ipc/agentSettings", () => ({ chooseProgramFile: () => Promise.resolve(null) }));
vi.mock("../../ipc/host", () => ({ describeFailure: (error: unknown) => String(error) }));

const missing: ProviderStatus = {
  provider: "claude",
  display_name: "Claude Code",
  enabled: true,
  executable_path: null,
  version: null,
  state: "NotInstalled",
  sign_in: { Unknown: { reason: "not read" } },
  sign_in_support: { in_app: false, command: "claude auth login" },
  protection: "Unconfined",
  model_source: "Program",
};

function program(overrides: Partial<ProviderProgramProps>) {
  return h(ProviderProgram, {
    status: missing,
    settings: { enabled: true, executable_path: null },
    checking: false,
    onSave: () => Promise.resolve(),
    onFind: () => undefined,
    ...overrides,
  });
}

function buttonLabelled(container: HTMLElement, label: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll("button")].find((button) => button.textContent.trim() === label);
}

describe("ProviderProgram Find", () => {
  it("checks the provider and says so when the check ends without a program", () => {
    const onFind = vi.fn();
    const view = mount(program({ onFind }));
    expect(view.container.textContent).not.toContain("program not found");

    click(buttonLabelled(view.container, "Find") as HTMLElement);
    expect(onFind).toHaveBeenCalledOnce();
    view.rerender(program({ onFind, checking: true }));
    view.rerender(program({ onFind, checking: false }));

    expect(view.container.textContent).toContain("Claude Code program not found");
    expect(view.container.textContent).toContain("Install Claude Code, or choose the path");
    view.unmount();
  });

  it("shows no error when the check found the program", () => {
    const view = mount(program({}));
    click(buttonLabelled(view.container, "Find") as HTMLElement);
    view.rerender(program({ checking: true }));
    view.rerender(
      program({
        checking: false,
        status: { ...missing, executable_path: "/usr/bin/claude", state: "Ready", version: "2.1.296" },
      }),
    );
    expect(view.container.textContent).not.toContain("program not found");
    expect(view.container.textContent).toContain("2.1.296");
    view.unmount();
  });
});

describe("ProviderProgram Reset to automatic", () => {
  it("is unavailable while the program is automatic and resets a chosen path", () => {
    const onSave = vi.fn(() => Promise.resolve());
    const view = mount(program({ onSave }));
    const reset = buttonLabelled(view.container, "Reset to automatic") as HTMLButtonElement;
    expect(reset.getAttribute("aria-disabled")).toBe("true");
    click(reset);
    expect(onSave).not.toHaveBeenCalled();

    view.rerender(program({ onSave, settings: { enabled: true, executable_path: "C:\\tools\\claude.exe" } }));
    const enabled = buttonLabelled(view.container, "Reset to automatic") as HTMLButtonElement;
    expect(enabled.getAttribute("aria-disabled")).toBeNull();
    click(enabled);
    expect(onSave).toHaveBeenCalledExactlyOnceWith({ enabled: true, executable_path: null });
    view.unmount();
  });
});

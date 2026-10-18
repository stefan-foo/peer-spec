// @vitest-environment happy-dom
import { createElement as h } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount } from "../../components/mountForTest";
import type { ProviderStatus } from "../../generated/bindings";
import { ProviderSection, type ProviderSectionProps } from "./ProviderSection";

vi.mock("../../ipc/agentSettings", () => ({ chooseProgramFile: () => Promise.resolve(null) }));
vi.mock("../../ipc/host", () => ({ describeFailure: (error: unknown) => String(error) }));

const missing: ProviderStatus = {
  provider: "claude",
  enabled: true,
  executable_path: null,
  version: null,
  state: "NotInstalled",
  sign_in: { Unknown: { reason: "not read" } },
  sign_in_support: { in_app: false, command: null },
  protection: "Unconfined",
  model_source: "Program",
};

function section(overrides: Partial<ProviderSectionProps>) {
  return h(ProviderSection, {
    provider: "claude",
    settings: { enabled: true, executable_path: null },
    status: missing,
    checking: false,
    modelNames: [],
    onSave: () => Promise.resolve(),
    onCheck: () => undefined,
    ...overrides,
  });
}

function buttonLabelled(container: HTMLElement, label: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll("button")].find((button) => button.textContent.trim() === label);
}

describe("ProviderSection Find", () => {
  it("is called Find and says so when the check ends without a program", () => {
    const onCheck = vi.fn();
    const view = mount(section({ onCheck }));
    expect(buttonLabelled(view.container, "Find automatically")).toBeUndefined();
    expect(view.container.textContent).not.toContain("program not found");

    click(buttonLabelled(view.container, "Find") as HTMLElement);
    expect(onCheck).toHaveBeenCalledOnce();
    view.rerender(section({ onCheck, checking: true }));
    view.rerender(section({ onCheck, checking: false }));

    expect(view.container.textContent).toContain("Claude Code program not found");
    expect(view.container.textContent).toContain("Install Claude Code, or choose the path");
    view.unmount();
  });

  it("shows no error when the check found the program", () => {
    const view = mount(section({}));
    click(buttonLabelled(view.container, "Find") as HTMLElement);
    view.rerender(section({ checking: true }));
    view.rerender(
      section({
        checking: false,
        status: { ...missing, executable_path: "/usr/bin/claude", state: "Ready" },
      }),
    );
    expect(view.container.textContent).not.toContain("program not found");
    view.unmount();
  });
});

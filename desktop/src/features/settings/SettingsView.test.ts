// @vitest-environment happy-dom
import { createElement as h, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query, queryOf } from "../../components/mountForTest";
import { SettingsView } from "./SettingsView";
import { MenuButton } from "../../components";

vi.mock("./GeneralSettings", () => ({ GeneralSettings: () => h(SettingsMenu) }));
vi.mock("./AgentPage", () => ({ AgentPage: () => null }));
vi.mock("./ModelsPage", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./ModelsPage")>()),
  ModelsPage: () => null,
}));
vi.mock("./ProvidersPage", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./ProvidersPage")>()),
  ProvidersPage: () => null,
}));
vi.mock("./ExtensionsSettings", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./ExtensionsSettings")>()),
  ExtensionsSettings: () => null,
}));
vi.mock("./StorageSettings", () => ({ StorageSettings: () => null }));
vi.mock("./AboutSettings", () => ({ AboutSettings: () => null }));
vi.mock("../../app/TitleBar", () => ({ dragRegion: () => ({}) }));
vi.mock("../../app/WindowControls", () => ({ WindowControls: () => null }));

function SettingsMenu() {
  const [open, setOpen] = useState(false);
  return h(MenuButton, {
    label: "Settings actions",
    icon: h("span", null, "…"),
    open,
    onOpenChange: setOpen,
    actions: [{ label: "Example action", onSelect: vi.fn() }],
  });
}

function enterText(input: HTMLInputElement, text: string) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, text);
  fire(input, "input");
}

function Harness() {
  const [open, setOpen] = useState(false);
  return h(
    "div",
    null,
    h(
      "button",
      {
        onClick: () => {
          setOpen(true);
        },
      },
      "Settings",
    ),
    h("input", { "aria-label": "Workspace draft", defaultValue: "Unsent comment" }),
    open
      ? h(SettingsView, {
          appearance: {
            preference: "system",
            saved: false,
            failure: null,
            reload: vi.fn(),
            setPreference: vi.fn(),
          },
          host: { kind: "loading" },
          onClose: () => {
            setOpen(false);
          },
        })
      : null,
  );
}

const sectionTitles = (): (string | null)[] =>
  [...document.querySelectorAll('[role="option"]')].map((entry) => entry.textContent);

describe("full-window Settings", () => {
  it("lists the settings pages in navigation order", () => {
    const view = mount(h(Harness));
    click(query(view.container, "button"));
    expect(sectionTitles()).toEqual([
      "General",
      "Remote control",
      "Providers",
      "Models",
      "Agent",
      "Extensions",
      "Storage and diagnostics",
      "About",
    ]);
    view.unmount();
  });

  it("finds every control where it lives now and no control twice (REQ-133.1)", () => {
    const view = mount(h(Harness));
    click(query(view.container, "button"));
    const search = queryOf(document.body, 'input[aria-label="Search settings"]', HTMLInputElement);
    const found = (text: string): (string | null)[] => {
      enterText(search, text);
      return sectionTitles();
    };
    for (const provider of [
      "MCP servers",
      "Plugins",
      "Skills",
      "Web access",
      "Protection",
      "Check protection",
    ]) {
      expect(found(provider)).toEqual(["Providers"]);
    }
    for (const provider of [
      "Usage limits",
      "Refresh limits",
      "Check again",
      "Sign out",
      "Program",
      "ChatGPT",
      "Codex",
      "Claude Code",
    ]) {
      expect(found(provider)).toEqual(["Providers"]);
    }
    expect(found("Auto review")).toEqual(["Providers"]);
    for (const models of ["Default models", "Discussions", "Diagram repair", "Refresh models"]) {
      expect(found(models)).toEqual(["Models"]);
    }
    for (const agent of ["Instructions", "Second agent", "Let others talk to my agent"]) {
      expect(found(agent)).toEqual(["Agent"]);
    }
    expect(found("Specification changes")).toEqual([]);
    expect(found("Apply directly")).toEqual([]);
    // The refiner has a model only; the default agent mode is chosen per specification.
    expect(found("Prompt refiner")).toEqual(["Models"]);
    expect(found("Agent mode for new specifications")).toEqual([]);
    expect(found("Debug diagnostics")).toEqual(["Storage and diagnostics"]);
    expect(found("Pair Android phone")).toEqual(["Remote control"]);
    expect(found("Safety")).toEqual([]);
    view.unmount();
  });

  it("keeps the workspace mounted and inert, and restores focus and the draft on Back", () => {
    const view = mount(h(Harness));
    const entry = query(view.container, "button");
    const draft = queryOf(view.container, "input", HTMLInputElement);
    entry.focus();
    click(entry);
    expect(document.activeElement?.getAttribute("aria-label")).toBe("Settings sections");
    expect(view.container.inert).toBe(true);
    expect(queryOf(view.container, "input", HTMLInputElement)).toBe(draft);
    click(query(document.body, 'button[aria-label="Back"]'));
    expect(document.querySelector(".settings-view")).toBeNull();
    expect(view.container.inert).toBe(false);
    expect(document.activeElement).toBe(entry);
    expect(draft.value).toBe("Unsent comment");
    view.unmount();
  });

  it("clears search on the first Escape and returns to the workspace on the second", () => {
    const view = mount(h(Harness));
    click(query(view.container, "button"));
    const search = queryOf(document.body, 'input[aria-label="Search settings"]', HTMLInputElement);
    enterText(search, "models");
    expect(sectionTitles()).toEqual(["Models"]);
    pressKey(search, "Escape");
    expect(search.value).toBe("");
    expect(document.querySelector(".settings-view")).not.toBeNull();
    pressKey(search, "Escape");
    expect(document.querySelector(".settings-view")).toBeNull();
    view.unmount();
  });

  it("uses Escape to dismiss a Settings menu and its focus tooltip before leaving the page", () => {
    const view = mount(h(Harness));
    click(query(view.container, "button"));
    click(query(document.body, 'button[aria-label="Settings actions"]'));
    pressKey(query(document.body, '[role="menuitem"]'), "Escape");
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(document.querySelector(".settings-view")).not.toBeNull();
    expect(document.querySelector('[role="tooltip"]')).not.toBeNull();
    pressKey(query(document.body, 'button[aria-label="Settings actions"]'), "Escape");
    expect(document.querySelector('[role="tooltip"]')).toBeNull();
    expect(document.querySelector(".settings-view")).not.toBeNull();
    pressKey(query(document.body, 'button[aria-label="Settings actions"]'), "Escape");
    expect(document.querySelector(".settings-view")).toBeNull();
    view.unmount();
  });
});

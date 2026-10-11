// @vitest-environment happy-dom
import { createElement as h, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, fire, mount, pressKey, query, queryOf } from "../../components/mountForTest";
import { SettingsView } from "./SettingsView";

vi.mock("./GeneralSettings", () => ({ GeneralSettings: () => null }));
vi.mock("./AgentPage", () => ({ AgentPage: () => null }));
vi.mock("./PromptsSettings", () => ({ PromptsSettings: () => null }));
vi.mock("./StorageSettings", () => ({ StorageSettings: () => null }));
vi.mock("./AboutSettings", () => ({ AboutSettings: () => null }));
vi.mock("../../app/TitleBar", () => ({ dragRegion: () => ({}) }));
vi.mock("../../app/WindowControls", () => ({ WindowControls: () => null }));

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
          appearance: { preference: "system", failure: null, reload: vi.fn(), setPreference: vi.fn() },
          host: { kind: "loading" },
          onClose: () => {
            setOpen(false);
          },
        })
      : null,
  );
}

describe("full-window Settings", () => {
  it("lives outside workspace layout, keeps it mounted and inert, and restores focus and the draft on Back", () => {
    const view = mount(h(Harness));
    const entry = query(view.container, "button");
    const draft = queryOf(view.container, "input", HTMLInputElement);
    entry.focus();
    click(entry);
    expect(view.container.querySelector(".settings-view")).toBeNull();
    expect(query(document.body, ".settings-view").parentElement).toBe(document.body);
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
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(search, "models");
    fire(search, "input");
    expect([...document.querySelectorAll(".settings-nav-title")].map((entry) => entry.textContent)).toEqual([
      "Agent",
    ]);
    pressKey(search, "Escape");
    expect(search.value).toBe("");
    expect(document.querySelector(".settings-view")).not.toBeNull();
    pressKey(search, "Escape");
    expect(document.querySelector(".settings-view")).toBeNull();
    view.unmount();
  });
});

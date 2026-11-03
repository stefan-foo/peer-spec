// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { click, mount, query, queryOf } from "../../components/mountForTest";
import type {
  ModelPickerState,
  ModelVisibilityRow,
  PresentationPreferences,
  ProviderKind,
  ProviderStatus,
} from "../../generated/bindings";
import { setProviderModelsShown } from "../../ipc/agentSettings";
import { presentationPreferences, updateLayoutPreferences } from "../../ipc/catalog";
import { ModelVisibilitySettings } from "./ModelVisibilitySettings";

vi.mock("../../ipc/agentSettings", () => ({
  toggleModelVisibility: vi.fn().mockResolvedValue(null),
  setProviderModelsShown: vi.fn().mockResolvedValue(null),
}));

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/catalog", async (original) => ({
  ...(await original<typeof import("../../ipc/catalog")>()),
  presentationPreferences: vi.fn(),
  updateLayoutPreferences: vi.fn(),
}));

/** The saved presentation preferences the core would hold, as far as this table reads them. */
let savedPreferences: PresentationPreferences;

function savedWithCollapsed(...collapsed: ProviderKind[]): PresentationPreferences {
  return {
    appearance: "system",
    external_application_path: "",
    manual_project_order: [],
    navigator_pinned: true,
    navigator_width: 248,
    inline_chat_rail_docked: false,
    inline_chat_rail_expanded: false,
    discussions_panel_width: 360,
    side_chat_width: 320,
    side_chat_height: 480,
    collapsed_projects: [],
    collapsed_model_providers: collapsed,
    discussion_list_hidden: false,
  };
}

beforeEach(() => {
  vi.mocked(setProviderModelsShown).mockClear();
  savedPreferences = savedWithCollapsed();
  vi.mocked(presentationPreferences).mockReset();
  vi.mocked(presentationPreferences).mockImplementation(() => Promise.resolve(savedPreferences));
  vi.mocked(updateLayoutPreferences).mockReset();
  vi.mocked(updateLayoutPreferences).mockImplementation((change) => {
    savedPreferences = { ...savedPreferences, ...change };
    return Promise.resolve();
  });
});

function row(provider: ProviderKind, id: string, name: string, shown: boolean): ModelVisibilityRow {
  return {
    model: {
      provider,
      id,
      display_name: name,
      description: "",
      reasoning_efforts: ["medium"],
      default_reasoning_effort: "medium",
      resolved_id: null,
      image_input: "Supported",
    },
    shown,
    can_toggle: true,
    reasoning: [{ effort: "medium", shown: true, can_toggle: false }],
  };
}

/** The core's snapshot of `rows`, with each provider's group as the core reports it. */
function pickerOf(...rows: ModelVisibilityRow[]): ModelPickerState {
  const providers = [...new Set(rows.map((entry) => entry.model.provider))];
  const allShown = rows.filter((entry) => entry.shown).length;
  return {
    models: [],
    unavailable: false,
    rows,
    groups: providers.map((provider) => {
      const own = rows.filter((entry) => entry.model.provider === provider);
      const shown = own.filter((entry) => entry.shown).length;
      return { provider, shown, total: own.length, can_hide_all: shown === 0 || shown < allShown };
    }),
  };
}

function status(provider: ProviderKind, overrides: Partial<ProviderStatus> = {}): ProviderStatus {
  return {
    provider,
    display_name: provider === "codex" ? "Codex" : "Claude Code",
    enabled: true,
    executable_path: null,
    version: null,
    state: "Ready",
    sign_in: "NotRequired",
    sign_in_support: { in_app: false, command: null, api_key: "NotOffered" },
    protection: "Unconfined",
    model_source: "Program",
    ...overrides,
  };
}

const astra = (shown: boolean) => row("codex", "a", "Astra", shown);
const borealis = (shown: boolean) => row("codex", "b", "Borealis", shown);
const opus = (shown: boolean) => row("claude", "o", "Opus", shown);
const sonnet = (shown: boolean) => row("claude", "s", "Sonnet", shown);

function headings(container: HTMLElement): string[] {
  return [...container.querySelectorAll(".settings-model-group-head")].map((head) =>
    [...head.children]
      .map((part) => part.textContent)
      .filter((text) => text !== "")
      .join(" "),
  );
}

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function mountTable(
  picker: ModelPickerState,
  providers: ProviderStatus[],
  onOpenProvider: (provider: ProviderKind) => void = vi.fn(),
  onSaved: () => Promise<void> = vi.fn().mockResolvedValue(undefined),
) {
  return mount(h(ModelVisibilitySettings, { picker, providers, onSaved, onOpenProvider, onClose: vi.fn() }));
}

function disclosure(container: HTMLElement, name: string): HTMLElement {
  const found = [...container.querySelectorAll<HTMLElement>("button[aria-expanded]")].find((entry) =>
    entry.textContent.includes(name),
  );
  if (found === undefined) throw new Error(`No disclosure for ${name}`);
  return found;
}

describe("Models table groups", () => {
  it("orders groups as the core reports the providers, with the core's shown counts", () => {
    const view = mountTable(pickerOf(astra(true), borealis(false), opus(true), sonnet(true)), [
      status("claude"),
      status("codex"),
    ]);
    expect(headings(view.container)).toEqual([
      "Claude Code 2 of 2 shown Hide all",
      "Codex 1 of 2 shown Show all",
    ]);
    view.unmount();
  });

  it("saves a collapsed group in the presentation preferences and reads it back after a restart", async () => {
    const picker = pickerOf(astra(true), opus(true));
    const providers = [status("codex"), status("claude")];
    const view = mountTable(picker, providers);
    await settle();
    const claude = disclosure(view.container, "Claude Code");
    expect(claude.getAttribute("aria-expanded")).toBe("true");
    click(claude);
    expect(claude.getAttribute("aria-expanded")).toBe("false");
    expect(updateLayoutPreferences).toHaveBeenCalledTimes(1);
    expect(updateLayoutPreferences).toHaveBeenLastCalledWith({ collapsed_model_providers: ["claude"] });
    view.unmount();

    const again = mountTable(picker, providers);
    await settle();
    expect(disclosure(again.container, "Codex").getAttribute("aria-expanded")).toBe("true");
    expect(disclosure(again.container, "Claude Code").getAttribute("aria-expanded")).toBe("false");
    const body = query(again.container, '[aria-label="Claude Code models"]').parentElement;
    expect(body?.hidden).toBe(true);
    again.unmount();
  });

  it("shows every model of a group with one core command", async () => {
    const onSaved = vi.fn().mockResolvedValue(undefined);
    const view = mountTable(
      pickerOf(astra(true), borealis(false), opus(true)),
      [status("codex"), status("claude")],
      vi.fn(),
      onSaved,
    );
    click(query(view.container, 'button[aria-label="Show all Codex models"]'));
    await settle();
    expect(setProviderModelsShown).toHaveBeenCalledExactlyOnceWith("codex", true);
    expect(onSaved).toHaveBeenCalledOnce();
    view.unmount();
  });

  it("hides every model of a group", async () => {
    const view = mountTable(pickerOf(astra(true), opus(true), sonnet(true)), [
      status("codex"),
      status("claude"),
    ]);
    click(query(view.container, 'button[aria-label="Hide all Claude Code models"]'));
    await settle();
    expect(setProviderModelsShown).toHaveBeenCalledExactlyOnceWith("claude", false);
    view.unmount();
  });

  it("refuses to hide the group the core says holds the last shown models, and says why", async () => {
    vi.useFakeTimers();
    const view = mountTable(pickerOf(astra(false), borealis(false), opus(true), sonnet(true)), [
      status("codex"),
      status("claude"),
    ]);
    const hide = query(view.container, 'button[aria-label="Hide all Claude Code models"]');
    expect(hide.getAttribute("aria-disabled")).toBe("true");
    click(hide);
    await act(async () => {
      await Promise.resolve();
    });
    expect(setProviderModelsShown).not.toHaveBeenCalled();
    act(() => {
      hide.dispatchEvent(new PointerEvent("pointerenter", { pointerType: "mouse" }));
      vi.advanceTimersByTime(5_000);
    });
    expect(document.querySelector('[role="tooltip"]')?.textContent).toBe("Keep at least one model shown");
    // The group with nothing shown can still show its models.
    expect(
      query(view.container, 'button[aria-label="Show all Codex models"]').getAttribute("aria-disabled"),
    ).toBeNull();
    view.unmount();
    vi.useRealTimers();
  });

  it("gives a provider that is off its reason and a link to its row on Providers instead of a group", () => {
    const onOpenProvider = vi.fn();
    const view = mountTable(
      pickerOf(astra(true)),
      [status("codex"), status("claude", { enabled: false, state: "Disabled" })],
      onOpenProvider,
    );
    expect(headings(view.container)).toEqual(["Codex 1 of 1 shown Hide all", "Claude Code Off Providers"]);
    expect(view.container.querySelectorAll('[role="table"]')).toHaveLength(1);
    expect(view.container.querySelectorAll("button[aria-expanded]")).toHaveLength(1);
    click(query(view.container, 'button[aria-label="Open Claude Code in Providers"]'));
    expect(onOpenProvider).toHaveBeenCalledWith("claude");
    view.unmount();
  });

  it("words why a provider that lists no models is not ready", () => {
    const view = mountTable(pickerOf(astra(true)), [
      status("codex"),
      status("claude", { state: { TooOld: { minimum: "2.1.296" } } }),
    ]);
    expect(headings(view.container)[1]).toBe("Claude Code Too old Providers");
    view.unmount();
  });

  it("says why a collapse could not be saved and keeps the group collapsed", async () => {
    vi.mocked(updateLayoutPreferences).mockRejectedValue(new Error("disk full"));
    const view = mountTable(pickerOf(astra(true), opus(true)), [status("codex"), status("claude")]);
    await settle();
    click(disclosure(view.container, "Claude Code"));
    await settle();
    expect(view.container.textContent).toContain(
      "The collapsed model groups could not be saved: Error: disk full",
    );
    expect(disclosure(view.container, "Claude Code").getAttribute("aria-expanded")).toBe("false");
    view.unmount();
  });

  it("labels a provider whose list is the built-in one, with the reason behind its info button", async () => {
    const view = mountTable(pickerOf(astra(true), opus(true)), [
      status("codex"),
      status("claude", { model_source: { Curated: { reason: "the program did not answer" } } }),
    ]);
    await settle();
    const labels = [...view.container.querySelectorAll(".settings-model-group-source")];
    expect(labels).toHaveLength(1);
    expect(labels[0]?.firstChild?.textContent).toBe("Built-in list");
    expect(labels[0]?.closest("section")?.getAttribute("aria-labelledby")).toBe(
      disclosure(view.container, "Claude Code").closest("h4")?.id,
    );
    const info = query(view.container, 'button[aria-label="About the Claude Code model list"]');
    expect(info.getAttribute("aria-describedby")).not.toBeNull();
    expect(view.container.textContent).toContain("not from the Claude Code program");
    expect(view.container.textContent).toContain("Reason: the program did not answer");
    view.unmount();
  });

  it("searches across groups and lists a match from a collapsed group", async () => {
    savedPreferences = savedWithCollapsed("claude");
    const view = mountTable(pickerOf(astra(true), borealis(false), opus(true), sonnet(true)), [
      status("codex"),
      status("claude"),
    ]);
    await settle();
    const search = queryOf(view.container, 'input[aria-label="Search models"]', HTMLInputElement);
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(search, "sonn");
      search.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(headings(view.container)).toEqual(["Claude Code 2 of 2 shown Hide all"]);
    const names = [...view.container.querySelectorAll(".settings-table-row .settings-table-label")].map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["Sonnet"]);
    expect(disclosure(view.container, "Claude Code").getAttribute("aria-expanded")).toBe("true");
    view.unmount();
  });
});

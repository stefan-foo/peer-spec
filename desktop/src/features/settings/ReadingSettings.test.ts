// @vitest-environment happy-dom
import { act, createElement as h } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { mount, queryOf } from "../../components/mountForTest";
import type { PresentationPreferences } from "../../generated/bindings";
import { presentationPreferences, updateDiscussionTether, updateReadingPreferences } from "../../ipc/catalog";
import { ReadingSettings } from "./ReadingSettings";

vi.mock("../../app/useSettingsChanged", () => ({ useSettingsRevision: () => 0 }));
vi.mock("../../ipc/host", () => ({
  hasHost: () => true,
  describeFailure: (error: unknown) => String(error),
}));
vi.mock("../../ipc/catalog", async (original) => ({
  ...(await original<typeof import("../../ipc/catalog")>()),
  presentationPreferences: vi.fn(),
  updateReadingPreferences: vi.fn(),
  updateDiscussionTether: vi.fn(),
}));

const saved: PresentationPreferences = {
  appearance: "dark",
  external_application_path: "",
  manual_project_order: [],
  reader_font: "system_sans",
  reader_size: 15,
  reader_measure: "wide",
  discussion_measure: "fluid",
  reader_line_spacing: "comfortable",
  discussion_tether: false,
};

async function settle(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
  });
}

function selectWidth(container: HTMLElement, value: string, label = "Line width"): void {
  const control = queryOf(container, `select[aria-label="${label}"]`, HTMLSelectElement);
  act(() => {
    control.value = value;
    control.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(presentationPreferences).mockResolvedValue(saved);
  vi.mocked(updateReadingPreferences).mockResolvedValue();
  vi.mocked(updateDiscussionTether).mockResolvedValue();
});

describe("Reading width settings", () => {
  it("adds a custom percentage and restores presets without losing the chosen font or size", async () => {
    const view = mount(h(ReadingSettings));
    await settle();
    selectWidth(view.container, "custom");
    await settle();
    expect(updateReadingPreferences).toHaveBeenLastCalledWith({
      reader_measure: "full",
      reader_width_percent: 80,
    });
    const percent = queryOf(
      view.container,
      'input[aria-label="Custom reading width percentage"]',
      HTMLInputElement,
    );
    expect(percent.value).toBe("80");
    expect(queryOf(view.container, '[aria-label="Reading preview"]', HTMLDivElement).style.width).toBe("80%");
    selectWidth(view.container, "wide");
    await settle();
    expect(updateReadingPreferences).toHaveBeenLastCalledWith({
      reader_measure: "wide",
      reader_width_percent: null,
    });
    expect(view.container.querySelector('input[aria-label="Custom reading width percentage"]')).toBeNull();
    view.unmount();
  });

  it("loads a custom percentage and refuses an invalid edit without silently clamping or saving", async () => {
    vi.mocked(presentationPreferences).mockResolvedValue({ ...saved, reader_width_percent: 90 });
    const view = mount(h(ReadingSettings));
    await settle();
    expect(queryOf(view.container, 'select[aria-label="Line width"]', HTMLSelectElement).value).toBe(
      "custom",
    );
    const percent = queryOf(
      view.container,
      'input[aria-label="Custom reading width percentage"]',
      HTMLInputElement,
    );
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(percent, "29");
      percent.dispatchEvent(new Event("input", { bubbles: true }));
      percent.dispatchEvent(new Event("change", { bubbles: true }));
    });
    act(() => {
      percent.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
    });
    await settle();
    expect(updateReadingPreferences).not.toHaveBeenCalled();
    expect(view.container.textContent).toContain("Enter a whole percentage from 30 to 100");
    expect(percent.getAttribute("aria-invalid")).toBe("true");
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(percent, "75");
      percent.dispatchEvent(new Event("input", { bubbles: true }));
    });
    act(() => {
      percent.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
    });
    await settle();
    expect(updateReadingPreferences).toHaveBeenLastCalledWith({
      reader_measure: "wide",
      reader_width_percent: 75,
    });
    expect(queryOf(view.container, '[aria-label="Reading preview"]', HTMLDivElement).style.width).toBe("75%");
    view.unmount();
  });
});

describe("Discussion width setting", () => {
  it("saves the discussion width apart from the document line width", async () => {
    const view = mount(h(ReadingSettings));
    await settle();
    expect(queryOf(view.container, 'select[aria-label="Discussion width"]', HTMLSelectElement).value).toBe(
      "fluid",
    );
    selectWidth(view.container, "narrow", "Discussion width");
    await settle();
    expect(updateReadingPreferences).toHaveBeenLastCalledWith({
      discussion_measure: "narrow",
      discussion_width_percent: null,
    });
    selectWidth(view.container, "custom", "Discussion width");
    await settle();
    expect(updateReadingPreferences).toHaveBeenLastCalledWith({
      discussion_measure: "full",
      discussion_width_percent: 80,
    });
    expect(
      view.container.querySelector('input[aria-label="Custom discussion width percentage"]'),
    ).not.toBeNull();
    expect(view.container.querySelector('input[aria-label="Custom reading width percentage"]')).toBeNull();
    view.unmount();
  });
});

describe("Discussion tether setting", () => {
  it("starts off and saves the switch at once", async () => {
    const view = mount(h(ReadingSettings));
    await settle();
    const toggle = queryOf(
      view.container,
      'button[role="switch"][aria-label="Connect open discussion to its passage"]',
      HTMLButtonElement,
    );
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    act(() => {
      toggle.click();
    });
    await settle();
    expect(updateDiscussionTether).toHaveBeenCalledWith(true);
    expect(updateReadingPreferences).not.toHaveBeenCalled();
    view.unmount();
  });
});

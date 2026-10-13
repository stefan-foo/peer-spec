// @vitest-environment happy-dom
import { createElement as h } from "react";
import { act } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { useAppCommand, useAppCommandSources } from "../../app/appCommands";
import { type Mounted, click, mount, pressKey, query, queryOf } from "../../components/mountForTest";
import type { CatalogPresentation } from "../../generated/bindings";
import { CommandPalette } from "./CommandPalette";

vi.mock("../../ipc/appCommands", () => ({ listenAppCommands: () => Promise.resolve(() => undefined) }));

const openDiscussion = vi.fn();
vi.mock("../discussions/DiscussionsContext", () => ({
  useDiscussionScope: () => ({ specificationId: "s1" }),
  useDiscussionAnchors: () => ({ anchors: new Map() }),
  useDiscussionActions: () => ({ selectAtPassage: vi.fn(), openDiscussion }),
}));
vi.mock("../discussions/useDiscussionList", () => ({
  useDiscussionList: () => ({
    items: [{ id: "d1", title: "Scope of editing", resolved: false }],
    hasMore: false,
    loading: false,
    failure: null,
    loadMore: () => undefined,
  }),
}));
const row = { project_id: null, relative_path: "", path: "", available: true };
vi.mock("../projects/useCatalog", () => ({
  useCatalog: () => ({
    presentation: {
      projects: [{ label: "Peer Spec", specifications: [{ ...row, id: "s1", title: "Editing" }] }],
      standalone_specs: [],
    } as unknown as CatalogPresentation,
  }),
}));

let view: Mounted | null = null;

afterEach(() => {
  view?.unmount();
  view = null;
});

function Host({
  onOpenSpecification,
  onSettings,
}: {
  onOpenSpecification: () => void;
  onSettings: () => void;
}) {
  useAppCommandSources();
  useAppCommand("open_settings", onSettings);
  return h("div", null, h("button", { id: "before" }), h(CommandPalette, { onOpenSpecification }));
}

function openPalette(onOpenSpecification = vi.fn(), onSettings = vi.fn()) {
  view = mount(h(Host, { onOpenSpecification, onSettings }));
  const before = queryOf(view.container, "#before", HTMLButtonElement);
  before.focus();
  pressKey(before, "k", { ctrlKey: true });
  return { before, onOpenSpecification, onSettings };
}

function typeInto(input: HTMLInputElement, text: string): void {
  act(() => {
    // The prototype setter bypasses React's value tracking, as typing does.
    const descriptor = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    // eslint-disable-next-line @typescript-eslint/unbound-method -- called on `input` below
    const setValue = descriptor?.set;
    setValue?.call(input, text);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

function optionLabels(): string[] {
  return Array.from(document.querySelectorAll('[role="option"]')).map(
    (option) => option.querySelector(".command-palette-row-label")?.textContent ?? "",
  );
}

describe("command palette", () => {
  it("opens with Ctrl+K as a combobox over a listbox", () => {
    openPalette();
    const input = queryOf(document, '[role="combobox"]', HTMLInputElement);
    const listbox = query(document, '[role="listbox"]');
    expect(input.getAttribute("aria-controls")).toBe(listbox.id);
    expect(input.getAttribute("aria-activedescendant")).toBe(
      document.querySelector('[role="option"][aria-selected="true"]')?.id,
    );
    expect(optionLabels()).toContain("Settings");
  });

  it("filters while typing and runs the chosen command after closing", () => {
    vi.useFakeTimers();
    try {
      const { onSettings } = openPalette();
      const input = queryOf(document, '[role="combobox"]', HTMLInputElement);
      typeInto(input, "settin");
      expect(optionLabels()).toEqual(["Settings"]);
      pressKey(input, "Enter");
      expect(document.querySelector("dialog")).toBeNull();
      act(() => {
        vi.runAllTimers();
      });
      expect(onSettings).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });

  it("moves with the arrows and opens the chosen specification", () => {
    const { onOpenSpecification } = openPalette();
    const input = queryOf(document, '[role="combobox"]', HTMLInputElement);
    typeInto(input, "edit");
    expect(optionLabels()).toEqual(["Editing", "Scope of editing"]);
    pressKey(input, "ArrowDown");
    expect(document.querySelector('[role="option"][aria-selected="true"]')?.textContent).toContain(
      "Scope of editing",
    );
    pressKey(input, "ArrowUp");
    pressKey(input, "Enter");
    expect(onOpenSpecification).toHaveBeenCalledWith("s1");
  });

  it("opens a discussion of the shown specification", () => {
    openDiscussion.mockClear();
    openPalette();
    typeInto(queryOf(document, '[role="combobox"]', HTMLInputElement), "scope");
    click(query(document, '[role="option"]'));
    expect(openDiscussion).toHaveBeenCalledWith("d1");
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("closes on Escape and gives focus back to where it was", () => {
    const { before } = openPalette();
    const dialog = queryOf(document, "dialog", HTMLDialogElement);
    act(() => {
      dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
    });
    expect(document.querySelector("dialog")).toBeNull();
    expect(document.activeElement).toBe(before);
  });
});

// @vitest-environment happy-dom
import { createElement as h, type ReactElement, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { click, mount, pressKey, query } from "./mountForTest";
import { ListRow, SelectableList } from "./SelectableList";

type Item = { id: string; title: string };

const items: Item[] = [
  { id: "a", title: "Update cancellation rules" },
  { id: "b", title: "Suggest exact changes" },
  { id: "c", title: "Rewrite the retry section" },
];

function Harness({ initial }: { initial: string | undefined }): ReactElement {
  const [selected, setSelected] = useState<string | undefined>(initial);
  return h(SelectableList<Item>, {
    label: "Requests",
    items,
    getId: (item) => item.id,
    selectedId: selected,
    onSelect: setSelected,
    renderItem: (item) => h(ListRow, { title: item.title }),
  });
}

function selectedTitles(container: HTMLElement): Array<string | null> {
  return [...container.querySelectorAll("[role=option]")]
    .filter((option) => option.getAttribute("aria-selected") === "true")
    .map((option) => option.textContent);
}

describe("SelectableList", () => {
  it("is a named listbox of options with the selection marked", () => {
    const view = mount(h(Harness, { initial: "b" }));
    const list = query(view.container, "[role=listbox]");
    expect(list.getAttribute("aria-label")).toBe("Requests");
    expect(view.container.querySelectorAll("[role=option]")).toHaveLength(3);
    expect(selectedTitles(view.container)).toEqual(["Suggest exact changes"]);
    expect(list.getAttribute("aria-activedescendant")).toBe(query(view.container, "[aria-selected=true]").id);
    view.unmount();
  });

  it("moves the selection with the arrow keys and stops at the ends", () => {
    const view = mount(h(Harness, { initial: "a" }));
    const list = query(view.container, "[role=listbox]");
    pressKey(list, "ArrowDown");
    expect(selectedTitles(view.container)).toEqual(["Suggest exact changes"]);
    pressKey(list, "ArrowDown");
    pressKey(list, "ArrowDown");
    expect(selectedTitles(view.container)).toEqual(["Rewrite the retry section"]);
    pressKey(list, "ArrowUp");
    expect(selectedTitles(view.container)).toEqual(["Suggest exact changes"]);
    pressKey(list, "Home");
    expect(selectedTitles(view.container)).toEqual(["Update cancellation rules"]);
    pressKey(list, "ArrowUp");
    expect(selectedTitles(view.container)).toEqual(["Update cancellation rules"]);
    pressKey(list, "End");
    expect(selectedTitles(view.container)).toEqual(["Rewrite the retry section"]);
    view.unmount();
  });

  it("selects the first row on ArrowDown when nothing is selected", () => {
    const view = mount(h(Harness, { initial: undefined }));
    pressKey(query(view.container, "[role=listbox]"), "ArrowDown");
    expect(selectedTitles(view.container)).toEqual(["Update cancellation rules"]);
    view.unmount();
  });

  it("selects a row on click", () => {
    const view = mount(h(Harness, { initial: "a" }));
    click(query(view.container, "[role=option]:nth-child(3)"));
    expect(selectedTitles(view.container)).toEqual(["Rewrite the retry section"]);
    view.unmount();
  });

  it("hides the focus ring after a pointer press until the next key", () => {
    const view = mount(h(Harness, { initial: "a" }));
    const list = query(view.container, "[role=listbox]");
    expect(list.dataset.pointerFocus).toBeUndefined();
    query(view.container, "[role=option]:nth-child(2)").dispatchEvent(
      new Event("pointerdown", { bubbles: true }),
    );
    expect(list.dataset.pointerFocus).toBe("true");
    pressKey(list, "ArrowDown");
    expect(list.dataset.pointerFocus).toBeUndefined();
    view.unmount();
  });

  it("leaves unrelated keys to the browser", () => {
    const view = mount(h(Harness, { initial: "a" }));
    const event = pressKey(query(view.container, "[role=listbox]"), "x");
    expect(event.defaultPrevented).toBe(false);
    view.unmount();
  });

  it("shows the empty content instead of a listbox without items", () => {
    const view = mount(
      h(SelectableList<string>, {
        label: "Requests",
        items: [],
        getId: (item) => item,
        selectedId: undefined,
        onSelect: vi.fn(),
        renderItem: (item) => item,
        emptyContent: "No activity yet",
      }),
    );
    expect(view.container.querySelector("[role=listbox]")).toBeNull();
    expect(view.container.textContent).toBe("No activity yet");
    view.unmount();
  });
});

// @vitest-environment happy-dom
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type Mounted, click, mount, pressKey, query } from "../../components/mountForTest";
import { type DiscussionRailHost, DiscussionRailHostContext } from "../reader/discussionRail";
import { DiscussionRail, type RailEntry } from "./DiscussionRail";

const entry = (id: string, title: string, overrides: Partial<RailEntry> = {}): RailEntry => ({
  id,
  title,
  location: "Line 3",
  unread: false,
  resolved: false,
  unposted: false,
  attention: null,
  ...overrides,
});

// The renderer's order differs from the document's: "b" is on the first block.
const entries = [
  entry("a", "Naming", { unread: true }),
  entry("b", "Scope"),
  entry("c", "Same block as Naming"),
];
const host: DiscussionRailHost = {
  extents: { a: { start: 0.5, end: 0.6 }, b: { start: 0.1, end: 0.2 }, c: { start: 0.5, end: 0.6 } },
  frameHeight: () => 1000,
  zoom: 1,
};

describe("the discussion rail", () => {
  let mounted: Mounted | null = null;
  beforeEach(() => {
    // happy-dom lays nothing out: a 1200 px wide frame leaves a margin for titled entries.
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(1000);
  });
  afterEach(() => {
    mounted?.unmount();
    mounted = null;
    vi.restoreAllMocks();
  });

  const render = (props: Partial<Parameters<typeof DiscussionRail>[0]> = {}) => {
    const actions = { onToggle: vi.fn(), onActivate: vi.fn(), onClose: vi.fn() };
    mounted = mount(
      createElement(
        DiscussionRailHostContext.Provider,
        { value: host },
        createElement(DiscussionRail, { entries, openId: null, shown: true, ...actions, ...props }),
      ),
    );
    const buttons = [...mounted.container.querySelectorAll<HTMLElement>(".discussion-rail-entry")];
    return { container: mounted.container, buttons, ...actions };
  };

  it("places each entry at its block in document order, stacking those on one block", () => {
    const { buttons } = render();
    expect(buttons.map((button) => button.dataset.entryId)).toEqual(["b", "a", "c"]);
    expect(buttons.map((button) => button.style.top)).toEqual(["100px", "500px", "548px"]);
    expect(buttons[1]?.getAttribute("aria-label")).toBe("Naming, Line 3, open, unread");
    expect(buttons[1]?.querySelector(".discussion-rail-unread")).not.toBeNull();
  });

  it("shows each entry as a title over where the passage is and its state, with a bar beside its passage", () => {
    const { buttons, container } = render();
    expect(buttons[1]?.querySelector(".discussion-rail-title")?.textContent).toBe("Naming");
    expect(buttons[1]?.querySelector(".discussion-rail-caption")?.textContent).toBe("Line 3 · Open");
    // The whole title is the tooltip, since the line is cut; a bar spans each passage in the gap.
    expect(buttons[1]?.title).toBe("Naming");
    const bars = [...container.querySelectorAll<HTMLElement>(".discussion-rail-extent")];
    expect(bars.map((bar) => [bar.style.top, bar.style.height])).toEqual([
      ["100px", "100px"],
      ["500px", "100px"],
      ["500px", "100px"],
    ]);
  });

  it("is one tab stop that arrow keys move through, and opens or closes cards", () => {
    const { buttons, onActivate, onClose } = render({ openId: "a" });
    // The open card's entry is the tab stop.
    expect(buttons.map((button) => button.tabIndex)).toEqual([-1, 0, -1]);
    const [first, second, third] = buttons;
    if (first === undefined || second === undefined || third === undefined) throw new Error("three entries");
    expect(second.getAttribute("aria-pressed")).toBe("true");
    pressKey(second, "ArrowDown");
    expect(document.activeElement).toBe(third);
    pressKey(third, "Home");
    expect(document.activeElement).toBe(first);
    click(first);
    expect(onActivate).toHaveBeenCalledWith("b");
    pressKey(first, "Escape");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("hides its entries but keeps its toggle when hidden", () => {
    const { container, buttons, onToggle } = render({ shown: false });
    expect(buttons).toHaveLength(0);
    const toggle = query(container, "[data-rail-toggle]");
    expect(toggle.getAttribute("aria-label")).toBe("Show discussions beside the text (3)");
    click(toggle);
    expect(onToggle).toHaveBeenCalledTimes(1);
  });
});

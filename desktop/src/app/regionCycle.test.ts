// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { focusNextRegion, nextRegionIndex } from "./regionCycle";

describe("F6 region cycling", () => {
  it("moves to the next region and wraps around in both directions", () => {
    expect(nextRegionIndex(0, 5, 1)).toBe(1);
    expect(nextRegionIndex(4, 5, 1)).toBe(0);
    expect(nextRegionIndex(0, 5, -1)).toBe(4);
  });

  it("starts at the first region (Shift+F6: the last) when the focus is in none", () => {
    expect(nextRegionIndex(-1, 3, 1)).toBe(0);
    expect(nextRegionIndex(-1, 3, -1)).toBe(2);
    expect(nextRegionIndex(-1, 0, 1)).toBe(-1);
  });
});

describe("focusNextRegion", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    document.body.replaceChildren();
  });

  it("focuses a region's current choice before its first control, then its first control", () => {
    // happy-dom lays nothing out; every element counts as drawn here.
    vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([{}] as unknown as DOMRectList);
    const root = document.createElement("div");
    root.innerHTML =
      '<nav id="shell-navigator"><button>Projects</button><div role="treeitem" tabindex="-1" aria-selected="true">SPEC-1</div></nav>' +
      '<header class="titlebar-content"><button>Toggle navigator</button></header>';
    document.body.append(root);
    expect(focusNextRegion(root, 1)).toBe(true);
    expect(document.activeElement?.textContent).toBe("SPEC-1");
    expect(focusNextRegion(root, 1)).toBe(true);
    expect(document.activeElement?.textContent).toBe("Toggle navigator");
  });

  it("leaves a focused document iframe for the panel and returns to the document going backward", () => {
    vi.spyOn(HTMLElement.prototype, "getClientRects").mockReturnValue([{}] as unknown as DOMRectList);
    const root = document.createElement("div");
    root.innerHTML =
      '<div class="shell-content"><div class="document-reader"><iframe tabindex="0"></iframe></div></div>' +
      '<aside id="shell-panel"><button>New discussion</button></aside>';
    document.body.append(root);
    const frame = root.querySelector("iframe") as HTMLIFrameElement;
    frame.focus();
    expect(focusNextRegion(root, 1)).toBe(true);
    expect(document.activeElement?.textContent).toBe("New discussion");
    expect(focusNextRegion(root, -1)).toBe(true);
    expect(document.activeElement).toBe(frame);
    const dialog = document.createElement("dialog");
    dialog.open = true;
    document.body.append(dialog);
    expect(focusNextRegion(root, 1)).toBe(false);
    expect(document.activeElement).toBe(frame);
  });
});

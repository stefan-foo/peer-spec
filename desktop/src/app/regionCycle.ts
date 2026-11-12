import { type RefObject, useEffect } from "react";

/**
 * F6 and Shift+F6 move the focus between the window's regions (SPEC-015 proposal §7.3): navigator,
 * document bar, document, Discussions panel, title bar, and around again. A region that is hidden or
 * absent (a closed panel, Home without a document) is skipped.
 */
const regionSelectors: readonly string[] = [
  "#shell-navigator:not([data-hidden-region])",
  ".shell-content .document-bar",
  ".shell-content .document-reader, .shell-content .reader",
  "#shell-panel:not([data-hidden-region])",
  "#shell-git:not([data-hidden-region])",
  ".titlebar-content",
];

/** What takes the focus in a region, in this order: its current choice, its first control, the region itself. */
const choiceTargets = '[aria-selected="true"], [aria-current="true"]';
const controlTargets =
  '[tabindex="0"], button:not(:disabled), a[href], input:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** The region after (or before, for -1) the one holding `current`; the first one when none holds it. */
export function nextRegionIndex(containing: number, count: number, direction: 1 | -1): number {
  if (count === 0) return -1;
  if (containing < 0) return direction === 1 ? 0 : count - 1;
  return (containing + direction + count) % count;
}

function visible(element: HTMLElement): boolean {
  return element.getClientRects().length > 0 && element.closest("[inert]") === null;
}

function firstVisible(region: HTMLElement, selector: string): HTMLElement | undefined {
  return [...region.querySelectorAll<HTMLElement>(selector)].find(visible);
}

/** Focuses `region`'s current choice, else its first control, else the region itself; returns whether one took it. */
function focusRegion(region: HTMLElement): boolean {
  for (const target of [firstVisible(region, choiceTargets), firstVisible(region, controlTargets)]) {
    target?.focus();
    if (target !== undefined && document.activeElement === target) return true;
  }
  if (!region.hasAttribute("tabindex")) region.tabIndex = -1;
  region.focus();
  return document.activeElement === region;
}

/** Moves the focus to the next region in `direction`; returns whether one took it. */
export function focusNextRegion(root: HTMLElement, direction: 1 | -1): boolean {
  // A modal owns focus, including when the request came from its document iframe.
  if (document.querySelector("dialog[open]") !== null) return false;
  const regions = regionSelectors
    .map((selector) => root.querySelector<HTMLElement>(selector))
    .filter((region): region is HTMLElement => region !== null && visible(region));
  const active = document.activeElement;
  const containing = regions.findIndex((region) => active !== null && region.contains(active));
  const first = nextRegionIndex(containing, regions.length, direction);
  // A region that cannot take the focus is passed over for the one after it.
  for (let step = 0; step < regions.length; step += 1) {
    const region = regions[(first + step * direction + regions.length) % regions.length];
    if (region !== undefined && focusRegion(region)) return true;
  }
  return false;
}

/** Listens for F6 and Shift+F6 in the window while mounted. */
export function useRegionCycling(root: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "F6" || event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented)
        return;
      const shell = root.current;
      if (shell === null) return;
      if (focusNextRegion(shell, event.shiftKey ? -1 : 1)) event.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [root]);
}

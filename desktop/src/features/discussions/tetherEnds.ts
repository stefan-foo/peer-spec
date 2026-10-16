import { useEffect, useState } from "react";

import { ValueStore, useStoreValue } from "../../app/valueStore";

/** A rectangle in some element's client coordinates. */
export interface TetherRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * The document end of the tether: the pin that holds the open discussion, as the reader's frame
 * reported it (`focusedDiscussionPlacement`), in the frame's client coordinates.
 */
export interface TetherPin {
  discussionId: string;
  /** The reader's frame; `rect` and `columnRight` are in its client coordinates. */
  frame: HTMLElement;
  /** The reader's scroll container: the part of the document that is visible. */
  viewport: HTMLElement;
  rect: TetherRect;
  /** The right edge of the reading column, where a pin scrolled out of view leaves from. */
  columnRight: number;
}

/** The panel end of the tether: the quoted passage at the top of the open thread. */
export interface TetherQuote {
  discussionId: string;
  element: HTMLElement;
}

/** Floating reader controls that must stay clear of the ribbon, clipped by their scroll viewport. */
export interface TetherOverlay {
  element: HTMLElement;
  viewport: HTMLElement;
}

/** What the tether connects; `active` while the overlay is mounted (the setting is on and the panel is beside the reader). */
export interface TetherEnds {
  active: boolean;
  pin: TetherPin | null;
  quote: TetherQuote | null;
}

const noEnds: TetherEnds = { active: false, pin: null, quote: null };

/**
 * The discussion tether's state in this window: the overlay (`DiscussionTether`) activates it while
 * it is drawn, and only then does the reader report the open pin and the panel register the quoted
 * passage. Each end is replaced by its owner and cleared only by the element that set it, so a
 * surface going away never clears another's end. `drawn` names the discussion whose ribbon is on
 * screen, so its quoted passage takes the ribbon's tint.
 */
class DiscussionTetherState {
  readonly ends = new ValueStore<TetherEnds>(noEnds);
  readonly drawn = new ValueStore<string | null>(null);
  readonly overlay = new ValueStore<TetherOverlay | null>(null);

  activate(): void {
    this.ends.set({ ...noEnds, active: true });
  }

  /** Forgets both ends: nothing reports them until the overlay is activated again. */
  deactivate(): void {
    this.ends.set(noEnds);
    this.drawn.set(null);
    this.overlay.set(null);
  }

  /** The visible reader owns its floating control layer; inactive tethers retain no DOM references. */
  setOverlay(overlay: TetherOverlay): void {
    if (this.ends.get().active) this.overlay.set(overlay);
  }

  clearOverlay(element: HTMLElement): void {
    if (this.overlay.get()?.element === element) this.overlay.set(null);
  }

  setPin(pin: TetherPin): void {
    if (this.ends.get().active) this.ends.update((ends) => ({ ...ends, pin }));
  }

  /** Clears the pin when `frame` reported it. */
  clearPin(frame: HTMLElement | null): void {
    if (frame !== null && this.ends.get().pin?.frame === frame) {
      this.ends.update((ends) => ({ ...ends, pin: null }));
    }
  }

  setQuote(quote: TetherQuote): void {
    if (this.ends.get().active) this.ends.update((ends) => ({ ...ends, quote }));
  }

  /** Clears the quote when `element` registered it. */
  clearQuote(element: HTMLElement): void {
    if (this.ends.get().quote?.element === element) {
      this.ends.update((ends) => ({ ...ends, quote: null }));
    }
  }
}

export const discussionTether = new DiscussionTetherState();

/** Whether the tether overlay is drawn in this window, so the reader reports the open pin. */
export function useTetherActive(): boolean {
  return useStoreValue(discussionTether.ends, (ends) => ends.active);
}

/**
 * Registers the quoted passage of `discussionId` (absent: a presentation without the tether) as
 * the tether's panel end while the tether is active. `register` is the passage card's ref callback;
 * `tethered` is whether the ribbon flows into it now.
 */
export function useTetheredQuote(discussionId: string | undefined): {
  register: (element: HTMLElement | null) => void;
  tethered: boolean;
} {
  const active = useTetherActive();
  const tethered = useStoreValue(discussionTether.drawn, (drawn) => drawn !== null && drawn === discussionId);
  const [element, setElement] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (!active || discussionId === undefined || element === null) return;
    discussionTether.setQuote({ discussionId, element });
    return () => {
      discussionTether.clearQuote(element);
    };
  }, [active, discussionId, element]);
  return { register: setElement, tethered };
}

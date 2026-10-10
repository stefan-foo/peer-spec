/**
 * Input-method composition (REQ-057.3): while an IME is composing, Enter confirms the candidate
 * and Escape cancels it; neither may send the message or close the pane or card.
 *
 * Chromium reports the confirming Enter as a composing key (`isComposing`, key code 229). WebKit
 * (the macOS web view) ends the composition first and then delivers that same Enter, so the guard
 * also refuses a key that arrives within a few milliseconds of `compositionend`.
 */

/** How long after `compositionend` a key still belongs to the composition (WebKit's ordering). */
export const compositionEndGraceMilliseconds = 50;

/** The parts of a keyboard event the guard reads. */
export interface GuardedKey {
  isComposing: boolean;
  keyCode: number;
  timeStamp: number;
}

/** Remembers whether a composition is in progress, and when the last one ended. */
export class ImeGuard {
  private composing = false;
  private endedAt = Number.NEGATIVE_INFINITY;

  /** `compositionstart`. */
  start(): void {
    this.composing = true;
  }

  /** `compositionend`, with the event's time stamp. */
  end(timeStamp: number): void {
    this.composing = false;
    this.endedAt = timeStamp;
  }

  /** Whether a composition is in progress right now (the skill popup does not act on it). */
  get isComposing(): boolean {
    return this.composing;
  }

  /** Whether this key belongs to a composition, so Enter and Escape must be left to the IME. */
  owns(key: GuardedKey): boolean {
    return (
      this.composing ||
      key.isComposing ||
      key.keyCode === 229 ||
      key.timeStamp - this.endedAt < compositionEndGraceMilliseconds
    );
  }
}

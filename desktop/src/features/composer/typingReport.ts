/** Typing reports are refreshed at most this often per discussion (SPEC-018 REQ-119.3). */
export const typingRefreshMs = 3000;

/**
 * Turns the composer's keystrokes into typing reports for the core: the first keystroke in a
 * discussion reports it, later ones at most every {@link typingRefreshMs}, and {@link stop} reports
 * that typing ended (after a send, or when the composer leaves). The core keeps the lease and the
 * host expires it, so a missed stop only lingers for the lease. No text is ever reported.
 */
export class TypingReport {
  private discussion: string | null = null;
  private reportedAt = 0;

  constructor(private readonly report: (discussion: string | null) => void) {}

  /** A keystroke in `discussion` at `now` (milliseconds). */
  keystroke(discussion: string, now: number): void {
    if (this.discussion === discussion && now - this.reportedAt < typingRefreshMs) return;
    this.discussion = discussion;
    this.reportedAt = now;
    this.report(discussion);
  }

  /** Typing ended; reported only after a keystroke was. */
  stop(): void {
    if (this.discussion === null) return;
    this.discussion = null;
    this.report(null);
  }
}

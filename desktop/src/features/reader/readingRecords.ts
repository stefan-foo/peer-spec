import { useEffect, useSyncExternalStore } from "react";

import type { DocumentReading } from "../../generated/bindings";
import { readingHistory, recentSpecifications, recordDocumentReading } from "../../ipc/catalog";
import { describeFailure, hasHost } from "../../ipc/host";
import type { DocumentKey } from "./readerState";

/** The core's reading history, as the window reads and writes it; replaced in tests. */
export interface ReadingApi {
  /** The documents read most recently, newest first. */
  history: () => Promise<readonly DocumentReading[]>;
  /** The newest reading of each registered specification, newest first. */
  recent: () => Promise<readonly DocumentReading[]>;
  record: (reading: DocumentReading) => Promise<unknown>;
}

const hostApi: ReadingApi = {
  history: async () => (await readingHistory()).documents,
  recent: recentSpecifications,
  record: recordDocumentReading,
};

/** What the views of the recorded readings show. */
export interface ReadingSnapshot {
  /** The first read finished (or failed); until then no position or last document is known. */
  loaded: boolean;
  failure: string | null;
  /** The newest reading of each specification, newest first: the recent specifications. */
  recent: readonly DocumentReading[];
}

/** How long a position must rest before it is recorded (Q2). */
const settleMilliseconds = 800;

const documentKeyOf = (reading: Pick<DocumentReading, "specification_id" | "relative_path">): string =>
  `${reading.specification_id}\u0000${reading.relative_path}`;

/**
 * The documents read and where each was left (SPEC-015 Q2, REQ-096): the window's view of the
 * core's reading history. It records a document when it is shown and its position once the
 * scrolling rests, and answers which document a specification was last read at and where. The core
 * owns the history and its limits; this keeps the window's copy current without reading it again.
 * Positions are ten-thousandths of the scrollable height, so they survive another text size or width.
 */
export class ReadingRecords {
  private snapshot: ReadingSnapshot = { loaded: false, failure: null, recent: [] };
  private positions = new Map<string, DocumentReading>();
  private readonly listeners = new Set<() => void>();
  private starting: Promise<void> | null = null;
  private pending: { reading: DocumentReading; timer: ReturnType<typeof setTimeout> } | null = null;

  constructor(private readonly api: ReadingApi = hostApi) {}

  /** Reads the history once; further calls share that read. */
  start(): Promise<void> {
    this.starting ??= this.load();
    return this.starting;
  }

  private async load(): Promise<void> {
    try {
      const [history, recent] = await Promise.all([this.api.history(), this.api.recent()]);
      // A reading recorded while the history was read is newer than what was read.
      for (const reading of [...history].reverse()) {
        if (!this.positions.has(documentKeyOf(reading))) this.positions.set(documentKeyOf(reading), reading);
      }
      const newer = this.snapshot.recent.filter(
        (held) => !recent.some((read) => read.specification_id === held.specification_id),
      );
      this.set({ loaded: true, failure: null, recent: [...newer, ...recent] });
    } catch (error: unknown) {
      this.set({ loaded: true, failure: describeFailure(error) });
    }
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly getSnapshot = (): ReadingSnapshot => this.snapshot;

  private set(change: Partial<ReadingSnapshot>): void {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }

  /** The document `specificationId` was last read at, or `null` when it was never read. */
  lastDocumentOf(specificationId: string): string | null {
    return (
      this.snapshot.recent.find((reading) => reading.specification_id === specificationId)?.relative_path ??
      null
    );
  }

  /** Where `document` was left, in ten-thousandths of its scrollable height, or `null` when never read. */
  positionOf(document: DocumentKey): number | null {
    return (
      this.positions.get(
        documentKeyOf({ specification_id: document.specificationId, relative_path: document.path }),
      )?.scroll_position ?? null
    );
  }

  /**
   * `document` is shown: it becomes the newest reading, at the position it was left at (the top
   * when it was never read). Waits for the history, so a position not read yet is not overwritten.
   */
  shown = (document: DocumentKey): void => {
    void this.start().then(() => {
      this.write({
        specification_id: document.specificationId,
        relative_path: document.path,
        scroll_position: this.positionOf(document) ?? 0,
      });
    });
  };

  /** `document` rests at `position`; recorded once the scrolling has rested for a moment. */
  settled = (document: DocumentKey, position: number): void => {
    const reading: DocumentReading = {
      specification_id: document.specificationId,
      relative_path: document.path,
      scroll_position: Math.min(10_000, Math.max(0, Math.round(position))),
    };
    if (this.pending !== null) {
      clearTimeout(this.pending.timer);
      // A position of another document is not lost by moving on.
      if (documentKeyOf(this.pending.reading) !== documentKeyOf(reading)) this.write(this.pending.reading);
    }
    this.pending = {
      reading,
      timer: setTimeout(() => {
        this.pending = null;
        this.write(reading);
      }, settleMilliseconds),
    };
  };

  private write(reading: DocumentReading): void {
    const held = this.positions.get(documentKeyOf(reading));
    const newest = this.snapshot.recent[0];
    if (
      held?.scroll_position === reading.scroll_position &&
      newest !== undefined &&
      documentKeyOf(newest) === documentKeyOf(reading)
    ) {
      return;
    }
    this.positions.set(documentKeyOf(reading), reading);
    this.set({
      recent: [
        reading,
        ...this.snapshot.recent.filter((entry) => entry.specification_id !== reading.specification_id),
      ],
    });
    this.api.record(reading).catch((error: unknown) => {
      this.set({ failure: describeFailure(error) });
    });
  }
}

/** The window's reading records. */
export const readingRecords = new ReadingRecords();

/** The window's recorded readings; starts reading the history when the window has a host. */
export function useReadingRecords(): ReadingSnapshot {
  useEffect(() => {
    if (hasHost()) void readingRecords.start();
  }, []);
  return useSyncExternalStore(readingRecords.subscribe, readingRecords.getSnapshot);
}

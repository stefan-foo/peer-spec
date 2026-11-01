import { useEffect, useSyncExternalStore } from "react";

import { ValueStore } from "../../app/valueStore";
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
  private readonly store = new ValueStore<ReadingSnapshot>({ loaded: false, failure: null, recent: [] });
  /** The newest reading of each document, oldest first: a document read again moves to the end. */
  private positions = new Map<string, DocumentReading>();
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
      const newer = this.store
        .get()
        .recent.filter((held) => !recent.some((read) => read.specification_id === held.specification_id));
      this.set({ loaded: true, failure: null, recent: [...newer, ...recent] });
    } catch (error: unknown) {
      this.set({ loaded: true, failure: describeFailure(error) });
    }
  }

  readonly subscribe = this.store.subscribe;

  readonly getSnapshot = this.store.get;

  private set(change: Partial<ReadingSnapshot>): void {
    this.store.update((snapshot) => ({ ...snapshot, ...change }));
  }

  /** The document `specificationId` was last read at, or `null` when it was never read. */
  lastDocumentOf(specificationId: string): string | null {
    return (
      this.store.get().recent.find((reading) => reading.specification_id === specificationId)
        ?.relative_path ?? null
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
   * The documents of `specificationId` in the history, most recently read first (the Documents
   * pop-up's recent documents). Empty until the history is read.
   */
  recentDocumentsOf(specificationId: string): string[] {
    const paths: string[] = [];
    for (const reading of this.positions.values()) {
      if (reading.specification_id === specificationId) paths.push(reading.relative_path);
    }
    return paths.reverse();
  }

  /**
   * `to` opens where `from` is read now (the variant switch moving to the same file of a sibling
   * folder), in the window's copy only: showing `to` records it. The pending position of `from`, if
   * its scrolling has not rested yet, is the one carried. Nothing changes when `from` was never read.
   */
  carryPosition(from: DocumentKey, to: DocumentKey): void {
    const fromKey = documentKeyOf({ specification_id: from.specificationId, relative_path: from.path });
    const position =
      this.pending !== null && documentKeyOf(this.pending.reading) === fromKey
        ? this.pending.reading.scroll_position
        : this.positionOf(from);
    if (position === null) return;
    const reading: DocumentReading = {
      specification_id: to.specificationId,
      relative_path: to.path,
      scroll_position: position,
    };
    this.positions.delete(documentKeyOf(reading));
    this.positions.set(documentKeyOf(reading), reading);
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
    const newest = this.store.get().recent[0];
    if (
      held?.scroll_position === reading.scroll_position &&
      newest !== undefined &&
      documentKeyOf(newest) === documentKeyOf(reading)
    ) {
      return;
    }
    // Deleted first, so the map's order stays the reading order.
    this.positions.delete(documentKeyOf(reading));
    this.positions.set(documentKeyOf(reading), reading);
    this.set({
      recent: [
        reading,
        ...this.store.get().recent.filter((entry) => entry.specification_id !== reading.specification_id),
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

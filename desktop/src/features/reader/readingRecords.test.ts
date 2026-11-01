import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { DocumentReading } from "../../generated/bindings";
import { type ReadingApi, ReadingRecords } from "./readingRecords";

const reading = (specification: string, path: string, position = 0): DocumentReading => ({
  specification_id: specification,
  relative_path: path,
  scroll_position: position,
});

function records(history: DocumentReading[], recent: DocumentReading[] = history) {
  const record = vi.fn<ReadingApi["record"]>().mockResolvedValue(null);
  const store = new ReadingRecords({
    history: () => Promise.resolve(history),
    recent: () => Promise.resolve(recent),
    record,
  });
  return { store, record };
}

describe("the recorded readings", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("answers the last document and the position of what was read before", async () => {
    const { store } = records(
      [reading("a", "design.md", 4200), reading("a", "requirements.md", 900)],
      [reading("a", "design.md", 4200)],
    );
    await store.start();
    expect(store.lastDocumentOf("a")).toBe("design.md");
    expect(store.lastDocumentOf("b")).toBeNull();
    expect(store.positionOf({ specificationId: "a", path: "requirements.md" })).toBe(900);
    expect(store.positionOf({ specificationId: "a", path: "tasks.md" })).toBeNull();
  });

  it("records a document when it is shown at the position it was left at, not at the top", async () => {
    const { store, record } = records(
      [reading("a", "design.md", 4200), reading("a", "requirements.md", 900)],
      [reading("a", "design.md", 4200)],
    );
    store.shown({ specificationId: "a", path: "requirements.md" });
    await vi.advanceTimersByTimeAsync(0);
    expect(record).toHaveBeenCalledTimes(1);
    expect(record).toHaveBeenCalledWith(reading("a", "requirements.md", 900));
    expect(store.lastDocumentOf("a")).toBe("requirements.md");
    // Showing the newest document again records nothing new.
    store.shown({ specificationId: "a", path: "requirements.md" });
    await vi.advanceTimersByTimeAsync(0);
    expect(record).toHaveBeenCalledOnce();
  });

  it("lists a specification's documents most recently read first", async () => {
    const { store } = records([reading("a", "design.md"), reading("b", "x.md"), reading("a", "tasks.md")]);
    await store.start();
    expect(store.recentDocumentsOf("a")).toEqual(["design.md", "tasks.md"]);
    store.shown({ specificationId: "a", path: "tasks.md" });
    await vi.advanceTimersByTimeAsync(0);
    expect(store.recentDocumentsOf("a")).toEqual(["tasks.md", "design.md"]);
  });

  it("opens a sibling file where the shown one is read, its unrested position included", async () => {
    const { store, record } = records([reading("a", "p1/page.html", 3000)]);
    await store.start();
    const from = { specificationId: "a", path: "p1/page.html" };
    const to = { specificationId: "a", path: "p2/page.html" };
    store.carryPosition(from, to);
    expect(store.positionOf(to)).toBe(3000);
    store.settled(from, 5000);
    store.carryPosition(from, { specificationId: "a", path: "p3/page.html" });
    expect(store.positionOf({ specificationId: "a", path: "p3/page.html" })).toBe(5000);
    // Carrying records nothing; showing the file does.
    expect(record).not.toHaveBeenCalled();
    store.carryPosition(
      { specificationId: "a", path: "never-read.html" },
      { specificationId: "a", path: "x.html" },
    );
    expect(store.positionOf({ specificationId: "a", path: "x.html" })).toBeNull();
  });

  it("records a position once scrolling rests, keeping the last of a burst", async () => {
    const { store, record } = records([]);
    await store.start();
    const document = { specificationId: "a", path: "design.md" };
    store.settled(document, 1000);
    store.settled(document, 2500.4);
    await vi.advanceTimersByTimeAsync(500);
    expect(record).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(500);
    expect(record).toHaveBeenCalledTimes(1);
    expect(record).toHaveBeenCalledWith(reading("a", "design.md", 2500));
    expect(store.positionOf(document)).toBe(2500);
  });

  it("does not lose the position of a document left before it rested", async () => {
    const { store, record } = records([]);
    await store.start();
    store.settled({ specificationId: "a", path: "design.md" }, 3000);
    store.settled({ specificationId: "a", path: "tasks.md" }, 100);
    expect(record).toHaveBeenCalledTimes(1);
    expect(record).toHaveBeenCalledWith(reading("a", "design.md", 3000));
    await vi.advanceTimersByTimeAsync(1000);
    expect(record).toHaveBeenLastCalledWith(reading("a", "tasks.md", 100));
  });

  it("keeps a position within the document", async () => {
    const { store, record } = records([]);
    await store.start();
    store.settled({ specificationId: "a", path: "design.md" }, 12_000);
    await vi.advanceTimersByTimeAsync(1000);
    expect(record).toHaveBeenCalledTimes(1);
    expect(record).toHaveBeenCalledWith(reading("a", "design.md", 10_000));
  });

  it("says why the history could not be read, and does not guess a position", async () => {
    const store = new ReadingRecords({
      history: () => Promise.reject(new Error("The store is busy.")),
      recent: () => Promise.resolve([]),
      record: () => Promise.resolve(null),
    });
    await store.start();
    expect(store.getSnapshot()).toMatchObject({ loaded: true, recent: [] });
    expect(store.getSnapshot().failure).not.toBeNull();
    expect(store.positionOf({ specificationId: "a", path: "design.md" })).toBeNull();
  });
});

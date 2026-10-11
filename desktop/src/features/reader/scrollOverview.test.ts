import { describe, expect, it } from "vitest";
import { parseScrollOverview } from "./scrollOverview";

describe("verified overview passages", () => {
  it("rejects invalid geometry while preserving renderer generation and measured fractions", () => {
    const report = { generation: "3", height: 1000, markers: { c1: { start: 0.1, end: 0.4 } } };
    expect(parseScrollOverview(report)).toEqual(report);
    expect(parseScrollOverview({ ...report, height: 0 })).toBeNull();
    expect(parseScrollOverview({ ...report, markers: { c1: { start: 0.8, end: 0.4 } } })).toBeNull();
  });
});

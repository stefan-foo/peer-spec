import { describe, expect, it } from "vitest";

import { TypingReport, typingRefreshMs } from "./typingReport";

describe("TypingReport", () => {
  it("reports continuous typing at most once per 3 s (SCN-357)", () => {
    const reports: (string | null)[] = [];
    const typing = new TypingReport((discussion) => reports.push(discussion));
    // A keystroke every 100 ms for 20 s.
    for (let now = 0; now < 20_000; now += 100) typing.keystroke("d1", now);
    expect(typingRefreshMs).toBe(3000);
    expect(reports).toEqual(Array.from({ length: 7 }, () => "d1"));
  });

  it("reports a new discussion at once and a stop only after typing", () => {
    const reports: (string | null)[] = [];
    const typing = new TypingReport((discussion) => reports.push(discussion));
    typing.stop();
    typing.keystroke("d1", 0);
    typing.keystroke("d2", 10);
    typing.stop();
    typing.stop();
    typing.keystroke("d2", 20);
    expect(reports).toEqual(["d1", "d2", null, "d2"]);
  });
});

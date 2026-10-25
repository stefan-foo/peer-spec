import { describe, expect, it } from "vitest";

import type { VersionEntry } from "../../generated/bindings";
import { versionAuthor, versionDays } from "./versionHistoryModel";

const now = new Date(2026, 9, 25, 15, 0, 0);

function entry(id: number, minutesAgo: number, overrides: Partial<VersionEntry> = {}): VersionEntry {
  return {
    entry_id: id,
    kind: "OwnChange",
    person_id: "self",
    proposal_id: null,
    conversation_id: null,
    recorded_at: new Date(now.getTime() - minutesAgo * 60_000).toISOString(),
    summary: `Change ${String(id)}`,
    before_revision: null,
    after_revision: null,
    stored: true,
    undone: false,
    ...overrides,
  };
}

describe("versionDays", () => {
  it("groups consecutive own changes within ten minutes and keeps other kinds apart", () => {
    const days = versionDays(
      [
        entry(5, 1),
        entry(4, 8),
        entry(3, 14, { kind: "AgentChange", person_id: null, proposal_id: "p", conversation_id: "c" }),
        entry(2, 20),
        entry(1, 40),
      ],
      now,
    );
    expect(days).toHaveLength(1);
    expect(days[0]?.label).toBe("Today");
    const rows = days[0]?.rows ?? [];
    expect(rows.map((row) => (row.kind === "group" ? row.entries.map((e) => e.entry_id) : row.entry.entry_id))).toEqual([
      [5, 4],
      3,
      2,
      1,
    ]);
  });

  it("chains a group while each step is within ten minutes and splits it by day", () => {
    const days = versionDays([entry(3, 5), entry(2, 14), entry(1, 24 * 60 + 30)], now);
    expect(days.map((day) => day.label)).toEqual(["Today", "Yesterday"]);
    expect(days[0]?.rows).toHaveLength(1);
    expect(days[0]?.rows[0]).toMatchObject({ kind: "group", id: 3 });
  });

  it("does not group changes of different people", () => {
    const days = versionDays([entry(2, 1), entry(1, 2, { person_id: "guest" })], now);
    expect(days[0]?.rows).toHaveLength(2);
  });
});

describe("versionAuthor", () => {
  it("names the person or the agent", () => {
    expect(versionAuthor(entry(1, 1))).toBe("You");
    expect(versionAuthor(entry(2, 1, { kind: "AgentChange", person_id: null }))).toBe("Agent");
  });
});

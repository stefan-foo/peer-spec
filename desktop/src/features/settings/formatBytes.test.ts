import { describe, expect, it } from "vitest";

import { formatBytes } from "./formatBytes";

describe("formatBytes", () => {
  it("uses decimal units like the native Storage settings", () => {
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(999)).toBe("999 bytes");
    expect(formatBytes(12_345)).toBe("12 KB");
    expect(formatBytes(1_500_000)).toBe("1.5 MB");
    expect(formatBytes(2_340_000_000)).toBe("2.3 GB");
  });
});

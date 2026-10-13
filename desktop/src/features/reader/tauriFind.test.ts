// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import shim from "../../../../renderer/hosts/tauri.js?raw";
import protocol from "../../../../renderer/protocol.json";

/** Custom Highlight fixture retains its ranges so clearing invalidates prior painted matches. */
class TestHighlight extends Set<Range> {
  constructor(...ranges: Range[]) {
    super(ranges);
  }
}

describe("Tauri document find highlights", () => {
  it("replaces a short query and clears every old match for no matches and empty criteria", () => {
    document.body.innerHTML = '<main id="document"><p>Embrade Em example</p></main>';
    const highlights = new Map<string, TestHighlight>();
    vi.stubGlobal("Highlight", TestHighlight);
    vi.stubGlobal("CSS", { highlights });
    Object.assign(window, {
      peerSpecProtocol: protocol,
      peerSpecTauriOrigins: { asset: "asset:", renderer: "renderer:" },
    });
    (0, eval)(shim);
    const find = Reflect.get(window, "peerSpecFindInDocument") as (
      query: string,
      step: string,
    ) => { count: number };
    expect(find("Em", "first").count).toBe(2);
    const old = highlights.get("peer-spec-find");
    if (old === undefined) throw new Error("No initial highlights");
    expect(find("Embrade", "first").count).toBe(1);
    expect(old.size).toBe(0);
    expect(Array.from(highlights.get("peer-spec-find") ?? [], (range) => range.toString())).toEqual([
      "Embrade",
    ]);
    expect(find("missing", "first").count).toBe(0);
    expect(highlights.size).toBe(0);
    find("Em", "first");
    const last = highlights.get("peer-spec-find");
    if (last === undefined) throw new Error("No restored highlights");
    expect(find("", "first").count).toBe(0);
    expect(last.size).toBe(0);
    expect(highlights.size).toBe(0);
    vi.unstubAllGlobals();
  });
});

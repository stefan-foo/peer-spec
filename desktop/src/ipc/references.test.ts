import { describe, expect, it, vi } from "vitest";

const call = vi.hoisted(() => vi.fn().mockResolvedValue(null));
vi.mock("./host", () => ({ call }));
import { openReference } from "./references";

describe("file reference confirmation", () => {
  it("sends the displayed outside path only for an explicit confirmation", async () => {
    const owner = { Specification: { specification_id: "spec" } } as const;
    await openReference(owner, "../file.rs#L2");
    expect(call).toHaveBeenLastCalledWith("open_reference", { owner, reference: "../file.rs#L2" });
    await openReference(owner, "../file.rs#L2", "/outside/file.rs");
    expect(call).toHaveBeenLastCalledWith("open_reference", {
      owner,
      reference: "../file.rs#L2",
      confirmed_outside_path: "/outside/file.rs",
    });
  });
});

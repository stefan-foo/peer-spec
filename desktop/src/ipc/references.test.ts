import { describe, expect, it, vi } from "vitest";

import { projectOwner, specificationOwner } from "./composer";
import { call } from "./host";
import { openReference } from "./references";

vi.mock("./host", () => ({
  call: vi.fn(() => Promise.resolve({ OpenInEditor: { path: "/repo/a.rs", line: 42 } })),
}));

describe("citation owner authority", () => {
  it("passes the actual project or specification owner with the inert locator", async () => {
    for (const owner of [projectOwner("project-a"), specificationOwner("spec-a")]) {
      await openReference(owner, "src/a.rs#L42");
      expect(call).toHaveBeenLastCalledWith("open_reference", { owner, reference: "src/a.rs#L42" });
    }
  });
});

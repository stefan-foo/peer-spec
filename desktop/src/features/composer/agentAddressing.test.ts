import { expect, it } from "vitest";
import { addressedMode } from "./agentAddressing";

it("recognizes only the own-agent mention and preserves explicit Ask/Edit", () => {
  expect(addressedMode("comment", "@agent what changed?")).toBe("ask");
  expect(addressedMode("agent", "@agent change it")).toBe("agent");
  expect(addressedMode("ask", "a question")).toBe("ask");
  for (const text of ["@Ana's-agent", "@agent-other", "email@agent", "@agents"]) {
    expect(addressedMode("comment", text)).toBe("comment");
  }
});

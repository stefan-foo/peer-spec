import { describe, expect, it } from "vitest";

import { splitPathTail } from "./PathText";

describe("splitPathTail", () => {
  it("keeps the last two segments of a Windows path", () => {
    expect(splitPathTail(String.raw`C:\Users\ada\AppData\Local\peerspec\data`)).toEqual({
      head: String.raw`C:\Users\ada\AppData\Local`,
      tail: String.raw`\peerspec\data`,
    });
  });

  it("keeps the last two segments of a POSIX path and ignores a trailing separator", () => {
    expect(splitPathTail("/Users/ada/Library/Application Support/Peer Spec/")).toEqual({
      head: "/Users/ada/Library",
      tail: "/Application Support/Peer Spec/",
    });
  });

  it("treats a short path as all tail", () => {
    expect(splitPathTail("/data")).toEqual({ head: "", tail: "/data" });
    expect(splitPathTail("/tmp/data")).toEqual({ head: "", tail: "/tmp/data" });
    expect(splitPathTail("data")).toEqual({ head: "", tail: "data" });
  });
});

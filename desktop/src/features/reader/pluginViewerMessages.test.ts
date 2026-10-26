import { describe, expect, it } from "vitest";

import {
  isViewerReady,
  isViewerRequest,
  readViewerRequest,
  viewerErrorResponse,
  viewerLoadMessage,
  viewerResultResponse,
} from "./pluginViewerMessages";

describe("extension viewer messages", () => {
  it("accepts only the ready message", () => {
    expect(isViewerReady({ type: "peer-spec/ready" })).toBe(true);
    expect(isViewerReady({ type: "peer-spec/load" })).toBe(false);
    expect(isViewerReady({ type: "ready" })).toBe(false);
    expect(isViewerReady("peer-spec/ready")).toBe(false);
    expect(isViewerReady(null)).toBe(false);
    expect(isViewerReady(undefined)).toBe(false);
  });

  it("builds the version 1 load message", () => {
    const document = { path: "a.hello.json", source: "{}", revision: "r1" };
    expect(viewerLoadMessage(document, "dark")).toEqual({
      type: "peer-spec/load",
      version: 1,
      document,
      appearance: "dark",
    });
  });

  it("reads a request to forward", () => {
    const read = readViewerRequest({ type: "peer-spec/request", id: "1", method: "simulate", params: { step: 2 } });
    expect(read).toEqual({ id: "1", method: "simulate", params: { step: 2 } });
    expect(read !== null && isViewerRequest(read)).toBe(true);
    expect(readViewerRequest({ type: "peer-spec/request", id: "2", method: "analyze" })).toEqual({
      id: "2",
      method: "analyze",
      params: null,
    });
  });

  it("ignores what cannot be answered", () => {
    expect(readViewerRequest({ type: "peer-spec/ready" })).toBeNull();
    expect(readViewerRequest({ type: "peer-spec/request", method: "analyze" })).toBeNull();
    expect(readViewerRequest({ type: "peer-spec/request", id: "", method: "analyze" })).toBeNull();
    expect(readViewerRequest({ type: "peer-spec/request", id: "x".repeat(65), method: "analyze" })).toBeNull();
    expect(readViewerRequest("peer-spec/request")).toBeNull();
  });

  it("answers a bad method or parameters at once", () => {
    for (const method of ["", "Analyze", "1st", "a b", "a".repeat(65), 7]) {
      const read = readViewerRequest({ type: "peer-spec/request", id: "1", method });
      expect(read).toEqual(viewerErrorResponse("1", "The request method is not valid."));
    }
    const large = readViewerRequest({
      type: "peer-spec/request",
      id: "1",
      method: "analyze",
      params: { text: "x".repeat(1024 * 1024) },
    });
    expect(large).toEqual(viewerErrorResponse("1", "The request parameters are larger than 1 MiB."));
    const cyclic: Record<string, unknown> = {};
    cyclic.self = cyclic;
    expect(readViewerRequest({ type: "peer-spec/request", id: "1", method: "analyze", params: cyclic })).toEqual(
      viewerErrorResponse("1", "The request parameters are not JSON."),
    );
  });

  it("builds both response shapes", () => {
    expect(viewerResultResponse("1", { steps: [] })).toEqual({
      type: "peer-spec/response",
      id: "1",
      result: { steps: [] },
    });
    expect(viewerErrorResponse("1", "No.")).toEqual({ type: "peer-spec/response", id: "1", error: { message: "No." } });
  });
});

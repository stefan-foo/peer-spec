import { describe, expect, it } from "vitest";

import {
  isViewerReady,
  isViewerRequest,
  readViewerPreferences,
  readViewerRequest,
  readViewerPointerMode,
  readViewerSelection,
  readViewerViewState,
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
      capabilities: { reference: false, refine: false },
      pointerMode: null,
      viewState: null,
      preferences: null,
    });
    expect(viewerLoadMessage(document, "light", undefined, null, { zoom: 2 }, { grid: true })).toMatchObject({
      viewState: { zoom: 2 },
      preferences: { grid: true },
    });
  });

  it("binds source actions to the loaded path and revision and rejects invalid UTF-16 boundaries", () => {
    const document = { path: "order.demo.yaml", revision: "r1", source: "id: 🦊\n" };
    const request = {
      type: "peer-spec/selection",
      id: "s1",
      action: "refine",
      path: document.path,
      revision: "r1",
      selection: { start_utf16: 0, end_utf16: document.source.length },
    };
    expect(readViewerSelection(request, document)).toEqual({
      id: "s1",
      action: "refine",
      selection: { start_utf16: 0, end_utf16: document.source.length, kind: "Text" },
    });
    for (const changed of [{ path: "other.demo.yaml" }, { revision: "r0" }]) {
      expect(readViewerSelection({ ...request, ...changed }, document)).toEqual(
        viewerErrorResponse("s1", "The document changed. Select the element again in the current model."),
      );
    }
    for (const selection of [
      null,
      {},
      { start_utf16: -1, end_utf16: 3 },
      { start_utf16: 2, end_utf16: 2 },
      { start_utf16: 0, end_utf16: 99 },
      { start_utf16: 0.5, end_utf16: 3 },
      { start_utf16: 0, end_utf16: 5 },
      { start_utf16: 5, end_utf16: 7 },
    ]) {
      expect(readViewerSelection({ ...request, selection }, document)).toEqual(
        viewerErrorResponse("s1", "Select a nonempty passage of the displayed document."),
      );
    }
    expect(readViewerSelection({ ...request, action: "submit" }, document)).toEqual(
      viewerErrorResponse("s1", "This viewer action is not supported."),
    );
    expect(readViewerSelection({ ...request, id: "" }, document)).toBeNull();
  });

  it("reads a request to forward", () => {
    const read = readViewerRequest({
      type: "peer-spec/request",
      id: "1",
      method: "simulate",
      params: { step: 2 },
    });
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
    expect(
      readViewerRequest({ type: "peer-spec/request", id: "x".repeat(65), method: "analyze" }),
    ).toBeNull();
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
    expect(
      readViewerRequest({ type: "peer-spec/request", id: "1", method: "analyze", params: cyclic }),
    ).toEqual(viewerErrorResponse("1", "The request parameters are not JSON."));
  });

  it("builds both response shapes", () => {
    expect(viewerResultResponse("1", { steps: [] })).toEqual({
      type: "peer-spec/response",
      id: "1",
      result: { steps: [] },
    });
    expect(viewerErrorResponse("1", "No.")).toEqual({
      type: "peer-spec/response",
      id: "1",
      error: { message: "No." },
    });
  });
});

it("accepts pointer changes only for the current document and supported modes", () => {
  const document = { path: "model.demo.yaml", revision: "r1", source: "model" };
  const request = { type: "peer-spec/pointer-mode", path: document.path, revision: "r1", mode: null };
  expect(readViewerPointerMode(request, document)).toEqual({ mode: null });
  expect(readViewerPointerMode({ ...request, mode: "own_agent" }, document)).toEqual({ mode: "own_agent" });
  for (const invalid of [
    null,
    { ...request, path: "other.demo.yaml" },
    { ...request, revision: "r0" },
    { ...request, mode: "chat" },
    { ...request, mode: undefined },
  ]) {
    expect(readViewerPointerMode(invalid, document)).toBeNull();
  }
});

it("keeps a JSON copy of view states of at most 256 KiB for the path the viewer names", () => {
  const state = { zoom: 2, at: new Date(0) };
  expect(readViewerViewState({ type: "peer-spec/view-state", path: "a.demo.yaml", state })).toEqual({
    path: "a.demo.yaml",
    state: { zoom: 2, at: "1970-01-01T00:00:00.000Z" },
  });
  expect(readViewerViewState({ type: "peer-spec/view-state", path: "a.demo.yaml", state: null })).toEqual({
    path: "a.demo.yaml",
    state: null,
  });
  const cyclic: Record<string, unknown> = {};
  cyclic.self = cyclic;
  for (const invalid of [
    null,
    { type: "peer-spec/view-state", state: 1 },
    { type: "peer-spec/view-state", path: "", state: 1 },
    { type: "peer-spec/view-state", path: "a.demo.yaml" },
    { type: "peer-spec/view-state", path: "a.demo.yaml", state: cyclic },
    { type: "peer-spec/view-state", path: "a.demo.yaml", state: "x".repeat(256 * 1024) },
    { type: "peer-spec/preferences", path: "a.demo.yaml", state: 1 },
  ]) {
    expect(readViewerViewState(invalid)).toBeNull();
  }
  // 256 KiB of JSON text exactly is kept.
  const fits = "x".repeat(256 * 1024 - 2);
  expect(readViewerViewState({ type: "peer-spec/view-state", path: "a", state: fits })?.state).toBe(fits);
});

it("accepts preferences only as a JSON object of at most 16 KiB", () => {
  expect(readViewerPreferences({ type: "peer-spec/preferences", preferences: { grid: true } })).toEqual({
    grid: true,
  });
  for (const preferences of [null, [1], 3, "text", new Date(0), { text: "x".repeat(16 * 1024) }, undefined]) {
    expect(readViewerPreferences({ type: "peer-spec/preferences", preferences })).toBeNull();
  }
  expect(readViewerPreferences({ type: "peer-spec/view-state", preferences: {} })).toBeNull();
});

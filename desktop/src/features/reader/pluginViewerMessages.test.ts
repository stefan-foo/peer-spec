import { describe, expect, it } from "vitest";

import rendererProtocol from "../../../../renderer/protocol.json";

import {
  isViewerReady,
  isViewerRequest,
  maxAskTextLength,
  readViewerDecision,
  readViewerFullScreen,
  readViewerOpenDiscussion,
  readViewerPreferences,
  readViewerPrivateState,
  readViewerRequest,
  readViewerRevealArtifact,
  readViewerPointerMode,
  readViewerSelection,
  readViewerUndoEdit,
  readViewerViewState,
  viewerAgentAsks,
  viewerAgentClosedMessage,
  viewerErrorResponse,
  viewerLoadMessage,
  viewerResultResponse,
} from "./pluginViewerMessages";

describe("extension viewer messages", () => {
  it("accepts only a bounded opaque artifact id for native reveal", () => {
    const request = { type: "peer-spec/reveal-artifact", id: "request1", artifactId: "r123456-12345678" };
    expect(readViewerRevealArtifact(request)).toEqual({ id: "request1", artifactId: "r123456-12345678" });
    for (const invalid of [
      { ...request, path: "C:\\render.png" },
      { ...request, method: "open" },
      { ...request, artifactId: "../render.png" },
      { ...request, artifactId: "" },
      { ...request, artifactId: "a".repeat(129) },
      { ...request, artifactId: null },
    ])
      expect(readViewerRevealArtifact(invalid)).toMatchObject({
        type: "peer-spec/response",
        id: "request1",
        error: expect.anything() as unknown,
      });
    expect(readViewerRevealArtifact({ ...request, id: "" })).toBeNull();
    expect(readViewerRevealArtifact({ ...request, id: "a".repeat(65) })).toBeNull();
  });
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
      capabilities: { reference: false, refine: false, ask: false, fullScreen: false, edit: false },
      pointerMode: null,
      viewState: null,
      preferences: null,
      fullScreen: false,
      asks: [],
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

it("forwards a background request's text and conversation, bounded only for transport", () => {
  const document = { path: "list.inventory.json", revision: "r1", source: '{"rooms": []}\n' };
  const ask = {
    type: "peer-spec/selection",
    id: "a1",
    action: "ask",
    path: document.path,
    revision: document.revision,
    selection: { start_utf16: 1, end_utf16: 8 },
    text: "  Move the item  ",
    conversation: "continue",
  };
  expect(readViewerSelection(ask, document)).toEqual({
    id: "a1",
    action: "ask",
    selection: { start_utf16: 1, end_utf16: 8, kind: "Text" },
    text: "  Move the item  ",
    conversation: "continue",
  });
  // Blank or overlong text is the core's to refuse; the frame only bounds what it forwards.
  expect(readViewerSelection({ ...ask, text: "   " }, document)).toMatchObject({ text: "   " });
  expect(readViewerSelection({ ...ask, text: "x".repeat(maxAskTextLength) }, document)).toMatchObject({
    action: "ask",
  });
  expect(readViewerSelection({ ...ask, text: "x".repeat(maxAskTextLength + 1) }, document)).toEqual(
    viewerErrorResponse("a1", "The request text is missing or too long to send."),
  );
  expect(readViewerSelection({ ...ask, text: 42 }, document)).toEqual(
    viewerErrorResponse("a1", "The request text is missing or too long to send."),
  );
  expect(readViewerSelection({ ...ask, conversation: "latest" }, document)).toMatchObject({
    error: { message: "Say whether the request continues the discussion or starts a new one." },
  });
  const context = { label: "Item · Stock shelf", instructions: '[sel=L17 view=list box={"pad":60}]' };
  expect(readViewerSelection({ ...ask, action: "refine", text: undefined, context }, document)).toEqual({
    id: "a1",
    action: "refine",
    selection: { start_utf16: 1, end_utf16: 8, kind: "Text" },
    context,
  });
  expect(
    readViewerSelection({ ...ask, action: "refine", context: { ...context, instructions: " " } }, document),
  ).toHaveProperty("error");
  expect(
    readViewerSelection({ ...ask, text: "Keep [sel=L17 view=list] in my words", context }, document),
  ).toMatchObject({
    text: "Keep [sel=L17 view=list] in my words",
    context,
  });
  for (const invalid of [
    [],
    { ...context, label: " " },
    { ...context, label: "x".repeat(161) },
    { ...context, instructions: "é".repeat(8193) },
  ]) {
    expect(readViewerSelection({ ...ask, context: invalid }, document)).toHaveProperty("error");
  }
  expect(readViewerSelection({ ...ask, revision: "r0" }, document)).toMatchObject({
    error: { message: "The document changed. Select the element again in the current model." },
  });
  // An empty range goes to the core, which takes it as the whole of an empty document.
  const empty = { path: "new.inventory.json", revision: "r0", source: "" };
  const whole = {
    ...ask,
    path: empty.path,
    revision: empty.revision,
    selection: { start_utf16: 0, end_utf16: 0 },
  };
  expect(readViewerSelection(whole, empty)).toMatchObject({
    action: "ask",
    selection: { start_utf16: 0, end_utf16: 0, kind: "Text" },
  });
  expect(readViewerSelection({ ...whole, selection: { start_utf16: 1, end_utf16: 0 } }, empty)).toEqual(
    viewerErrorResponse("a1", "Select a nonempty passage of the displayed document."),
  );
});

it("reads open-discussion, full-screen, undo-edit and decision messages", () => {
  const document = { path: "list.inventory.json", revision: "r1", source: "{}\n" };
  expect(readViewerOpenDiscussion({ type: "peer-spec/open-discussion", discussion: "c1" })).toEqual({
    discussion: "c1",
  });
  expect(readViewerOpenDiscussion({ type: "peer-spec/open-discussion", discussion: "" })).toBeNull();
  const fullScreen = { type: "peer-spec/full-screen", on: true, path: document.path };
  expect(readViewerFullScreen(fullScreen, document)).toEqual({ on: true });
  expect(readViewerFullScreen({ ...fullScreen, on: "yes" }, document)).toBeNull();
  // A request about another document (or none) is ignored, as selections are refused.
  expect(readViewerFullScreen({ ...fullScreen, path: "other.inventory.json" }, document)).toBeNull();
  expect(readViewerFullScreen({ type: "peer-spec/full-screen", on: true }, document)).toBeNull();
  const undo = { type: "peer-spec/undo-edit", id: "u1", path: document.path, change: 3 };
  expect(readViewerUndoEdit(undo, document)).toEqual({ id: "u1", change: 3 });
  expect(readViewerUndoEdit({ ...undo, path: "other.inventory.json" }, document)).toEqual(
    viewerErrorResponse("u1", "The document changed. Undo the change in its own document."),
  );
  expect(readViewerUndoEdit({ ...undo, change: 0 }, document)).toEqual(
    viewerErrorResponse("u1", "Name the change to undo."),
  );
  expect(
    readViewerDecision({ type: "peer-spec/decision", id: "d1", discussion: "c1", decision: "undo" }),
  ).toEqual({
    id: "d1",
    discussion: "c1",
    decision: "undo",
  });
  expect(
    readViewerDecision({ type: "peer-spec/decision", id: "d1", discussion: "c1", decision: "accept" }),
  ).toEqual(viewerErrorResponse("d1", "This decision is not supported."));
  expect(readViewerDecision({ type: "peer-spec/decision", discussion: "c1", decision: "keep" })).toBeNull();
});

it("tells the frame each discussion's turn, change and whether the core offers Undo", () => {
  const none = { keep: false, discard: false, undo: null };
  expect(
    viewerAgentAsks([
      { conversation_id: "c1", turn: "cooking", result: null, decisions: none },
      {
        conversation_id: "c2",
        turn: "done",
        result: { proposal_id: "p1", state: "applied", other_files: false },
        decisions: { ...none, undo: "undo_turn" },
      },
      {
        conversation_id: "c3",
        turn: "done",
        result: { proposal_id: "p2", state: "ready", other_files: true },
        decisions: { ...none, discard: true },
      },
    ]),
  ).toEqual([
    { discussion: "c1", state: "cooking", result: null, undo: false },
    { discussion: "c2", state: "done", result: { state: "applied", otherFiles: false }, undo: true },
    { discussion: "c3", state: "done", result: { state: "ready", otherFiles: true }, undo: false },
  ]);
  expect(viewerAgentClosedMessage("c4")).toEqual({
    type: "peer-spec/agent",
    discussion: "c4",
    state: "closed",
    result: null,
    undo: false,
  });
});

describe("viewer links", () => {
  function select(source: string, literal = source) {
    const start = source.indexOf(literal);
    const document = { path: "board.cards.json", revision: "r1", source };
    return readViewerSelection(
      {
        type: "peer-spec/selection",
        action: "openLink",
        id: "link",
        path: document.path,
        revision: document.revision,
        selection: { start_utf16: start, end_utf16: start + literal.length },
        url: "https://unrelated.invalid/",
      },
      document,
    );
  }

  it("reviews the canonical destination from the selected HTTPS literal only", () => {
    const literal = "HTTPS://Example.org:443/Članak?chapter=1#review";
    const expected = {
      id: "link",
      action: "openLink",
      url: "https://example.org/%C4%8Clanak?chapter=1#review",
    };
    expect(select(JSON.stringify({ url: literal }), literal)).toEqual(expected);
    expect(select("[Source](" + literal + ")", literal)).toEqual(expected);
    expect(select("See " + literal + " here", literal)).toEqual(expected);
    expect(select("https://example.org")).toMatchObject({ url: "https://example.org/" });
  });

  it("rejects partial ranges, malformed authorities and characters erased by URL parsing", () => {
    const literal = "https://example.org";
    for (const source of [
      literal + ".invalid/",
      literal + "@other.org",
      literal + "/file",
      literal + ":8443",
      literal + "?private=true",
      literal + "#here",
      "x" + literal,
    ]) {
      expect(select(source, literal)).toHaveProperty("error");
    }
    for (const bad of [
      "http://example.org",
      "https:///example.org/",
      "https://@example.org/",
      "https://user:pass@example.org/",
      "https://%65xample.org",
      "https://example.org:/",
      "https://127.1/",
      "https://0x7f000001/",
      "https://example.org:65536",
      "https://example.org\\wrong",
      "https://example.org/\u0000",
      "https://example.org/\u202e",
      "https://example.org/a/%2E./b",
      "https://example.org/a/../b",
      "https://[bad",
    ])
      expect(select(bad)).toHaveProperty("error");
  });

  it("applies the host byte limit before and after URL encoding", () => {
    const root = "https://example.org/";
    const remaining = rendererProtocol.limits.maximumExternalUrlBytes - root.length;
    const full = root + "a".repeat(remaining);
    expect(select(full)).toMatchObject({ url: full });
    expect(select(full + "a")).toHaveProperty("error");
    expect(select(root + "ć".repeat(Math.floor(remaining / 2)))).toHaveProperty("error");
    expect(select(root + "ć".repeat(Math.floor(remaining / 2) + 1))).toHaveProperty("error");
  });
});

it("requires a valid source context for reviewed agent questions and never passes one to peers", () => {
  const document = { path: "board.cards.json", revision: "r2", source: "The source." };
  const request = {
    type: "peer-spec/selection",
    action: "compose",
    id: "draft",
    path: document.path,
    revision: document.revision,
    selection: { start_utf16: 0, end_utf16: document.source.length },
  };
  const draft = { recipient: "agent", message: "Explain the passage.", images: [] };
  const context = { label: "Page 2", instructions: "Use the marked passage." };
  expect(readViewerSelection({ ...request, draft, context }, document)).toMatchObject({
    action: "compose",
    draft,
    context,
  });
  for (const invalid of [
    undefined,
    null,
    {},
    { ...context, label: " " },
    { ...context, instructions: " " },
    { ...context, instructions: "ć".repeat(8193) },
  ]) {
    expect(readViewerSelection({ ...request, draft, context: invalid }, document)).toHaveProperty("error");
  }
  const peers = { ...draft, recipient: "peers" };
  expect(readViewerSelection({ ...request, draft: peers, context }, document)).toHaveProperty("error");
  const result = readViewerSelection({ ...request, draft: peers }, document);
  expect(result).toMatchObject({ action: "compose", draft: peers });
  expect(result).not.toHaveProperty("context");
});

describe("private viewer state", () => {
  const request = {
    type: "peer-spec/private-state",
    id: "save",
    scope: "document",
    action: "save",
    expected: "v1",
  };
  const save = (value: unknown) => readViewerPrivateState({ ...request, value });

  it("keeps JSON fields, null and repeated values without treating shared references as cycles", () => {
    const answer = { note: "Kota 🧭", score: 0, seen: false, image: null };
    const value = { first: answer, history: [answer, answer] };
    expect(save(value)).toEqual({
      action: "save",
      id: "save",
      scope: "document",
      expected: "v1",
      value: JSON.stringify(value),
    });
    expect(save(null)).toMatchObject({ action: "save", value: null });
    expect(
      readViewerPrivateState({ type: request.type, id: "read", scope: request.scope, action: "read" }),
    ).toEqual({ id: "read", scope: request.scope, action: "read" });
  });

  it("refuses values a JSON encoder would omit, coerce or silently replace", () => {
    const sparse = new Array<unknown>(2);
    sparse[1] = "second";
    const extra = Object.assign(["one"], { second: "answer" });
    for (const answer of [
      new Blob(["solution"]),
      new Map([["solution", 1]]),
      new Set([1]),
      new Uint8Array(4),
      new ArrayBuffer(2),
      new Date(0),
      undefined,
      1n,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      "\ud800",
      sparse,
      extra,
      { "\udc01": true },
      [undefined],
    ]) {
      expect(save({ attempts: [{ answer }] })).toHaveProperty("error");
    }
    expect(save(new Map())).toHaveProperty("error");
    expect(save([])).toHaveProperty("error");
    expect(save(false)).toHaveProperty("error");
  });

  it("rejects circular, deeply nested and repeatedly expanded data before encoding", () => {
    const cycle: Record<string, unknown> = {};
    cycle.self = cycle;
    expect(save(cycle)).toHaveProperty("error");
    let nested: object = {};
    for (let n = 0; n < 126; n++) nested = { child: nested };
    expect(save(nested)).toMatchObject({ action: "save" });
    expect(save({ child: nested })).toHaveProperty("error");
    let tree: object = { note: "a".repeat(128 * 1024) };
    for (let n = 0; n < 20; n++) tree = { left: tree, right: tree };
    expect(save(tree)).toHaveProperty("error");
  });

  it("counts the encoded JSON bytes, including quotes and Unicode, at the 8 MiB limit", () => {
    const bytes = 8 * 1024 * 1024 - JSON.stringify({ answer: "" }).length;
    const full = "ć".repeat(Math.floor(bytes / 2)) + "x".repeat(bytes % 2);
    expect(save({ answer: full })).toMatchObject({ action: "save" });
    expect(save({ answer: full + "a" })).toHaveProperty("error");
  });
});

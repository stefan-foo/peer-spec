/**
 * Several content frames post to the one app window (the document and each message of an open
 * discussion card). A channel judges only its own frame's envelopes, leaves its siblings' alone (also
 * one closed or removed with envelopes still in flight) and still rejects an envelope from any other
 * live window.
 */
import { describe, expect, it, vi } from "vitest";

import rendererProtocol from "../../../../renderer/protocol.json";
import type { FrameMessage } from "../../generated/bindings";
import { ContentFrameChannel, type FrameDiagnostic } from "./contentFrame";

const envelope = { [rendererProtocol.frame.versionKey]: rendererProtocol.protocolVersion, kind: "ready" };

function channel(frame: Window) {
  const diagnostics: FrameDiagnostic[] = [];
  const check = vi.fn(() => Promise.resolve("Ready" as const));
  const created = new ContentFrameChannel(() => frame, check, {
    ready: () => undefined,
    rendererMessage: () => undefined,
    diagnostic: (diagnostic) => diagnostics.push(diagnostic),
  });
  return { channel: created, check, diagnostics };
}

function message(source: Window | null, data: unknown): MessageEvent {
  return { source, data } as MessageEvent;
}

function delayedReader() {
  const post = vi.fn();
  const frame = { postMessage: post } as unknown as Window;
  let current = frame;
  let finish!: (value: FrameMessage | Promise<never>) => void;
  const verdict = new Promise<FrameMessage>((resolve) => {
    finish = resolve;
  });
  const events = { ready: vi.fn(), rendererMessage: vi.fn(), diagnostic: vi.fn() };
  const reader = new ContentFrameChannel(
    () => current,
    () => verdict,
    events,
  );
  return {
    reader,
    frame,
    events,
    post,
    finish,
    replace: () => {
      current = {} as Window;
    },
  };
}

describe("ContentFrameChannel", () => {
  it.each(["new render", "replaced frame", "closed channel"])(
    "drops a checked navigation event after a %s",
    async (change) => {
      const { reader, frame, events, finish, replace } = delayedReader();
      const generation = reader.beginGeneration();
      const name = "openDocumentLink";
      const payload = { generation, path: "design.md", fragment: null };
      const pending = reader.receive(message(frame, { ...envelope, kind: "message", name, payload }));
      if (change === "new render") reader.beginGeneration();
      else if (change === "replaced frame") replace();
      else reader.dispose();
      finish({ RendererMessage: { name } });
      await pending;
      expect(events.rendererMessage).not.toHaveBeenCalled();
      expect(events.diagnostic).not.toHaveBeenCalled();
      reader.dispose();
    },
  );

  it.each(["rejection", "failed check"])("keeps an old render's %s off the new document", async (kind) => {
    const { reader, frame, events, post, finish } = delayedReader();
    const name = "documentHeight";
    const payload = { generation: reader.beginGeneration() };
    const pending = reader.receive(message(frame, { ...envelope, kind: "message", name, payload }));
    reader.beginGeneration();
    finish(
      kind === "rejection"
        ? { Rejected: { name, reason: "missing height" } }
        : Promise.reject(Error("offline")),
    );
    await pending;
    expect(events.diagnostic).not.toHaveBeenCalled();
    expect(post).not.toHaveBeenCalled();
    reader.dispose();
  });

  it("settles a pending call to the same frame after the render changes", async () => {
    const { reader, frame, events, finish } = delayedReader();
    reader.beginGeneration();
    const call = reader.call("render", {});
    const pending = reader.receive(
      message(frame, { ...envelope, kind: "result", id: 1, ok: true, value: 42 }),
    );
    reader.beginGeneration();
    finish({ CallResult: { id: 1, ok: true } });
    await pending;
    await expect(call).resolves.toBe(42);
    expect(events.diagnostic).not.toHaveBeenCalled();
    reader.dispose();
  });

  it("rejects a pending call whose frame was replaced while checking its reply", async () => {
    const { reader, frame, events, finish, replace } = delayedReader();
    const call = reader.call("render", {});
    const pending = reader.receive(
      message(frame, { ...envelope, kind: "result", id: 1, ok: true, value: 42 }),
    );
    replace();
    finish({ CallResult: { id: 1, ok: true } });
    const rejected = expect(call).rejects.toThrow("The document view was replaced.");
    await pending;
    await rejected;
    expect(events.diagnostic).not.toHaveBeenCalled();
    reader.dispose();
    await expect(reader.call("render", {})).rejects.toThrow("The document view closed.");
  });

  it("leaves another content frame's envelope to that frame's channel", async () => {
    const documentFrame = {} as Window;
    const messageFrame = {} as Window;
    const reader = channel(documentFrame);
    const card = channel(messageFrame);

    await reader.channel.receive(message(messageFrame, envelope));
    await card.channel.receive(message(documentFrame, envelope));

    expect(reader.diagnostics).toEqual([]);
    expect(card.diagnostics).toEqual([]);
    expect(reader.check).not.toHaveBeenCalled();
    reader.channel.dispose();
    card.channel.dispose();
  });

  it("rejects an envelope from a window that was never a content frame", async () => {
    const documentFrame = {} as Window;
    const closedFrame = {} as Window;
    const reader = channel(documentFrame);
    channel(closedFrame).channel.dispose();

    await reader.channel.receive(message({} as Window, envelope));
    await reader.channel.receive(message(closedFrame, envelope));
    await reader.channel.receive(message(null, envelope));
    await reader.channel.receive(message({} as Window, { unrelated: true }));

    expect(reader.diagnostics.map((diagnostic) => diagnostic.kind)).toEqual(["rejected"]);
    expect(reader.check).not.toHaveBeenCalled();
    reader.channel.dispose();
  });

  it("ignores an envelope whose sender is gone", async () => {
    const reader = channel({} as Window);

    await reader.channel.receive(message(null, envelope));

    expect(reader.diagnostics).toEqual([]);
    expect(reader.check).not.toHaveBeenCalled();
    reader.channel.dispose();
  });
});

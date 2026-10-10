/**
 * Several content frames post to the one app window (the document and each message of an open
 * discussion card). A channel judges only its own frame's envelopes, leaves its siblings' alone (also
 * one closed or removed with envelopes still in flight) and still rejects an envelope from any other
 * live window.
 */
import { describe, expect, it, vi } from "vitest";

import rendererProtocol from "../../../../renderer/protocol.json";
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

describe("ContentFrameChannel", () => {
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

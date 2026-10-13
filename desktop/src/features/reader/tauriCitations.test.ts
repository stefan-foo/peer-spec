import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

import shim from "../../../../renderer/hosts/tauri.js?raw";
import protocol from "../../../../renderer/protocol.json";

/** Link fixture with the exact inert reference attributes the core renders. */
class Link {
  title = "";
  constructor(private attributes: Record<string, string>) {}
  closest() {
    return this;
  }
  getAttribute(name: string) {
    return this.attributes[name] ?? null;
  }
  hasAttribute(name: string) {
    return name in this.attributes;
  }
}

describe("Tauri citation clicks", () => {
  it("reports a file locator only on a click after rendering and leaves unknown links inert", async () => {
    const documentListeners = new Map<string, (event: Record<string, unknown>) => void>();
    const windowListeners = new Map<string, (event: Record<string, unknown>) => void>();
    const postMessage = vi.fn<(message: { name?: string }, origin: string) => void>();
    const parent = { postMessage };
    const window = {
      parent,
      location: { ancestorOrigins: ["http://app.localhost"] },
      innerHeight: 800,
      scrollY: 0,
      peerSpecProtocol: protocol,
      peerSpecTauriOrigins: { asset: "asset:" },
      peerSpecRender: () => ({ superseded: false }),
      addEventListener: (name: string, listener: (event: Record<string, unknown>) => void) =>
        windowListeners.set(name, listener),
    };
    runInNewContext(shim, {
      window,
      document: {
        documentElement: { clientHeight: 800 },
        querySelectorAll: () => [],
        getElementById: () => ({ getBoundingClientRect: () => ({ bottom: 600 }) }),
        addEventListener: (name: string, listener: (event: Record<string, unknown>) => void) =>
          documentListeners.set(name, listener),
      },
      Element: Link,
      console,
    });
    const link = new Link({
      href: "peerspec-document:///citation/src%2Fa.rs#L42",
      "data-ps-citation": "src/a.rs",
      "data-ps-citation-line": "42",
    });
    const preventDefault = vi.fn();
    documentListeners.get("click")?.({ target: link, preventDefault });
    expect(postMessage).not.toHaveBeenCalled();
    const args = Object.fromEntries(
      protocol.hostMessages.render.arguments.map(({ name }) => [name, name === "generationID" ? "7" : ""]),
    );
    windowListeners.get("message")?.({
      source: parent,
      data: { peerSpecProtocol: 1, kind: "call", id: 1, name: "render", arguments: args },
    });
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    expect(postMessage.mock.calls.some(([message]) => message.name === "openFileCitation")).toBe(false);
    postMessage.mockClear();
    documentListeners.get("mouseover")?.({ target: link });
    expect(link.title).toBe("");
    documentListeners.get("click")?.({ target: link, preventDefault });
    expect(postMessage).toHaveBeenCalledWith(
      {
        peerSpecProtocol: 1,
        kind: "message",
        name: "openFileCitation",
        payload: { generation: "7", path: "src/a.rs", line: 42 },
      },
      "http://app.localhost",
    );
    postMessage.mockClear();
    const unknown = new Link({ href: "file:///outside/private.md" });
    documentListeners.get("click")?.({ target: unknown, preventDefault });
    documentListeners.get("auxclick")?.({ target: link, preventDefault });
    expect(postMessage).not.toHaveBeenCalled();
    expect(preventDefault).toHaveBeenCalledTimes(4);
  });
});

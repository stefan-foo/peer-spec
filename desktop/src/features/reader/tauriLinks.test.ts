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
  getBoundingClientRect() {
    return { left: 50, bottom: 300 };
  }
}

type Listener = (event: Record<string, unknown>) => void;

/** The Tauri shim with a rendered document, and the messages it posts to the application window. */
async function renderedShim(revealAnchor: (anchor: string) => boolean = () => false) {
  const documentListeners = new Map<string, Listener>();
  const windowListeners = new Map<string, Listener>();
  const postMessage = vi.fn<(message: { name?: string; payload?: unknown }, origin: string) => void>();
  const parent = { postMessage };
  const window = {
    parent,
    location: { ancestorOrigins: ["http://app.localhost"] },
    innerWidth: 1000,
    innerHeight: 2000,
    scrollY: 0,
    peerSpecProtocol: protocol,
    peerSpecTauriOrigins: { asset: "asset:" },
    peerSpecRender: () => ({ superseded: false }),
    peerSpecRevealAnchor: revealAnchor,
    addEventListener: (name: string, listener: Listener) => windowListeners.set(name, listener),
  };
  runInNewContext(shim, {
    window,
    document: {
      documentElement: { clientHeight: 800 },
      querySelectorAll: () => [],
      getElementById: () => ({ getBoundingClientRect: () => ({ bottom: 600 }) }),
      addEventListener: (name: string, listener: Listener) => documentListeners.set(name, listener),
    },
    Element: Link,
    console,
  });
  const args = Object.fromEntries(
    protocol.hostMessages.render.arguments.map(({ name }) => [name, name === "generationID" ? "7" : ""]),
  );
  windowListeners.get("message")?.({
    source: parent,
    data: { peerSpecProtocol: 1, kind: "call", id: 1, name: "render", arguments: args },
  });
  for (let turn = 0; turn < 3; turn++) await Promise.resolve();
  postMessage.mockClear();
  return { documentListeners, postMessage, window };
}

const posted = (postMessage: { mock: { calls: unknown[][] } }) =>
  postMessage.mock.calls.map(([message]) => message as { name?: string; payload?: unknown });

describe("Tauri link handling", () => {
  it("opens a web or mail link through the host and names the address on hover", async () => {
    const { documentListeners, postMessage } = await renderedShim();
    const link = new Link({
      href: "peerspec-external:///https%3A%2F%2Fexample.com%2Fa",
      "data-ps-external": "https://example.com/a",
    });
    const preventDefault = vi.fn();
    documentListeners.get("click")?.({ target: link, preventDefault });
    expect(preventDefault).toHaveBeenCalledOnce();
    expect(postMessage).toHaveBeenCalledWith(
      {
        peerSpecProtocol: 1,
        kind: "message",
        name: "openExternalLink",
        payload: { generation: "7", url: "https://example.com/a" },
      },
      "http://app.localhost",
    );
    documentListeners.get("mouseover")?.({ target: link });
    expect(link.title).toBe("https://example.com/a");
  });

  it("scrolls the host to a heading link instead of following it", async () => {
    const revealAnchor = vi.fn(() => true);
    const { documentListeners, postMessage } = await renderedShim(revealAnchor);
    const preventDefault = vi.fn();
    const heading = new Link({ href: "#md-caf%C3%A9" });
    documentListeners.get("click")?.({ target: heading, preventDefault });
    expect(revealAnchor).toHaveBeenCalledWith("md-café");
    expect(preventDefault).toHaveBeenCalledOnce();
    expect(postMessage).not.toHaveBeenCalled();

    // An anchor the document does not hold keeps the browser's own behaviour.
    revealAnchor.mockReturnValue(false);
    documentListeners.get("click")?.({ target: new Link({ href: "#fn-1" }), preventDefault });
    expect(preventDefault).toHaveBeenCalledOnce();
  });

  it("asks the host for the menu of a document, file or web link at the pointer or at the link", async () => {
    const { documentListeners, postMessage } = await renderedShim();
    const preventDefault = vi.fn();
    const document = new Link({
      href: "peerspec-document:///design.md#md-goals",
      "data-ps-doc": "design.md",
      "data-ps-doc-fragment": "md-goals",
    });
    // A right click places the menu at the pointer.
    documentListeners.get("contextmenu")?.({
      target: document,
      preventDefault,
      pointerType: "mouse",
      clientX: 250,
      clientY: 1000,
    });
    // The keyboard (no pointer) places it at the link's lower left corner.
    const file = new Link({
      href: "peerspec-document:///citation/..%2Fsrc%2FA.java#L1",
      "data-ps-citation": "../src/A.java",
      "data-ps-citation-line": "1",
    });
    documentListeners.get("contextmenu")?.({
      target: file,
      preventDefault,
      pointerType: "",
      clientX: 0,
      clientY: 0,
    });
    expect(preventDefault).toHaveBeenCalledTimes(2);
    expect(posted(postMessage).map((message) => message.payload)).toEqual([
      {
        generation: "7",
        kind: "document",
        target: "design.md",
        fragment: "md-goals",
        line: null,
        x: 0.25,
        y: 0.5,
      },
      {
        generation: "7",
        kind: "citation",
        target: "../src/A.java",
        fragment: null,
        line: 1,
        x: 0.05,
        y: 0.15,
      },
    ]);
    expect(posted(postMessage).every((message) => message.name === "linkMenu")).toBe(true);
  });

  it("leaves the menu of a link that opens nothing to the browser", async () => {
    const { documentListeners, postMessage } = await renderedShim();
    const preventDefault = vi.fn();
    documentListeners.get("contextmenu")?.({
      target: new Link({ href: "file:///outside/private.md" }),
      preventDefault,
      pointerType: "mouse",
      clientX: 1,
      clientY: 1,
    });
    expect(preventDefault).not.toHaveBeenCalled();
    expect(postMessage).not.toHaveBeenCalled();
  });
});

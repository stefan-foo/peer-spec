import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

import shim from "../../../../renderer/hosts/tauri.js?raw";
import protocol from "../../../../renderer/protocol.json";

function keyboardFrame(documentHeight = 800) {
  const listeners = new Map<string, (event: Record<string, unknown>) => void>();
  const postMessage = vi.fn<(message: unknown, origin: string) => void>();
  const parent = { postMessage };
  const window = {
    parent,
    location: { ancestorOrigins: ["http://app.localhost"] },
    innerHeight: 800,
    scrollX: 0,
    scrollY: 0,
    getSelection: () => null,
    peerSpecProtocol: protocol,
    peerSpecTauriOrigins: { asset: "asset:" },
    peerSpecRender: () => undefined,
    addEventListener: (name: string, listener: (event: Record<string, unknown>) => void) =>
      listeners.set(name, listener),
  };
  runInNewContext(shim, {
    window,
    document: {
      documentElement: { clientHeight: 800 },
      getElementById: () => ({ getBoundingClientRect: () => ({ bottom: documentHeight }) }),
      addEventListener: () => undefined,
    },
    Element: Object,
    console,
  });
  function render() {
    const args = Object.fromEntries(
      protocol.hostMessages.render.arguments.map(({ name }) => [name, name === "generationID" ? "7" : ""]),
    );
    listeners.get("message")?.({
      source: parent,
      data: { peerSpecProtocol: 1, kind: "call", id: 1, name: "render", arguments: args },
    });
  }
  return { listeners, postMessage, render };
}

describe("Tauri frame region keys", () => {
  it.each(["F6", "Escape"])(
    "forwards %s with the rendering generation, leaving modified and handled keys alone",
    (pressed) => {
      const { listeners, postMessage, render } = keyboardFrame();
      const preventDefault = vi.fn();
      const key = {
        key: pressed,
        shiftKey: false,
        ctrlKey: false,
        altKey: false,
        metaKey: false,
        defaultPrevented: false,
        isComposing: false,
        preventDefault,
      };
      listeners.get("keydown")?.(key);
      expect(postMessage).not.toHaveBeenCalled();
      render();
      listeners.get("keydown")?.(key);
      listeners.get("keydown")?.({ ...key, shiftKey: true });
      const expected =
        pressed === "F6"
          ? [
              {
                peerSpecProtocol: 1,
                kind: "message",
                name: "cycleFocus",
                payload: { generation: "7", backward: false },
              },
              {
                peerSpecProtocol: 1,
                kind: "message",
                name: "cycleFocus",
                payload: { generation: "7", backward: true },
              },
            ]
          : [{ peerSpecProtocol: 1, kind: "message", name: "escape", payload: { generation: "7" } }];
      expect(postMessage.mock.calls.map(([message]) => message)).toEqual(expected);
      expect(preventDefault).toHaveBeenCalledTimes(expected.length);
      listeners.get("keydown")?.({ ...key, altKey: true });
      listeners.get("keydown")?.({ ...key, defaultPrevented: true });
      listeners.get("keydown")?.({ ...key, ctrlKey: true });
      expect(preventDefault).toHaveBeenCalledTimes(expected.length);
    },
  );
});

describe("host-owned keyboard scrolling", () => {
  it("reaches the end of a document taller than one million pixels", () => {
    const height = 1_226_327;
    const { listeners, postMessage, render } = keyboardFrame(height);
    render();
    const press = (key: string) => listeners.get("keydown")?.({ key, preventDefault: vi.fn() });
    press("End");
    press("PageUp");
    const report = (sequence: number, scrollTo: number) => ({
      peerSpecProtocol: 1,
      kind: "message",
      name: "documentHeight",
      payload: { generation: "7", sequence, height, scrollTo, smooth: true },
    });
    expect(postMessage.mock.calls.map(([message]) => message)).toEqual([
      report(1, height),
      report(2, height - 800 - 700),
    ]);
  });
});

describe("Tauri frame shortcuts", () => {
  it("forwards Ctrl and Cmd shortcuts to the shell and keeps copy and select all in the frame", () => {
    const { listeners, postMessage, render } = keyboardFrame();
    render();
    const preventDefault = vi.fn();
    const press = (key: string, code: string, modifiers: Record<string, boolean>) => {
      listeners.get("keydown")?.({
        key,
        code,
        shiftKey: false,
        ctrlKey: false,
        altKey: false,
        metaKey: false,
        defaultPrevented: false,
        isComposing: false,
        getModifierState: () => false,
        preventDefault,
        ...modifiers,
      });
    };
    press("Tab", "Tab", { ctrlKey: true });
    press("Tab", "Tab", { ctrlKey: true, shiftKey: true });
    press("f", "KeyF", { metaKey: true });
    press("c", "KeyC", { ctrlKey: true });
    press("a", "KeyA", { metaKey: true });
    press("ArrowDown", "ArrowDown", { ctrlKey: true });
    press("Tab", "Tab", {});
    const shortcut = (key: string, code: string, modifiers: Record<string, boolean>) => ({
      peerSpecProtocol: 1,
      kind: "message",
      name: "shortcut",
      payload: {
        generation: "7",
        key,
        code,
        shift: false,
        alt: false,
        control: false,
        meta: false,
        ...modifiers,
      },
    });
    expect(postMessage.mock.calls.map(([message]) => message)).toEqual([
      shortcut("Tab", "Tab", { control: true }),
      shortcut("Tab", "Tab", { control: true, shift: true }),
      shortcut("f", "KeyF", { meta: true }),
    ]);
    expect(preventDefault).toHaveBeenCalledTimes(3);
  });
});

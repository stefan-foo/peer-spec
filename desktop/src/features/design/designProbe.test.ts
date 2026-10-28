import { Window } from "happy-dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import source from "../../../../renderer/design/probe.js?raw";
import protocol from "../../../../renderer/design/protocol.json";

const windows: Window[] = [];
afterEach(async () => {
  await Promise.all(windows.map((frame) => frame.happyDOM.close()));
  windows.length = 0;
});

function design() {
  const frame = new Window({ url: "https://design.test/view/screen.html" });
  windows.push(frame);
  const host = new Window({ url: "https://app.test" });
  windows.push(host);
  const postMessage = vi.spyOn(host, "postMessage").mockImplementation(() => undefined);
  Object.defineProperty(frame, "parent", { value: host });
  Object.defineProperty(frame.location, "ancestorOrigins", { value: ["https://app.test"] });
  frame.document.body.innerHTML =
    '<main data-ps-at="1"><div id="outer" data-ps-at="2"><div id="inner" data-ps-at="3"><button id="pay" data-ps-at="4">Pay</button></div></div></main>';
  frame.eval(`(${source})(${JSON.stringify(protocol)})`);
  const command = (name: string, payload: object) => {
    const event = new frame.MessageEvent("message", {
      source: host,
      data: { peerSpecProtocol: 1, kind: "message", name, payload },
    });
    // Browser-delivered host messages are trusted; happy-dom has no cross-window delivery.
    Object.defineProperty(event, "isTrusted", { value: true });
    frame.dispatchEvent(event);
  };
  command("setTool", { tool: "select" });
  const button = frame.document.querySelector("#pay");
  if (button === null) throw new Error("Missing design button");
  const click = (altKey = false) => {
    button.dispatchEvent(
      new frame.MouseEvent("click", { bubbles: true, composed: true, cancelable: true, altKey }),
    );
  };
  const picked = () =>
    postMessage.mock.calls
      .map(([message]) => message as { name: string; payload: { offset: number } })
      .filter((message) => message.name === "pick")
      .map((message) => message.payload.offset);
  return { frame, button, command, click, picked };
}

describe("design container selection", () => {
  it("climbs source parents with repeated Alt-click even when clicking a nested button", () => {
    const { click, picked } = design();
    click();
    click(true);
    click(true);
    click(true);
    click(true);
    expect(picked()).toEqual([4, 3, 2, 1, 1]);
  });

  it("selects the immediate parent and child through the host controls", () => {
    const { command, picked } = design();
    command("selectRelative", { offset: 4, direction: "parent" });
    command("selectRelative", { offset: 3, direction: "child" });
    expect(picked()).toEqual([3, 4]);
  });

  it("lets the design’s own button handlers run when Interact turns Select off", () => {
    const { button, command, click, picked } = design();
    const handled = vi.fn();
    button.addEventListener("click", handled);
    click();
    expect(handled).not.toHaveBeenCalled();
    command("setTool", { tool: "none" });
    click();
    expect(handled).toHaveBeenCalledOnce();
    expect(picked()).toEqual([4]);
  });
});

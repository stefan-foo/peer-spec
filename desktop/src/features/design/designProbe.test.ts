import { Window } from "happy-dom";
import { afterEach, describe, expect, it, vi } from "vitest";

import source from "../../../../renderer/design/probe.js?raw";
import protocol from "../../../../renderer/design/protocol.json";

const windows: Window[] = [];
afterEach(async () => {
  await Promise.all(windows.map((frame) => frame.happyDOM.close()));
  windows.length = 0;
});

const nestedButton =
  '<main data-ps-at="1"><div id="outer" data-ps-at="2"><div id="inner" data-ps-at="3"><button id="pay" data-ps-at="4">Pay</button></div></div></main>';

interface Message {
  name: string;
  payload: { offset: number; component: Record<string, unknown> | null };
}

/**
 * A design frame running the probe over `body`, with Select on. An element's box is the size its
 * `data-size` names (`1000x700`; none without it), in a 1000 × 800 viewport.
 */
function design(body = nestedButton, url = "https://design.test/view/screen.html") {
  const frame = new Window({ url });
  windows.push(frame);
  const host = new Window({ url: "https://app.test" });
  windows.push(host);
  const postMessage = vi.spyOn(host, "postMessage").mockImplementation(() => undefined);
  Object.defineProperty(frame, "parent", { value: host });
  Object.defineProperty(frame.location, "ancestorOrigins", { value: ["https://app.test"] });
  // The probe measures with the prototype's method as it was when it started.
  frame.Element.prototype.getBoundingClientRect = function (this: Element) {
    const [width = 0, height = 0] = (this.getAttribute("data-size") ?? "0x0").split("x").map(Number);
    return new frame.DOMRect(0, 0, width, height);
  };
  Object.defineProperty(frame.document.documentElement, "clientWidth", { value: 1000 });
  Object.defineProperty(frame.document.documentElement, "clientHeight", { value: 800 });
  frame.document.body.innerHTML = body;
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
  const element = (selector: string) => {
    const found = frame.document.querySelector(selector);
    if (found === null) throw new Error(`Missing design element ${selector}`);
    return found;
  };
  const click = (selector: string, altKey = false) => {
    element(selector).dispatchEvent(
      new frame.MouseEvent("click", { bubbles: true, composed: true, cancelable: true, altKey }),
    );
  };
  const picks = () =>
    postMessage.mock.calls.map(([message]) => message as Message).filter((message) => message.name === "pick");
  const picked = () => picks().map((message) => message.payload.offset);
  const component = () => picks().at(-1)?.payload.component ?? null;
  const clickLink = (selector: string, trusted: boolean) => {
    const event = new frame.MouseEvent("click", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "isTrusted", { value: trusted });
    element(selector).dispatchEvent(event);
    return event.defaultPrevented;
  };
  const links = () => postMessage.mock.calls.map(([message]) => message as Message).filter(({ name }) => name === "link");
  return { element, command, click, picked, component, clickLink, links };
}

it("only relays genuine link clicks and distinguishes the design scheme from other opaque URLs", () => {
  const { command, clickLink, links } = design(
    '<a id="local" href="other.htm#state">Other</a><a id="foreign" href="file:///view/other.htm">Local file</a>',
    "peerspec-design://localhost/view/screen.html",
  );
  command("setTool", { tool: "none" });
  expect(clickLink("#local", false)).toBe(true);
  expect(links()).toEqual([]);
  expect(clickLink("#local", true)).toBe(true);
  expect(clickLink("#foreign", true)).toBe(true);
  expect(links().map(({ payload }) => payload)).toEqual([
    { kind: "design", url: "/view/other.htm#state" },
    { kind: "other", url: "file:///view/other.htm" },
  ]);
});

it("does not follow a shortened version of an overlong link", () => {
  const { command, clickLink, links } = design(
    '<a id="long" href="other.html#' + "a".repeat(protocol.limits.maximumUrlBytes) + '">Other</a>',
  );
  command("setTool", { tool: "none" });
  expect(clickLink("#long", true)).toBe(true);
  expect(links()).toEqual([]);
});

describe("design container selection", () => {
  it("picks the nearest component with Alt-click, then climbs source parents when repeated", () => {
    const { click, picked } = design();
    click("#pay");
    click("#pay", true);
    click("#pay", true);
    click("#pay", true);
    click("#pay", true);
    // Nested plain containers have no unit: the component is the largest one passed, #outer.
    expect(picked()).toEqual([4, 2, 1, 1, 1]);
  });

  it("selects the immediate parent and child through the host controls", () => {
    const { command, picked } = design();
    command("selectRelative", { offset: 4, direction: "parent" });
    command("selectRelative", { offset: 3, direction: "child" });
    expect(picked()).toEqual([3, 4]);
  });

  it("lets the design’s own button handlers run when Interact turns Select off", () => {
    const { element, command, click, picked } = design();
    const handled = vi.fn();
    element("#pay").addEventListener("click", handled);
    click("#pay");
    expect(handled).not.toHaveBeenCalled();
    command("setTool", { tool: "none" });
    click("#pay");
    expect(handled).toHaveBeenCalledOnce();
    expect(picked()).toEqual([4]);
  });
});

describe("nearest component of a pick", () => {
  it("is a table cell's table, with the cell's row, column and headers", () => {
    const { click, component } = design(
      '<main data-ps-at="1"><table data-ps-at="2"><caption data-ps-at="3">Plans</caption>' +
        '<thead data-ps-at="4"><tr data-ps-at="5"><th data-ps-at="6">Plan</th><th data-ps-at="7">Price</th></tr></thead>' +
        '<tbody data-ps-at="8"><tr data-ps-at="9"><th data-ps-at="10">Pro</th><td id="cell" data-ps-at="11">€12</td></tr></tbody>' +
        "</table></main>",
    );
    click("#cell");
    expect(component()).toMatchObject({
      offset: 2,
      reason: "own",
      tag: "table",
      role: "table",
      name: "Plans",
      children: 2,
      item: null,
      cell: { row: 2, column: 2, rowHeader: "Pro", columnHeader: "Price" },
    });
  });

  it("is a list item's list, with the item's position", () => {
    const { click, component } = design(
      '<main data-ps-at="1"><ul data-ps-at="2" aria-label="Plans"><li data-ps-at="3">Free</li>' +
        '<li id="pro" data-ps-at="4">Pro</li><li data-ps-at="5">Team</li></ul></main>',
    );
    click("#pro");
    expect(component()).toMatchObject({ offset: 2, tag: "ul", name: "Plans", children: 3, item: 2, cell: null });
  });

  it("is the row a button repeats in", () => {
    const { click, component } = design(
      '<main data-ps-at="1"><div class="actions" data-ps-at="2"><button class="btn" data-ps-at="3">Save</button>' +
        '<button id="cancel" class="btn" data-ps-at="4">Cancel</button></div></main>',
    );
    click("#cancel");
    expect(component()).toMatchObject({ offset: 2, tag: "div", children: 2, item: 2 });
  });

  it("stops below an ancestor covering most of the viewport", () => {
    const html =
      '<main data-ps-at="1"><section data-ps-at="2" data-size="1000x700"><div class="intro" data-ps-at="3" data-size="600x200">' +
      '<p data-ps-at="4">Hello</p><button id="go" data-ps-at="5">Go</button></div></section></main>';
    const huge = design(html);
    huge.click("#go");
    expect(huge.component()).toMatchObject({ offset: 3, tag: "div", item: 2 });
    // The same section is the component when it covers less.
    const small = design(html.replace('data-size="1000x700"', 'data-size="1000x300"'));
    small.click("#go");
    expect(small.component()).toMatchObject({ offset: 2, tag: "section" });
  });
});

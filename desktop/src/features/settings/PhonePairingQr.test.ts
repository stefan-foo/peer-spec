// @vitest-environment happy-dom
import { createHash } from "node:crypto";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { PhonePairingQr } from "./PhonePairingQr";

const invitation = { address: "192.168.43.20", port: 37841, hostPin: "0123456789abcdef".repeat(4) };

function render(props: Partial<typeof invitation> = {}) {
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(createElement(PhonePairingQr, { ...invitation, ...props }));
  return host;
}

describe("nearby pairing QR", () => {
  it("preserves the reference symbol, four light modules on every edge and an integer display scale", () => {
    const svg = render().querySelector("svg");
    expect(svg?.getAttribute("aria-label")).toBe("Scan to pair");
    expect(svg?.getAttribute("viewBox")).toBe("-4 -4 53 53");
    expect(svg?.getAttribute("width")).toBe("212");
    expect(svg?.getAttribute("height")).toBe("212");
    const background = svg?.querySelector("rect");
    expect(["x", "y", "width", "height", "fill"].map((k) => background?.getAttribute(k))).toEqual([
      "-4",
      "-4",
      "53",
      "53",
      "#fff",
    ]);
    const path = svg?.querySelector("path");
    expect(path?.getAttribute("fill")).toBe("#000");
    const commands = path?.getAttribute("d") ?? "";
    const runs = [...commands.matchAll(/M(\d+) (\d+)h(\d+)v1h-\3z/g)];
    expect(runs.map((run) => run[0]).join("")).toBe(commands);
    const modules = Array.from({ length: 53 }, () => Array<string>(53).fill("."));
    for (const [, x, y, width] of runs) {
      const row = modules[Number(y) + 4];
      if (!row || Number(x) + Number(width) > 45 || Number(y) >= 45) throw new Error("Ink in QR quiet zone");
      row.fill("#", Number(x) + 4, Number(x) + Number(width) + 4);
    }
    const raster = modules.map((row) => row.join("")).join("\n");
    expect(createHash("sha256").update(raster).digest("hex")).toBe(
      "61d6b81bd9cc2b1fcb7fa7b96e0dbf4c80926811334dcb48f1538f9985a54408",
    );
  });

  it.each(["10.0.0.1", "172.16.0.1", "172.31.255.254", "192.168.255.254"])(
    "accepts a canonical private PC address %s",
    (address) => {
      expect(render({ address }).querySelector("svg")).not.toBeNull();
    },
  );

  it.each([
    { address: "127.0.0.1" },
    { address: "172.15.255.255" },
    { address: "172.32.0.1" },
    { address: "100.64.0.1" },
    { address: "192.168.01.2" },
    { address: "10.0.0.256" },
    { address: "10.0.0.1&x=y" },
    { address: "10.0.0.1\n" },
    { address: "localhost" },
    { port: 443 },
    { hostPin: "F".repeat(64) },
    { hostPin: "0".repeat(63) },
    { hostPin: "0".repeat(63) + "\n" },
  ])("keeps invalid invitation fields out of a QR symbol", (invalid) => {
    const result = render(invalid);
    expect(result.querySelector("svg")).toBeNull();
    expect(result.querySelector('[role="status"]')?.textContent).toBe("Pairing code unavailable");
  });
});

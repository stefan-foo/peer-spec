// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import shim from "../../../../renderer/hosts/tauri.js?raw";
import protocol from "../../../../renderer/protocol.json";

describe("Tauri frame presentation", () => {
  it("applies the app's appearance to the frame root", () => {
    Object.assign(window, {
      peerSpecProtocol: protocol,
      peerSpecTauriOrigins: { asset: "asset:", renderer: "renderer:" },
    });
    (0, eval)(shim);
    const present = Reflect.get(window, "peerSpecSetPresentation") as (
      appearance: string,
      font: string,
      mono: string,
    ) => boolean;
    expect(present("dark", "Segoe UI", "Consolas")).toBe(true);
    expect(document.documentElement.dataset["appearance"]).toBe("dark");
    expect(document.documentElement.style.colorScheme).toBe("dark");
    expect(present("light", "Segoe UI", "Consolas")).toBe(true);
    expect(document.documentElement.style.colorScheme).toBe("light");
  });
});

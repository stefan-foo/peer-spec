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
      size: number,
      measure: string,
      lineSpacing: string,
    ) => boolean;
    expect(present("dark", "Segoe UI", "Consolas", 15, "medium", "comfortable")).toBe(true);
    expect(document.documentElement.dataset["appearance"]).toBe("dark");
    expect(document.documentElement.style.colorScheme).toBe("dark");
    expect(present("light", "Segoe UI", "Consolas", 15, "medium", "comfortable")).toBe(true);
    expect(document.documentElement.style.colorScheme).toBe("light");
  });

  it("applies the reading size, line width and line spacing as the frame's variables", () => {
    Object.assign(window, {
      peerSpecProtocol: protocol,
      peerSpecTauriOrigins: { asset: "asset:", renderer: "renderer:" },
    });
    (0, eval)(shim);
    const present = Reflect.get(window, "peerSpecSetPresentation") as (...args: unknown[]) => boolean;
    expect(present("light", "Charter", "Consolas", 18, "wide", "compact")).toBe(true);
    const style = document.documentElement.style;
    expect(style.getPropertyValue("--host-font-size")).toBe("18px");
    expect(style.getPropertyValue("--host-measure")).toBe("100ch");
    expect(style.getPropertyValue("--host-line-height")).toBe("1.45");
    // Full width sets no maximum: the column fills the frame.
    expect(present("light", "Charter", "Consolas", 18, "full", "compact")).toBe(true);
    expect(style.getPropertyValue("--host-measure")).toBe("100%");
    expect(present("light", "Charter", "Consolas", 18, "full", "compact", 80)).toBe(true);
    expect(style.getPropertyValue("--host-measure")).toBe("80%");
    expect(style.getPropertyValue("--host-document-width")).toBe("80%");
    // Fluid (discussions) is the project pages' centred column, capped by the frame.
    expect(present("light", "Charter", "Consolas", 18, "fluid", "compact")).toBe(true);
    expect(style.getPropertyValue("--host-measure")).toBe("clamp(640px, 75%, 1040px)");
    for (const invalid of [0, 29, 101, 50.5, "80"]) {
      expect(() => present("light", "Charter", "Consolas", 18, "full", "compact", invalid)).toThrow(
        /custom reading width/,
      );
    }
    expect(() => present("light", "Charter", "Consolas", 11, "wide", "compact")).toThrow(/text size/);
    expect(() => present("light", "Charter", "Consolas", 15, "huge", "compact")).toThrow(/line width/);
  });
});

// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import shim from "../../../../renderer/hosts/tauri.js?raw";
import protocol from "../../../../renderer/protocol.json";

describe("Tauri frame presentation", () => {
  it("applies the app's appearance and asks the shared renderer to refresh themed diagrams", () => {
    const refresh = vi.fn();
    Object.assign(window, {
      peerSpecProtocol: protocol,
      peerSpecTauriOrigins: { asset: "asset:", renderer: "renderer:" },
      peerSpecRefreshAppearance: refresh,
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
    expect(refresh).toHaveBeenCalledOnce();
    expect(present("light", "Segoe UI", "Consolas")).toBe(true);
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(document.documentElement.style.colorScheme).toBe("light");
  });
});
